//! Session-only LAN checkpoints. A cache hit never substitutes for approval.
use super::*;
use blake2::{Blake2b512, Digest};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(15 * 60);
const LIMIT: usize = 2;
struct Partial {
    peer: String,
    stage: Staged,
    offset: u64,
    expires: Instant,
}
#[derive(Default, Clone)]
pub(crate) struct Cache(Arc<Mutex<VecDeque<Partial>>>);
impl Cache {
    fn take(&self, root: &Path, peer: &str, request: &Request) -> Option<Partial> {
        let mut cache = self.0.lock().unwrap();
        let i = cache.iter().position(|p| {
            p.expires > Instant::now()
                && p.peer == peer
                && p.stage.directory.path().parent() == Some(root)
                && p.stage.request.files == request.files
        })?;
        cache.remove(i)
    }
    fn keep(&self, peer: String, stage: Staged, offset: u64) {
        let mut cache = self.0.lock().unwrap();
        let timer = (Arc::weak_count(&self.0) == 0).then(|| Arc::downgrade(&self.0));
        let evicted = if cache.len() == LIMIT {
            cache.pop_front()
        } else {
            None
        };
        cache.push_back(Partial {
            peer,
            stage,
            offset,
            expires: Instant::now() + TTL,
        });
        drop(cache);
        drop(evicted);
        if let Some(weak) = timer {
            let _ = std::thread::Builder::new()
                .name("checkpoint-expiry".into())
                .spawn(move || {
                    let mut delay = TTL;
                    loop {
                        std::thread::sleep(delay);
                        let Some(shared) = weak.upgrade() else { return };
                        let mut items = shared.lock().unwrap();
                        items.retain(|p| p.expires > Instant::now());
                        if let Some(item) = items.front() {
                            delay = item.expires.saturating_duration_since(Instant::now());
                        } else {
                            drop(weak);
                            break;
                        }
                    }
                });
        }
    }
    pub(crate) fn receive<S: Read + Write>(
        &self,
        root: &Path,
        request: Request,
        session: &mut Session<S>,
        check: impl Fn() -> io::Result<()>,
        mut progress: impl FnMut(u64, u64),
    ) -> io::Result<PathBuf> {
        let total = request.validate()?;
        let (mut stage, mut done) = match self.take(root, &session.peer_id, &request) {
            Some(part) => (part.stage, part.offset),
            None => (Staged::prepare(root, request)?, 0),
        };
        let mut response = reply(true);
        response["data"]["checkpoint"] = json!(done);
        session.send_json(&response)?;
        if done > 0 {
            let digest = stage.prefix(done, &check)?;
            let proof = session.receive_json()?;
            if proof["type"] != "sharecraft_prefix" {
                return Err(invalid("expected prefix proof"));
            }
            if proof["data"]["digest"] != digest {
                // Discard stale bytes and reserve an entirely new batch.
                stage = Staged::prepare(root, stage.request.clone())?;
                done = 0;
            }
            session.send_json(&envelope("sharecraft_offset", json!({"offset":done})))?;
        }
        check()?;
        let result = stage.read_from(session, done, |n, t| {
            done = n;
            progress(n, t)
        });
        if let Err(e) = result {
            if done > 0
                && done < total
                && check().is_ok()
                && matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::TimedOut
                )
            {
                self.keep(session.peer_id.clone(), stage, done);
            }
            return Err(e);
        }
        check()?;
        stage.publish()
    }
}
fn hash_prefix(
    files: &[FileInfo],
    mut left: u64,
    mut path: impl FnMut(usize, &FileInfo) -> PathBuf,
    staged: bool,
    check: impl Fn() -> io::Result<()>,
) -> io::Result<String> {
    let mut digest = Blake2b512::new();
    let mut buffer = vec![0; CHUNK];
    for (i, info) in files.iter().enumerate() {
        if left == 0 {
            break;
        }
        let path = path(i, info);
        let meta = fs::symlink_metadata(&path)?;
        let mut n = left.min(info.size);
        if !safe_local(&meta) || !meta.is_file() || meta.len() != if staged { n } else { info.size }
        {
            return Err(invalid("checkpoint file changed"));
        }
        let mut file = File::open(path)?;
        left -= n;
        while n > 0 {
            check()?;
            let len = n.min(CHUNK as u64) as usize;
            file.read_exact(&mut buffer[..len])?;
            digest.update(&buffer[..len]);
            n -= len as u64;
        }
    }
    if left != 0 {
        return Err(invalid("checkpoint beyond batch"));
    }
    Ok(format!("{:x}", digest.finalize()))
}
impl Staged {
    fn prefix(&self, n: u64, check: impl Fn() -> io::Result<()>) -> io::Result<String> {
        let dir = self.directory.path().join(".partial");
        hash_prefix(
            &self.request.files,
            n,
            |_, info| dir.join(&info.filename),
            true,
            check,
        )
    }
}
impl SendPlan {
    pub(crate) fn confirm_offset<S: Read + Write>(
        &self,
        s: &mut Session<S>,
        checkpoint: u64,
        check: impl Fn() -> io::Result<()>,
    ) -> io::Result<u64> {
        if checkpoint == 0 {
            return Ok(0);
        }
        if checkpoint >= self.request.validate()? {
            return Err(invalid("invalid resume offset"));
        }
        let digest = hash_prefix(
            &self.request.files,
            checkpoint,
            |i, _| self.paths[i].clone(),
            false,
            check,
        )?;
        s.send_json(&envelope("sharecraft_prefix", json!({"digest":digest})))?;
        let response = s.receive_json()?;
        if response["type"] == "sharecraft_offset" {
            if let Some(n) = response["data"]["offset"].as_u64() {
                if n == 0 || n == checkpoint {
                    return Ok(n);
                }
            }
        }
        Err(invalid("unconfirmed checkpoint"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    #[test]
    fn interrupted_batch_resumes_only_for_same_peer_and_matching_content() {
        for changed in [false, true] {
            let cache = Cache::default();
            let src = tempfile::tempdir().unwrap();
            let dest = tempfile::tempdir().unwrap();
            let one = src.path().join("one");
            let two = src.path().join("two");
            fs::write(&one, b"abc").unwrap();
            fs::write(&two, b"defghi").unwrap();
            let mut plan = SendPlan::build(&[one.clone(), two.clone()]).unwrap();
            let sender = crate::identity();
            let receiver = crate::identity();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            for attempt in 0..2 {
                let worker_key = receiver.clone();
                let pending = cache.clone();
                let socket = listener.try_clone().unwrap();
                let root = dest.path().to_owned();
                let req = plan.request.clone();
                let worker = std::thread::spawn(move || {
                    let stream = socket.accept().unwrap().0;
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut s = Session::handshake(stream, &worker_key, false, None).unwrap();
                    pending.receive(&root, req, &mut s, || Ok(()), |_, _| {})
                });
                let stream = TcpStream::connect(addr).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut s =
                    Session::handshake(stream, &sender, true, Some(&crate::public_id(&receiver)))
                        .unwrap();
                let checkpoint = s.receive_json().unwrap()["data"]["checkpoint"]
                    .as_u64()
                    .unwrap();
                if attempt == 0 {
                    assert_eq!(checkpoint, 0);
                    s.send(b"abc").unwrap();
                    s.send(b"de").unwrap();
                    drop(s);
                    assert!(worker.join().unwrap().is_err());
                    assert!(cache
                        .take(dest.path(), "another peer", &plan.request)
                        .is_none());
                    if changed {
                        // Retry builds a fresh plan. Keep the wire metadata identical
                        // to exercise the prefix comparison even on slow machines.
                        let time = fs::metadata(&two).unwrap().modified().unwrap();
                        fs::write(&two, b"xyfghi").unwrap();
                        File::options().write(true).open(&two).unwrap().set_modified(time).unwrap();
                        plan = SendPlan::build(&[one.clone(), two.clone()]).unwrap();
                    }
                } else {
                    assert_eq!(checkpoint, 5);
                    let offset = plan.confirm_offset(&mut s, checkpoint, || Ok(())).unwrap();
                    assert_eq!(offset, if changed { 0 } else { 5 });
                    plan.stream_from(&mut s, offset, |_, _| {}).unwrap();
                    let path = worker.join().unwrap().unwrap();
                    assert_eq!(fs::read(path.join("one")).unwrap(), b"abc");
                    assert_eq!(fs::read(path.join("two")).unwrap(), fs::read(&two).unwrap());
                }
            }
        }
    }
}

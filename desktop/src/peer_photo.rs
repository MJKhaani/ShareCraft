//! Optional LAN thumbnail extension. A discovery hint never authenticates a peer.
//! Only the publisher computes the checksum. Receivers compare opaque strings.
use super::{Peer, photo, runtime::Runtime};
use k256::ecdsa::SigningKey;
use sha2::{Digest, Sha256};
use sharecraft::{
    Session,
    state::{Settings, endpoint_ok, key_ok},
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const SIZE: usize = 96 * 96 * 4;
const TIMEOUT: Duration = Duration::from_secs(4);
// The first byte exceeds the legal length prefix of a LANDrop hello.
const MAGIC: &[u8] = b"\xffSC-PHOTO-1";
pub fn valid(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
#[derive(Clone)]
pub struct Picture {
    pub(super) checksum: String,
    pub pixels: Arc<[u8]>,
}
impl Picture {
    pub fn new(pixels: Vec<u8>) -> Option<Self> {
        if pixels.len() != SIZE {
            return None;
        }
        Some(Self {
            checksum: format!("{:x}", Sha256::digest(&pixels)),
            pixels: pixels.into(),
        })
    }
}
pub type Shared = Arc<Mutex<Option<Picture>>>;
#[derive(Default)]
pub struct Publisher {
    local: Option<Picture>,
    account: bool,
    pub shared: Shared,
}
impl Publisher {
    pub fn select(&mut self, s: &Settings) {
        self.local = s.avatar_pixels().and_then(Picture::new);
        self.account = self.local.is_none() && !s.hide_account_photo;
    }
    pub fn refresh(&mut self) -> bool {
        if self.account
            && let Some(p) = photo::account()
        {
            self.local = Some(p);
            self.account = false;
            return true;
        }
        false
    }
    pub fn publish(&self, on: bool, responder: Option<&sharecraft::discovery::Responder>) {
        let next = if on && responder.is_some() {
            self.local.clone()
        } else {
            None
        };
        let checksum = next.as_ref().map(|p| p.checksum.clone());
        *self.shared.lock().unwrap() = next;
        if let Some(r) = responder {
            let _ = r.set_avatar(checksum.as_deref());
        }
    }
}

// Strict total read budget and deadline even if a remote sends partial frames.
struct Wire {
    stream: TcpStream,
    deadline: Instant,
    left: usize,
}
impl Wire {
    fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        Ok(Self {
            stream,
            deadline: Instant::now() + TIMEOUT,
            left: SIZE + 8192,
        })
    }
}
impl Read for Wire {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let remain = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?;
        self.stream.set_read_timeout(Some(remain))?;
        let max = b.len().min(self.left);
        let n = self.stream.read(&mut b[..max])?;
        self.left -= n;
        Ok(n)
    }
}
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.stream.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}
fn serve(
    socket: TcpStream,
    key: &SigningKey,
    shared: &Shared,
    stop: &AtomicBool,
) -> io::Result<()> {
    let mut wire = Wire::new(socket)?;
    let mut magic = [0; MAGIC.len()];
    wire.read_exact(&mut magic)?;
    if magic != MAGIC || stop.load(Ordering::Acquire) || shared.lock().unwrap().is_none() {
        return Ok(());
    }
    wire.write_all(MAGIC)?;
    let mut session = Session::handshake(wire, key, false, None)?;
    let wanted = session.receive()?;
    let Some(p) = shared.lock().unwrap().clone() else {
        return Ok(());
    };
    if !stop.load(Ordering::Acquire) && wanted == p.checksum.as_bytes() {
        session.send(&p.pixels)?;
    }
    Ok(())
}
fn fetch(addr: SocketAddr, peer: &str, checksum: &str, key: &SigningKey) -> io::Result<Vec<u8>> {
    let mut wire = Wire::new(TcpStream::connect_timeout(&addr, TIMEOUT)?)?;
    wire.write_all(MAGIC)?;
    let mut reply = [0; MAGIC.len()];
    wire.read_exact(&mut reply)?;
    if reply != MAGIC {
        return Err(io::Error::other("unsupported avatar service"));
    }
    let mut session = Session::handshake(wire, key, true, Some(peer))?;
    session.send(checksum.as_bytes())?;
    let bytes = session.receive()?;
    if bytes.len() != SIZE {
        return Err(io::Error::other("unexpected thumbnail size"));
    }
    Ok(bytes)
}

// Classify by peeking without consuming the transfer hello or blocking accepts.
#[derive(Default)]
pub struct Router {
    pending: Vec<(TcpStream, Instant)>,
    serving: Vec<thread::JoinHandle<()>>,
}
impl Router {
    pub fn push(&mut self, s: TcpStream) {
        if self.pending.len() < 32 && s.set_nonblocking(true).is_ok() {
            self.pending.push((s, Instant::now()));
        }
    }
    pub fn poll(
        &mut self,
        key: &SigningKey,
        shared: &Shared,
        stop: &Arc<AtomicBool>,
        mut transfer: impl FnMut(TcpStream),
    ) {
        self.serving.retain(|h| !h.is_finished());
        let mut i = 0;
        while i < self.pending.len() {
            let (s, start) = &self.pending[i];
            let mut b = [0];
            match s.peek(&mut b) {
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(10) =>
                {
                    i += 1;
                    continue;
                }
                Ok(1) => {
                    let (s, _) = self.pending.swap_remove(i);
                    if b[0] != MAGIC[0] {
                        if s.set_nonblocking(false).is_ok() {
                            transfer(s);
                        }
                    } else if self.serving.len() < 4 && shared.lock().unwrap().is_some() {
                        let (key, shared, stop) = (key.clone(), shared.clone(), stop.clone());
                        if let Ok(handle) = thread::Builder::new()
                            .name("serve-picture".into())
                            .spawn(move || {
                                let _ = serve(s, &key, &shared, &stop);
                            })
                        {
                            self.serving.push(handle);
                        }
                    }
                }
                _ => {
                    self.pending.swap_remove(i);
                }
            }
        }
    }
}

fn cached(
    dir: &Path,
    peer: &str,
    checksum: &str,
    download: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    // Public keys use canonical base64. Hex filenames also distinguish case on Windows.
    let name = peer.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let path = dir.join(format!("{name}.rgba"));
    if let Ok(meta) = path.symlink_metadata()
        && meta.is_file()
        && meta.len() == (SIZE + 64) as u64
        && let Ok(mut f) = fs::File::open(&path)
    {
        let mut tag = [0; 64];
        if f.read_exact(&mut tag).is_ok() && tag == checksum.as_bytes() {
            let mut pixels = vec![0; SIZE];
            if f.read_exact(&mut pixels).is_ok() {
                return Ok(pixels);
            }
        }
    }
    let pixels = download()?;
    // A read-only cache must not prevent display. Limit persistent storage to ~9 MiB.
    let _ = (|| -> io::Result<()> {
        fs::create_dir_all(dir)?;
        if !dir.symlink_metadata()?.is_dir() {
            return Ok(());
        }
        if !path.exists() && fs::read_dir(dir)?.take(256).count() >= 256 {
            return Ok(());
        }
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        f.write_all(checksum.as_bytes())?;
        f.write_all(&pixels)?;
        f.persist(path).map_err(|e| e.error)?;
        Ok(())
    })();
    Ok(pixels)
}
type Image = Arc<gpui::RenderImage>;
struct Job {
    checksum: String,
    rx: mpsc::Receiver<Option<Image>>,
}
#[derive(Default)]
pub struct Cache {
    ready: HashMap<String, (String, Image)>,
    loading: HashMap<String, Job>,
    retry: HashMap<String, Instant>,
}
impl Cache {
    #[cfg(all(test, feature = "layout-tests"))]
    pub fn seed(&mut self, peer: &mut Peer) {
        let tag = "a".repeat(64);
        peer.checksum = Some(tag.clone());
        self.ready.insert(
            peer.key.clone(),
            (tag, photo::render(vec![255; SIZE]).unwrap()),
        );
    }
    pub fn image(&self, p: &Peer) -> Option<Image> {
        let (tag, image) = self.ready.get(&p.key)?;
        (Some(tag) == p.checksum.as_ref()).then(|| image.clone())
    }
    pub fn poll(&mut self, peers: &[Peer], rt: &Runtime) {
        let now = Instant::now();
        self.retry.retain(|_, until| *until > now);
        self.loading.retain(|key, job| {
            let image = match job.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(img) => img,
                Err(_) => None,
            };
            if let Some(image) = image {
                self.ready
                    .insert(key.clone(), (job.checksum.clone(), image));
            } else {
                self.retry
                    .insert(key.clone(), now + Duration::from_secs(15));
            }
            false
        });
        if self.ready.len() > 256 {
            self.ready.retain(|k, _| peers.iter().any(|p| &p.key == k));
        }
        for peer in peers {
            if self.loading.len() >= 4 {
                break;
            }
            let Some(checksum) = &peer.checksum else {
                continue;
            };
            if self.image(peer).is_some()
                || self.loading.contains_key(&peer.key)
                || self.retry.contains_key(&peer.key)
                || peer.manual
                || !endpoint_ok(peer.address)
                || !key_ok(&peer.key)
            {
                continue;
            }
            let dir = rt.settings_path.with_file_name("peer-pictures");
            let (addr, id, tag, key) = (
                peer.address,
                peer.key.clone(),
                checksum.clone(),
                rt.key.clone(),
            );
            let (tx, rx) = mpsc::channel();
            if thread::Builder::new()
                .name("peer-picture".into())
                .spawn(move || {
                    let result = cached(&dir, &id, &tag, || fetch(addr, &id, &tag, &key));
                    let _ = tx.send(result.ok().and_then(photo::render));
                })
                .is_ok()
            {
                self.loading.insert(
                    peer.key.clone(),
                    Job {
                        checksum: checksum.clone(),
                        rx,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharecraft::{identity, public_id};
    use std::net::TcpListener;

    #[test]
    fn encrypted_fetch_through_receiver_preserves_transfer_hello() {
        let owner = identity();
        let peer = public_id(&owner);
        let viewer = identity();
        let picture = Picture::new(vec![37; SIZE]).unwrap();
        let tag = picture.checksum.clone();
        assert!(valid(&tag));
        let shared = Arc::new(Mutex::new(Some(picture)));
        let stop = Arc::new(AtomicBool::new(false));
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = tcp.local_addr().unwrap();
        let mut router = Router::default();
        let mut get = |id: String, tag: String| {
            let key = viewer.clone();
            let job = thread::spawn(move || fetch(addr, &id, &tag, &key));
            router.push(tcp.accept().unwrap().0);
            while !job.is_finished() {
                router.poll(&owner, &shared, &stop, |_| {
                    panic!("photo treated as a transfer")
                });
                thread::sleep(Duration::from_millis(2));
            }
            job.join().unwrap()
        };
        assert_eq!(get(peer.clone(), tag.clone()).unwrap(), vec![37; SIZE]);
        assert!(get(public_id(&identity()), tag.clone()).is_err());
        assert!(get(peer.clone(), "f".repeat(64)).is_err());
        *shared.lock().unwrap() = None;
        assert!(get(peer, tag).is_err());
        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(&[0, 2, b'{', b'}']).unwrap();
        router.push(tcp.accept().unwrap().0);
        let mut hello = [0; 4];
        let start = Instant::now();
        while !router.pending.is_empty() {
            assert!(start.elapsed() < TIMEOUT);
            router.poll(&owner, &shared, &stop, |mut s| {
                s.read_exact(&mut hello).unwrap()
            });
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(hello, [0, 2, b'{', b'}']);
    }
    #[test]
    fn opaque_tags_reuse_disk_cache_per_key_and_refresh_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let get = |peer: &str, tag: &str, byte| {
            cached(dir.path(), peer, tag, || Ok(vec![byte; SIZE])).unwrap()
        };
        assert_eq!(get("first", &a, 1)[0], 1);
        assert_eq!(get("second", &a, 2)[0], 2);
        assert_eq!(
            cached(dir.path(), "first", &a, || panic!("unnecessary download")).unwrap()[0],
            1
        );
        assert_eq!(get("first", &b, 3)[0], 3);
        assert_eq!(get("first", &b, 4)[0], 3);
        assert!(!valid("bad tag"));
    }
    #[test]
    fn changing_or_removing_local_picture_updates_tag() {
        let mut settings = Settings::default();
        assert!(settings.share_avatar);
        let mut publisher = Publisher::default();
        settings.set_avatar_pixels(Some(&vec![8; SIZE])).unwrap();
        publisher.select(&settings);
        let first = publisher.local.as_ref().unwrap().checksum.clone();
        settings.set_avatar_pixels(Some(&vec![9; SIZE])).unwrap();
        publisher.select(&settings);
        assert_ne!(first, publisher.local.as_ref().unwrap().checksum);
        settings.set_avatar_pixels(None).unwrap();
        settings.hide_account_photo = true;
        publisher.select(&settings);
        assert!(publisher.local.is_none() && !publisher.refresh());
        let mut legacy = serde_json::to_value(settings).unwrap();
        legacy.as_object_mut().unwrap().remove("share_avatar");
        assert!(
            !serde_json::from_value::<Settings>(legacy)
                .unwrap()
                .share_avatar
        );
    }
}

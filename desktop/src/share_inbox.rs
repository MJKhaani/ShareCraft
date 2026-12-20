//! Read-only inspection of the entitled macOS Share Extension inbox.
//! Published batches remain owned by the inbox; selection/queue/transfer users
//! may retain paths. Never delete, move, or mark a batch consumed here.
use std::{fs,io::{self,Read},path::{Path,PathBuf}};

const MAX_FILES:usize=32;
const MAX_BYTES:u64=256*1024*1024;
const MAX_MANIFEST:u64=64*1024;
const MAX_ENTRIES:usize=32;

#[derive(Clone,Debug)]
pub struct Batch{pub id:String,pub count:usize,pub bytes:u64}
#[derive(Default,Debug)]
pub struct Inventory{pub batches:Vec<Batch>,pub partial:usize,pub invalid:usize}

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid share inbox batch")}
fn uuid(id:&str)->bool{
    id.len()==36&&id.bytes().enumerate().all(|(i,b)|{
        if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_digit()||(b'a'..=b'f').contains(&b)}
    })
}
fn directory(path:&Path)->io::Result<()>{
    if fs::symlink_metadata(path)?.file_type().is_dir(){Ok(())}else{Err(invalid())}
}
fn exact_file(path:&Path,len:u64)->io::Result<()>{
    let m=fs::symlink_metadata(path)?;
    if m.file_type().is_file()&&m.len()==len{Ok(())}else{Err(invalid())}
}
fn ready_paths(root:&Path,id:&str)->io::Result<(Vec<PathBuf>,u64)>{
    if !root.is_absolute()||!uuid(id){return Err(invalid());}
    directory(root)?;
    let batch=root.join(format!("ready-{id}"));
    directory(&batch)?;
    let manifest=batch.join("manifest.json");
    let meta=fs::symlink_metadata(&manifest)?;
    if !meta.file_type().is_file()||meta.len()>MAX_MANIFEST{return Err(invalid());}
    let mut data=Vec::new();
    fs::File::open(manifest)?.take(MAX_MANIFEST+1).read_to_end(&mut data)?;
    if data.len() as u64>MAX_MANIFEST{return Err(invalid());}
    let value:serde_json::Value=serde_json::from_slice(&data).map_err(|_|invalid())?;
    let object=value.as_object().ok_or_else(invalid)?;
    if object.len()!=2||object.get("schema").and_then(|v|v.as_u64())!=Some(1){return Err(invalid());}
    let files=object.get("files").and_then(|v|v.as_array()).ok_or_else(invalid)?;
    if files.is_empty()||files.len()>MAX_FILES{return Err(invalid());}
    let mut paths=Vec::with_capacity(files.len());
    let mut total=0u64;
    for (index,item) in files.iter().enumerate(){
        let item=item.as_object().ok_or_else(invalid)?;
        if item.len()!=2{return Err(invalid());}
        let rel=item.get("relativePath").and_then(|v|v.as_str()).ok_or_else(invalid)?;
        let size=item.get("byteCount").and_then(|v|v.as_u64()).ok_or_else(invalid)?;
        let (number,name)=rel.split_once('/').ok_or_else(invalid)?;
        if number!=index.to_string()||name.is_empty()||name=="."||name==".."||name.len()>255
            ||name.contains(['/', '\\', '\0']){return Err(invalid());}
        // A single ordinary basename, even when this parser is exercised on Windows.
        let mut parts=Path::new(name).components();
        if !matches!(parts.next(),Some(std::path::Component::Normal(_)))||parts.next().is_some(){return Err(invalid());}
        total=total.checked_add(size).filter(|n|*n<=MAX_BYTES).ok_or_else(invalid)?;
        let folder=batch.join(number);
        directory(&folder)?;
        let path=folder.join(name);
        exact_file(&path,size)?;
        paths.push(path);
    }
    Ok((paths,total))
}

fn inventory(root:&Path)->io::Result<Inventory>{
    if !root.is_absolute(){return Err(invalid());}
    match directory(root){
        Ok(())=>{},
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(Inventory::default()),
        Err(e)=>return Err(e),
    }
    let mut out=Inventory::default();
    for (index,entry) in fs::read_dir(root)?.enumerate(){
        if index>=MAX_ENTRIES{return Err(invalid());}
        let entry=entry?;
        let name=entry.file_name();
        let Some(name)=name.to_str()else{out.invalid+=1;continue;};
        if let Some(id)=name.strip_prefix("ready-"){
            match ready_paths(root,id){
                Ok((paths,bytes))=>out.batches.push(Batch{id:id.to_owned(),count:paths.len(),bytes}),
                Err(_)=>out.invalid+=1,
            }
        }else if let Some(id)=name.strip_prefix("partial-"){
            if uuid(id)&&entry.file_type()?.is_dir(){out.partial+=1;}else{out.invalid+=1;}
        }else if name!=".writer.lock"{out.invalid+=1;}
    }
    out.batches.sort_by(|a,b|a.id.cmp(&b.id));
    Ok(out)
}

#[cfg(target_os="macos")]
mod mac;
#[cfg(target_os="macos")]
pub use mac::Controller;

#[cfg(test)]
mod tests{
    use super::*;
    const ID:&str="01234567-89ab-cdef-0123-456789abcdef";
    fn fixture(root:&Path)->PathBuf{
        let batch=root.join(format!("ready-{ID}"));
        fs::create_dir_all(batch.join("0")).unwrap();
        fs::create_dir_all(batch.join("1")).unwrap();
        fs::write(batch.join("0/same.txt"),b"one").unwrap();
        fs::write(batch.join("1/same.txt"),b"two").unwrap();
        fs::write(batch.join("manifest.json"),br#"{"schema":1,"files":[{"relativePath":"0/same.txt","byteCount":3},{"relativePath":"1/same.txt","byteCount":3}]}"#).unwrap();
        batch
    }
    #[test]fn ready_only_read_only_and_stale_payload_rejected(){
        let t=tempfile::tempdir().unwrap();
        let batch=fixture(t.path());
        fs::create_dir(t.path().join(format!("partial-{ID}"))).unwrap();
        let list=inventory(t.path()).unwrap();
        assert_eq!(list.batches.len(),1);
        assert_eq!(list.batches[0].id,ID);
        assert_eq!(list.batches[0].count,2);
        assert_eq!(list.batches[0].bytes,6);
        assert_eq!(list.partial,1);
        let (paths,bytes)=ready_paths(t.path(),ID).unwrap();
        assert_eq!(paths,vec![batch.join("0/same.txt"),batch.join("1/same.txt")]);
        assert_eq!(bytes,6);
        fs::write(&paths[0],b"changed").unwrap();
        assert!(ready_paths(t.path(),ID).is_err());
        assert_eq!(inventory(t.path()).unwrap().invalid,1);
        assert!(batch.is_dir());
    }
    #[test]fn malformed_manifests_and_bounds(){
        let t=tempfile::tempdir().unwrap();
        let batch=fixture(t.path());
        for (path,size) in [("0/../same.txt",3),("../same.txt",3),("1/same.txt",3),("0/a\\b",3),("0/same.txt",MAX_BYTES+1)]{
            fs::write(batch.join("manifest.json"),serde_json::json!({"schema":1,"files":[{"relativePath":path,"byteCount":size}]}).to_string()).unwrap();
            assert!(ready_paths(t.path(),ID).is_err());
        }
        fs::write(batch.join("manifest.json"),vec![b' ';MAX_MANIFEST as usize+1]).unwrap();
        assert!(ready_paths(t.path(),ID).is_err());
        assert!(ready_paths(t.path(),"../outside").is_err());
        for i in 0..MAX_ENTRIES{fs::write(t.path().join(format!("extra-{i}")),b"").unwrap();}
        assert!(inventory(t.path()).is_err());
    }
    #[cfg(unix)]
    #[test]fn reject_symlink_payload_and_directory(){
        use std::os::unix::fs::symlink;
        let t=tempfile::tempdir().unwrap();
        let batch=fixture(t.path());
        let outside=t.path().join("outside");
        fs::write(&outside,b"one").unwrap();
        fs::remove_file(batch.join("0/same.txt")).unwrap();
        symlink(&outside,batch.join("0/same.txt")).unwrap();
        assert!(ready_paths(t.path(),ID).is_err());
        fs::remove_file(batch.join("0/same.txt")).unwrap();
        fs::remove_dir(batch.join("0")).unwrap();
        symlink(batch.join("1"),batch.join("0")).unwrap();
        assert!(ready_paths(t.path(),ID).is_err());
    }
}

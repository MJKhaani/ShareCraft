//! Bounded inspection and explicit recovery of the entitled macOS Share inbox.
//! Discard requires exclusive desktop ownership, writer exclusion and idle UI.
use std::{fs,io::{self,Read},path::{Path,PathBuf}};

const MAX_FILES:usize=32;
const MAX_BYTES:u64=256*1024*1024;
const MAX_MANIFEST:u64=64*1024;
const MAX_ENTRIES:usize=32;

#[derive(Clone,Debug)]
pub struct Batch{pub id:String,pub count:usize,pub bytes:u64}
#[derive(Default,Debug)]
pub struct Inventory{pub batches:Vec<Batch>,pub partial:usize,pub partial_ids:Vec<String>,pub invalid:usize}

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
            if uuid(id)&&entry.file_type()?.is_dir(){out.partial+=1;out.partial_ids.push(id.to_owned());}else{out.invalid+=1;}
        }else if name!=".writer.lock"&&name!=".desktop.lock"{out.invalid+=1;}
    }
    out.batches.sort_by(|a,b|a.id.cmp(&b.id));out.partial_ids.sort();
    Ok(out)
}


// Inspect a bounded, flat writer layout before deleting anything. No recursive
// traversal, links, arbitrary filenames at batch root, or unexpected contents.
#[cfg(any(target_os="macos",test))]
fn discard_layout(batch:&Path)->io::Result<(Vec<PathBuf>,Vec<PathBuf>)>{
    directory(batch)?;
    let mut files=Vec::new();
    let mut folders=Vec::new();
    let mut total=0u64;
    for (i,entry) in fs::read_dir(batch)?.enumerate(){
        if i>MAX_FILES{return Err(invalid());}
        let entry=entry?;
        let name=entry.file_name();
        let name=name.to_str().ok_or_else(invalid)?;
        let path=entry.path();
        if name=="manifest.json"{
            let m=fs::symlink_metadata(&path)?;
            if !m.file_type().is_file()||m.len()>MAX_MANIFEST{return Err(invalid());}
            files.push(path);continue;
        }
        let n=name.parse::<usize>().map_err(|_|invalid())?;
        if n>=MAX_FILES||name!=n.to_string(){return Err(invalid());}
        directory(&path)?;
        for (j,file) in fs::read_dir(&path)?.enumerate(){
            if j!=0{return Err(invalid());}
            let file=file?;
            let m=fs::symlink_metadata(file.path())?;
            if !m.file_type().is_file(){return Err(invalid());}
            total=total.checked_add(m.len()).filter(|n|*n<=MAX_BYTES).ok_or_else(invalid)?;
            files.push(file.path());
        }
        folders.push(path);
    }
    Ok((files,folders))
}

// Caller holds the desktop lifetime lease and extension writer lock. Move
// ready batches out of the published namespace before unlinking their files.
// A crash or error leaves an incomplete batch, never a half-ready transfer.
#[cfg(any(target_os="macos",test))]
fn discard(root:&Path,id:&str,partial:bool)->io::Result<()>{
    if !root.is_absolute()||!uuid(id){return Err(invalid());}
    directory(root)?;
    let target=root.join(format!("partial-{id}"));
    if !partial{
        let batch=root.join(format!("ready-{id}"));
        let (expected,_)=ready_paths(root,id)?;
        let (files,folders)=discard_layout(&batch)?;
        if files.len()!=expected.len()+1||folders.len()!=expected.len()||!expected.iter().all(|p|files.contains(p)){
            return Err(invalid());
        }
        match fs::symlink_metadata(&target){
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
            Err(e)=>return Err(e),
            Ok(_)=>return Err(invalid()),
        }
        fs::rename(batch,&target)?;
    }
    let (files,folders)=discard_layout(&target)?;
    for file in files{fs::remove_file(file)?;}
    for folder in folders{fs::remove_dir(folder)?;}
    fs::remove_dir(target)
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
    #[test]fn explicit_discard_preserves_unknown_entries_and_originals(){
        let t=tempfile::tempdir().unwrap();
        let batch=fixture(t.path());
        let original=t.path().join("original");
        fs::write(&original,b"keep").unwrap();
        fs::write(batch.join("extra"),b"unknown").unwrap();
        assert!(discard(t.path(),ID,false).is_err());
        assert!(batch.join("0/same.txt").is_file());
        fs::remove_file(batch.join("extra")).unwrap();
        discard(t.path(),ID,false).unwrap();
        assert!(!batch.exists());
        assert_eq!(fs::read(original).unwrap(),b"keep");
        let partial=t.path().join(format!("partial-{ID}"));
        fs::create_dir_all(partial.join("0")).unwrap();
        fs::write(partial.join("0/interrupted"),b"partial").unwrap();
        assert_eq!(inventory(t.path()).unwrap().partial_ids,vec![ID.to_owned()]);
        fs::create_dir(partial.join("0/unexpected")).unwrap();
        assert!(discard(t.path(),ID,true).is_err());
        assert!(partial.join("0/interrupted").is_file());
        fs::remove_dir(partial.join("0/unexpected")).unwrap();
        discard(t.path(),ID,true).unwrap();
        assert!(!partial.exists());
        assert!(discard(t.path(),"../outside",true).is_err());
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
        assert!(discard(t.path(),ID,false).is_err());
        assert!(outside.is_file());
        fs::remove_file(batch.join("0/same.txt")).unwrap();
        fs::remove_dir(batch.join("0")).unwrap();
        symlink(batch.join("1"),batch.join("0")).unwrap();
        assert!(ready_paths(t.path(),ID).is_err());
    }
}

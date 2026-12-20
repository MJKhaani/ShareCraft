//! Resolve the container only from the running process's actual entitlements.
//! No path from launch arguments, environment variables or a guessed Library path.
use super::*;
use objc2::{class,msg_send,rc::autoreleasepool,runtime::AnyObject};
use std::{ffi::{CStr,c_char,c_void},os::unix::ffi::OsStrExt,sync::mpsc,thread};

type Cf=*const c_void;
const UTF8:u32=0x08000100;
#[link(name="CoreFoundation",kind="framework")]
unsafe extern "C"{
    fn CFRelease(value:Cf);
    fn CFGetTypeID(value:Cf)->usize;
    fn CFArrayGetTypeID()->usize;
    fn CFStringGetTypeID()->usize;
    fn CFArrayGetCount(value:Cf)->isize;
    fn CFArrayGetValueAtIndex(value:Cf,index:isize)->Cf;
    fn CFStringCreateWithCString(allocator:Cf,text:*const c_char,encoding:u32)->Cf;
    fn CFStringGetCString(value:Cf,buffer:*mut c_char,size:isize,encoding:u32)->u8;
}
#[link(name="Security",kind="framework")]
unsafe extern "C"{
    fn SecTaskCreateFromSelf(allocator:Cf)->Cf;
    fn SecTaskCopyValueForEntitlement(task:Cf,entitlement:Cf,error:*mut Cf)->Cf;
}
struct Owned(Cf);
impl Owned{
    fn new(value:Cf)->Option<Self>{(!value.is_null()).then(||Self(value))}
}
impl Drop for Owned{fn drop(&mut self){unsafe{CFRelease(self.0);}}}
fn group_name(text:&str)->bool{
    let Some(team)=text.strip_suffix(".com.sharecraft.desktop.share")else{return false;};
    team.len()==10&&team.bytes().all(|b|b.is_ascii_uppercase()||b.is_ascii_digit())
}
fn unavailable()->io::Error{io::Error::new(io::ErrorKind::PermissionDenied,"Share Extension App Group unavailable")}
fn root()->io::Result<PathBuf>{
    autoreleasepool(|_|unsafe{
        let task=Owned::new(SecTaskCreateFromSelf(std::ptr::null())).ok_or_else(unavailable)?;
        let key=Owned::new(CFStringCreateWithCString(std::ptr::null(),c"com.apple.security.application-groups".as_ptr(),UTF8)).ok_or_else(unavailable)?;
        let groups=Owned::new(SecTaskCopyValueForEntitlement(task.0,key.0,std::ptr::null_mut())).ok_or_else(unavailable)?;
        if CFGetTypeID(groups.0)!=CFArrayGetTypeID(){return Err(unavailable());}
        let count=CFArrayGetCount(groups.0);
        if !(1..=64).contains(&count){return Err(unavailable());}
        let mut group:Cf=std::ptr::null();
        for index in 0..count{
            let value=CFArrayGetValueAtIndex(groups.0,index);
            if value.is_null()||CFGetTypeID(value)!=CFStringGetTypeID(){continue;}
            let mut buffer=[0 as c_char;128];
            if CFStringGetCString(value,buffer.as_mut_ptr(),buffer.len() as isize,UTF8)==0{continue;}
            if CStr::from_ptr(buffer.as_ptr()).to_str().is_ok_and(group_name){
                if !group.is_null(){return Err(unavailable());}
                group=value;
            }
        }
        if group.is_null(){return Err(unavailable());}
        let manager:*mut AnyObject=msg_send![class!(NSFileManager),defaultManager];
        if manager.is_null(){return Err(unavailable());}
        let url:*mut AnyObject=msg_send![manager,containerURLForSecurityApplicationGroupIdentifier:group as *const AnyObject];
        if url.is_null(){return Err(unavailable());}
        let raw:*const c_char=msg_send![url,fileSystemRepresentation];
        if raw.is_null(){return Err(unavailable());}
        let container=PathBuf::from(std::ffi::OsStr::from_bytes(CStr::from_ptr(raw).to_bytes()));
        if !container.is_absolute(){return Err(unavailable());}
        directory(&container).map_err(|_|unavailable())?;
        // Never create an App Group or inbox from the desktop reader.
        Ok(container.join("ShareCraftShareInbox-v1"))
    })
}

// One desktop process may use the inbox across configuration roots. Its
// lease remains held until exit; the extension has its separate writer lock.
#[derive(Clone)]
struct Lease{root:PathBuf,_lock:std::sync::Arc<fs::File>}
fn lock_file(root:&Path,name:&str,create:bool)->io::Result<fs::File>{
    use std::os::unix::fs::OpenOptionsExt;
    directory(root)?;
    let path=root.join(name);
    match fs::symlink_metadata(&path){
        Ok(m) if m.file_type().is_file()=>{},
        Err(e) if create&&e.kind()==io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e),
        _=>return Err(invalid()),
    }
    // Darwin O_NOFOLLOW | O_NONBLOCK: fail closed on substituted links/FIFOs.
    let file=fs::OpenOptions::new().read(true).write(true).create(create).truncate(false)
        .mode(0o600).custom_flags(0x100|0x4).open(path)?;
    if !file.metadata()?.is_file(){return Err(invalid());}
    match file.try_lock(){
        Ok(())=>Ok(file),
        Err(fs::TryLockError::WouldBlock)=>Err(io::ErrorKind::WouldBlock.into()),
        Err(fs::TryLockError::Error(e))=>Err(e),
    }
}
fn scan(existing:Option<Lease>)->io::Result<(Inventory,Option<Lease>)>{
    let path=root()?;
    if let Some(lease)=existing{
        if path!=lease.root{return Err(unavailable());}
        return Ok((inventory(&path)?,Some(lease)));
    }
    match directory(&path){
        Ok(())=>{},
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok((Inventory::default(),None)),
        Err(e)=>return Err(e),
    }
    let lease=Lease{_lock:std::sync::Arc::new(lock_file(&path,".desktop.lock",true)?),root:path};
    Ok((inventory(&lease.root)?,Some(lease)))
}

enum ResultKind{Scan(io::Result<(Inventory,Option<Lease>)>),Stage(io::Result<Vec<PathBuf>>)}
#[derive(Default)]
pub struct Controller{
    worker:Option<mpsc::Receiver<ResultKind>>,
    pub result:Option<Result<Inventory,io::ErrorKind>>,
    lease:Option<Lease>,
    pub confirm:Option<(String,bool)>,
}
impl Controller{
    pub fn busy(&self)->bool{self.worker.is_some()}
    fn start(&mut self,job:impl FnOnce()->ResultKind+Send+'static)->io::Result<()>{
        if self.busy(){return Err(io::Error::other("Share inbox already busy"));}
        let(tx,rx)=mpsc::sync_channel(1);
        thread::Builder::new().name("share-inbox".into()).spawn(move||{let _=tx.send(job());})?;
        self.confirm=None;
        self.worker=Some(rx);
        Ok(())
    }
    pub fn refresh(&mut self)->io::Result<()>{
        let lease=self.lease.clone();
        self.start(move||ResultKind::Scan(scan(lease)))
    }
    pub fn stage(&mut self,id:String)->io::Result<()>{
        if !self.result.as_ref().and_then(|r|r.as_ref().ok()).is_some_and(|r|r.batches.iter().any(|b|b.id==id)){
            return Err(invalid());
        }
        let lease=self.lease.clone().ok_or_else(unavailable)?;
        self.start(move||ResultKind::Stage(root().and_then(|p|{
            if p!=lease.root{return Err(unavailable());}
            ready_paths(&p,&id).map(|(paths,_)|paths)
        })))
    }
    pub fn request_discard(&mut self,id:String,partial:bool){
        if self.busy(){return;}
        let known=self.result.as_ref().and_then(|r|r.as_ref().ok()).is_some_and(|r|
            if partial{r.partial_ids.contains(&id)}else{r.batches.iter().any(|b|b.id==id)});
        if known{self.confirm=Some((id,partial));}
    }
    // Synchronous and bounded: no new UI file selection/queue dispatch can
    // interleave with the destructive operation. Caller must recheck idle.
    pub fn discard_confirmed(&mut self)->io::Result<()>{
        if self.busy(){return Err(invalid());}
        let (id,partial)=self.confirm.take().ok_or_else(invalid)?;
        let lease=self.lease.as_ref().ok_or_else(unavailable)?;
        if root()?!=lease.root{return Err(unavailable());}
        let _writer=lock_file(&lease.root,".writer.lock",false)?;
        let result=discard(&lease.root,&id,partial);
        self.result=Some(inventory(&lease.root).map_err(|e|e.kind()));
        result
    }
    pub fn poll(&mut self)->Option<io::Result<Vec<PathBuf>>>{
        let receiver=self.worker.as_ref()?;
        let event=match receiver.try_recv(){
            Ok(event)=>event,
            Err(mpsc::TryRecvError::Empty)=>return None,
            Err(mpsc::TryRecvError::Disconnected)=>{
                self.worker=None;self.result=Some(Err(io::ErrorKind::Other));return None;
            }
        };
        self.worker=None;
        match event{
            ResultKind::Scan(Ok((result,lease)))=>{self.lease=lease;self.result=Some(Ok(result));None},
            ResultKind::Scan(Err(e))=>{self.result=Some(Err(e.kind()));None},
            ResultKind::Stage(result)=>Some(result),
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn exclusive_desktop_and_writer_locks(){
        let t=tempfile::tempdir().unwrap();
        let one=lock_file(t.path(),".desktop.lock",true).unwrap();
        assert_eq!(lock_file(t.path(),".desktop.lock",true).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        drop(one);
        assert!(lock_file(t.path(),".desktop.lock",true).is_ok());
        assert!(lock_file(t.path(),".writer.lock",false).is_err());
        let writer=lock_file(t.path(),".writer.lock",true).unwrap();
        assert_eq!(lock_file(t.path(),".writer.lock",false).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        drop(writer);
        assert!(lock_file(t.path(),".writer.lock",false).is_ok());
    }
    #[test]fn explicit_team_group_suffix(){
        assert!(group_name("TESTTEAM01.com.sharecraft.desktop.share"));
        for bad in ["group.com.sharecraft.desktop.share","testteam01.com.sharecraft.desktop.share","TESTTEAM01.com.sharecraft.desktop.share.extra","OTHER.com.sharecraft.desktop.share"]{
            assert!(!group_name(bad));
        }
    }
}

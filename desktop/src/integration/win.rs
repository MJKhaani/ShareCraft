//! Native Win32 known folders and Shell Link COM. No PowerShell.
use super::*;
use std::os::windows::ffi::{OsStrExt,OsStringExt};
use windows::{core::{GUID,Interface,PCWSTR},Win32::{
    System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CoTaskMemFree,COINIT_APARTMENTTHREADED,CLSCTX_INPROC_SERVER,IPersistFile,STGM_READ},
    UI::Shell::{SHGetKnownFolderPath,KNOWN_FOLDER_FLAG,FOLDERID_Programs,FOLDERID_SendTo,FOLDERID_Startup,IShellLinkW,ShellLink}
}};
const SEND:&str="ShareCraft managed Send To shortcut v1";
const LOGIN:&str="ShareCraft managed login shortcut v1";
const LAUNCH:&str="ShareCraft managed application shortcut v1";
#[link(name="kernel32")]
unsafe extern "system"{fn GetCurrentPackageFullName(length:*mut u32,name:*mut u16)->i32;}
fn package_status()->i32{
    let mut len=0;
    // APPMODEL_ERROR_NO_PACKAGE: only this result permits portable registration.
    unsafe{GetCurrentPackageFullName(&mut len,std::ptr::null_mut())}
}
pub fn portable()->bool{package_status()==15700}
fn share_payload_state(name:&str,dll_present:bool)->State{
    if !name.starts_with("ShareCraft.Desktop_"){return State::Unavailable;}
    if dll_present{State::BundleManaged}else{State::NotBundled}
}
fn native_share_state(exe:&Path)->State{
    let mut len=0u32;
    match unsafe{GetCurrentPackageFullName(&mut len,std::ptr::null_mut())}{
        15700=>return State::NotBundled,
        122 if (2..=4096).contains(&len)=>{},
        _=>return State::Unavailable,
    }
    let mut name=vec![0u16;len as usize];
    if unsafe{GetCurrentPackageFullName(&mut len,name.as_mut_ptr())}!=0{return State::Unavailable;}
    let Some(end)=name.iter().position(|v|*v==0)else{return State::Unavailable;};
    let Ok(full)=String::from_utf16(&name[..end])else{return State::Unavailable;};
    share_payload_state(&full,exe.with_file_name("ShareCraftCommand.dll").is_file())
}
fn err(e:windows::core::Error)->io::Error{io::Error::other(e)}
struct Apartment;
impl Apartment{
    fn new()->io::Result<Self>{unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().map_err(err)?;}Ok(Self)}
}
impl Drop for Apartment{fn drop(&mut self){unsafe{CoUninitialize();}}}
fn known_folder(id:&GUID)->io::Result<PathBuf>{
    unsafe{
        let ptr=SHGetKnownFolderPath(id,KNOWN_FOLDER_FLAG(0),None).map_err(err)?;
        if ptr.is_null(){return Err(invalid("known folder unavailable"));}
        let result=PathBuf::from(OsString::from_wide(ptr.as_wide()));
        CoTaskMemFree(Some(ptr.0.cast()));
        Ok(result)
    }
}
fn entry(kind:Kind)->io::Result<(PathBuf,&'static str,&'static str)>{
    let (id,marker,args)=match kind{
        Kind::Launcher=>(&FOLDERID_Programs,LAUNCH,""),
        Kind::SendTo=>(&FOLDERID_SendTo,SEND,"--"),
        Kind::Login=>(&FOLDERID_Startup,LOGIN,""),
        _=>return Err(invalid("unsupported Windows integration")),
    };
    Ok((known_folder(id)?.join("ShareCraft.lnk"),marker,args))
}
fn wide(value:&std::ffi::OsStr)->Vec<u16>{value.encode_wide().chain(std::iter::once(0)).collect()}
fn text(value:&str)->Vec<u16>{wide(std::ffi::OsStr::new(value))}
fn get_text(buffer:&[u16])->OsString{OsString::from_wide(&buffer[..buffer.iter().position(|c|*c==0).unwrap_or(buffer.len())])}
fn link()->io::Result<IShellLinkW>{unsafe{CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER).map_err(err)}}
fn load(path:&Path)->io::Result<IShellLinkW>{
    let shell=link()?;let persist:IPersistFile=shell.cast().map_err(err)?;
    let value=wide(path.as_os_str());
    unsafe{persist.Load(PCWSTR(value.as_ptr()),STGM_READ).map_err(err)?;}
    Ok(shell)
}
fn inspect_at(path:&Path,marker:&str,args:&str,exe:&Path)->io::Result<State>{
    if read_entry(path)?.is_none(){return Ok(State::Disabled);}
    let shell=match load(path){Ok(shell)=>shell,Err(_)=>return Ok(State::Conflict)};
    let mut description=vec![0u16;1024];
    unsafe{shell.GetDescription(&mut description).map_err(err)?;}
    if get_text(&description)!=std::ffi::OsStr::new(marker){return Ok(State::Conflict);}
    let mut target=vec![0u16;32768];let mut actual_args=vec![0u16;1024];
    unsafe{shell.GetPath(&mut target,std::ptr::null_mut(),0).map_err(err)?;shell.GetArguments(&mut actual_args).map_err(err)?;}
    let target=PathBuf::from(get_text(&target));
    let same=target==exe||fs::canonicalize(&target).ok().zip(fs::canonicalize(exe).ok()).is_some_and(|(a,b)|a==b);
    Ok(if same&&get_text(&actual_args)==std::ffi::OsStr::new(args){State::Enabled}else{State::Repair})
}
fn apply_at(path:&Path,marker:&str,args:&str,exe:&Path,change:Change)->io::Result<()>{
    let state=inspect_at(path,marker,args,exe)?;
    if state==State::Conflict||state==State::Unavailable{return Err(io::Error::new(io::ErrorKind::AlreadyExists,"unmanaged shortcut"));}
    if change==Change::Disable{
        if state!=State::Disabled{fs::remove_file(path)?;}
        return Ok(());
    }
    let shell=link()?;let persist:IPersistFile=shell.cast().map_err(err)?;
    let target=wide(exe.as_os_str());let arguments=text(args);let description=text(marker);
    let directory=wide(exe.parent().ok_or_else(||invalid("executable parent missing"))?.as_os_str());
    unsafe{
        shell.SetPath(PCWSTR(target.as_ptr())).map_err(err)?;
        shell.SetArguments(PCWSTR(arguments.as_ptr())).map_err(err)?;
        shell.SetDescription(PCWSTR(description.as_ptr())).map_err(err)?;
        shell.SetWorkingDirectory(PCWSTR(directory.as_ptr())).map_err(err)?;
    }
    // Serialize a fresh link via COM, then atomically publish.
    let tmp=tempfile::tempdir()?;
    let out=tmp.path().join("ShareCraft.lnk");let value=wide(out.as_os_str());
    unsafe{persist.Save(PCWSTR(value.as_ptr()),false).map_err(err)?;}
    let data=read_entry(&out)?.ok_or_else(||invalid("shortcut serialization failed"))?;
    publish(path,&data,0o644,state!=State::Disabled)
}
pub fn inspect(kind:Kind,exe:&Path)->io::Result<State>{
    if kind==Kind::NativeShare{return Ok(native_share_state(exe));}
    if !portable(){return if kind==Kind::Login{packaged_inspect()}else{Ok(State::Unavailable)};}
    let _apartment=Apartment::new()?;
    let (path,marker,args)=entry(kind)?;inspect_at(&path,marker,args,exe)
}
pub fn apply(kind:Kind,change:Change,exe:&Path)->io::Result<()>{
    if !portable(){return if kind==Kind::Login{packaged_apply(change)}else{Err(invalid("packaged registration is managed by Windows"))};}
    let _apartment=Apartment::new()?;
    let (path,marker,args)=entry(kind)?;apply_at(&path,marker,args,exe,change)
}
// WinRT StartupTask belongs to this package and is disabled in its manifest.
// Worker thread uses a multithreaded apartment for blocking WinRT completion.
use windows::{ApplicationModel::{StartupTask,StartupTaskState},core::HSTRING,Win32::System::WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED}};
const TASK_ID:&str="ShareCraftLogin";
struct RuntimeApartment;
impl RuntimeApartment{
    fn new()->io::Result<Self>{unsafe{RoInitialize(RO_INIT_MULTITHREADED).map_err(err)?;}Ok(Self)}
}
impl Drop for RuntimeApartment{fn drop(&mut self){unsafe{RoUninitialize();}}}
fn startup()->io::Result<StartupTask>{
    StartupTask::GetAsync(&HSTRING::from(TASK_ID)).map_err(err)?.join().map_err(err)
}
fn task_state(value:StartupTaskState)->State{
    match value{
        StartupTaskState::Enabled=>State::Enabled,
        StartupTaskState::Disabled=>State::Disabled,
        StartupTaskState::DisabledByUser=>State::UserDisabled,
        StartupTaskState::DisabledByPolicy=>State::PolicyDisabled,
        StartupTaskState::EnabledByPolicy=>State::PolicyEnabled,
        _=>State::Unavailable,
    }
}
fn packaged_inspect()->io::Result<State>{
    let _runtime=RuntimeApartment::new()?;
    Ok(task_state(startup()?.State().map_err(err)?))
}
fn packaged_apply(change:Change)->io::Result<()>{
    let _runtime=RuntimeApartment::new()?;
    let task=startup()?;
    let before=task_state(task.State().map_err(err)?);
    let after=match (change,before){
        (Change::Enable,State::Enabled)|(Change::Disable,State::Disabled)=>return Ok(()),
        (Change::Enable,State::Disabled)=>task_state(task.RequestEnableAsync().map_err(err)?.join().map_err(err)?),
        (Change::Disable,State::Enabled)=>{task.Disable().map_err(err)?;task_state(task.State().map_err(err)?)}
        _=>return Err(io::Error::new(io::ErrorKind::PermissionDenied,"Startup Apps or system policy controls registration")),
    };
    if matches!((change,after),(Change::Enable,State::Enabled)|(Change::Disable,State::Disabled)){Ok(())}
    else{Err(io::Error::new(io::ErrorKind::PermissionDenied,"Windows did not accept startup change"))}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn native_share_requires_matching_package_and_payload(){
        let name="ShareCraft.Desktop_0.1.0.1_x64__testpublisher";
        assert_eq!(share_payload_state(name,true),State::BundleManaged);
        assert_eq!(share_payload_state(name,false),State::NotBundled);
        assert_eq!(share_payload_state("Other.App_0.1.0.0_x64__testpublisher",true),State::Unavailable);
    }
    #[test]fn packaged_startup_state_mapping(){
        assert_eq!(task_state(StartupTaskState::Enabled),State::Enabled);
        assert_eq!(task_state(StartupTaskState::Disabled),State::Disabled);
        assert_eq!(task_state(StartupTaskState::DisabledByUser),State::UserDisabled);
        assert_eq!(task_state(StartupTaskState::DisabledByPolicy),State::PolicyDisabled);
        assert_eq!(task_state(StartupTaskState::EnabledByPolicy),State::PolicyEnabled);
    }
    #[test]fn native_shell_link_roundtrip(){
        let _apartment=Apartment::new().unwrap();
        let tmp=tempfile::tempdir().unwrap();let exe=std::env::current_exe().unwrap();
        let path=tmp.path().join("ShareCraft.lnk");
        assert_eq!(inspect_at(&path,SEND,"--",&exe).unwrap(),State::Disabled);
        apply_at(&path,SEND,"--",&exe,Change::Enable).unwrap();
        assert_eq!(inspect_at(&path,SEND,"--",&exe).unwrap(),State::Enabled);
        assert_eq!(inspect_at(&path,SEND,"",&exe).unwrap(),State::Repair);
        assert_eq!(inspect_at(&path,LOGIN,"",&exe).unwrap(),State::Conflict);
        assert!(apply_at(&path,LOGIN,"",&exe,Change::Disable).is_err());
        apply_at(&path,SEND,"--",&exe,Change::Disable).unwrap();
        assert!(!path.exists());
    }
}

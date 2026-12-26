//! Native Win32 known folders and Shell Link COM. No PowerShell.
use super::*;
use std::os::windows::ffi::{OsStrExt,OsStringExt};
use windows::{core::{GUID,Interface,PCWSTR},Win32::{
    System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CoTaskMemFree,COINIT_APARTMENTTHREADED,CLSCTX_INPROC_SERVER,IPersistFile,STGM_READ},
    UI::Shell::{SHGetKnownFolderPath,KNOWN_FOLDER_FLAG,FOLDERID_Programs,FOLDERID_SendTo,FOLDERID_Startup,IShellLinkW,ShellLink}
}};
use windows::Win32::{
    Storage::EnhancedStorage::PKEY_AppUserModel_ID,
    System::{Com::StructuredStorage::{PROPVARIANT,PROPVAR_CHANGE_FLAGS,PropVariantChangeType,PropVariantToString},Variant::VT_LPWSTR,Registry::{RegGetValueW,HKEY_CURRENT_USER,RRF_RT_REG_BINARY}},
    UI::Shell::{PropertiesSystem::IPropertyStore,SetCurrentProcessExplicitAppUserModelID},
};
pub const PORTABLE_AUMID:&str="ShareCraft.Desktop.Portable";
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
// Read once so rendering settings never repeats the registry lookup.
pub(super) fn primary_menu_supported() -> bool {
    use std::sync::OnceLock;
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let key = text(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let name = text("CurrentBuildNumber");
        let mut value = [0u16; 16];
        let mut size = std::mem::size_of_val(&value) as u32;
        let result = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ, None, Some(value.as_mut_ptr().cast()), Some(&mut size))
        };
        result.0 == 0 && supports_primary_menu(&value)
    })
}
fn supports_primary_menu(value: &[u16]) -> bool {
    String::from_utf16_lossy(value).trim_end_matches('\0')
        .parse::<u32>().is_ok_and(|build| build >= 22000)
}

#[test]
fn primary_menu_requires_windows_11_build() {
    for build in ["", "invalid", "19041", "19045", "20348", "21999"] {
        assert!(!supports_primary_menu(&text(build)));
    }
    assert!(supports_primary_menu(&text("22000")));
    assert!(supports_primary_menu(&text("26100")));
}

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
    let state=share_payload_state(&full,exe.with_file_name("ShareCraftCommand.dll").is_file());
    if state!=State::BundleManaged{return state;}
    // Check actual surrogate activation on the integration worker. Never call Invoke.
    use windows::Win32::{System::Com::CLSCTX_LOCAL_SERVER,UI::Shell::IExplorerCommand};
    let Ok(_apartment)=Apartment::new() else{return State::Unavailable;};
    let clsid=GUID::from_u128(0x7b7df747_6f6b_4f7c_ab37_ac9ac56bb7a1);
    let result=unsafe{
        CoCreateInstance::<_,IExplorerCommand>(&clsid,None,CLSCTX_LOCAL_SERVER)
            .and_then(|command|command.GetCanonicalName())
    };
    if result.is_ok_and(|id|id==clsid){State::ExplorerReady}else{State::ExplorerUnavailable}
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
fn launcher_id(shell:&IShellLinkW)->io::Result<bool>{
    let store:IPropertyStore=shell.cast().map_err(err)?;
    let value=unsafe{store.GetValue(&PKEY_AppUserModel_ID)}.map_err(err)?;
    let mut buffer=[0u16;256];
    if unsafe{PropVariantToString(&value,&mut buffer)}.is_err(){return Ok(false);}
    Ok(get_text(&buffer)==std::ffi::OsStr::new(PORTABLE_AUMID))
}
fn set_launcher_id(shell:&IShellLinkW)->io::Result<()>{
    let store:IPropertyStore=shell.cast().map_err(err)?;
    let input=PROPVARIANT::from(PORTABLE_AUMID);let mut value=PROPVARIANT::default();
    unsafe{PropVariantChangeType(&mut value,&input,PROPVAR_CHANGE_FLAGS(0),VT_LPWSTR).map_err(err)?;
        store.SetValue(&PKEY_AppUserModel_ID,&value).map_err(err)?;store.Commit().map_err(err)?;}
    Ok(())
}
pub fn set_portable_process_id(){
    if portable(){
        let id=text(PORTABLE_AUMID);
        let _=unsafe{SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()))};
    }
}
/// Called by the MTA notification worker. Do not register or repair here.
pub fn portable_notification_id()->io::Result<&'static str>{
    if !portable(){return Err(invalid("portable application identity unavailable"));}
    let (path,marker,args)=entry(Kind::Launcher)?;
    if inspect_at(&path,marker,args,&executable()?)?!=State::Enabled{
        return Err(invalid("enable or repair the ShareCraft Start menu launcher first"));
    }
    Ok(PORTABLE_AUMID)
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
    let id_matches=marker!=LAUNCH||launcher_id(&shell)?;
    Ok(if same&&id_matches&&get_text(&actual_args)==std::ffi::OsStr::new(args){State::Enabled}else{State::Repair})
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
    if marker==LAUNCH{set_launcher_id(&shell)?;}
    // Serialize a fresh link via COM, then atomically publish.
    let tmp=tempfile::tempdir()?;
    let out=tmp.path().join("ShareCraft.lnk");let value=wide(out.as_os_str());
    unsafe{persist.Save(PCWSTR(value.as_ptr()),false).map_err(err)?;}
    let data=read_entry(&out)?.ok_or_else(||invalid("shortcut serialization failed"))?;
    publish(path,&data,0o644,state!=State::Disabled)?;
    if marker==LAUNCH{
        use windows::Win32::UI::Shell::{SHChangeNotify,SHCNE_CREATE,SHCNE_UPDATEITEM,SHCNF_PATHW,SHCNF_FLUSHNOWAIT};
        let target=wide(path.as_os_str());
        let event=if state==State::Disabled{SHCNE_CREATE}else{SHCNE_UPDATEITEM};
        // The shortcut is published by rename, outside the shell. Invalidate
        // its cached app identity after creating or repairing the final file.
        unsafe{SHChangeNotify(event,SHCNF_PATHW|SHCNF_FLUSHNOWAIT,Some(target.as_ptr().cast()),None);}
    }
    Ok(())
}
// StartupApproved is a Windows implementation detail, not a supported
// policy API. Recognize only known exact binary values and never write it.
fn startup_approval(bytes:&[u8])->State{
    if bytes.len()!=12{return State::LoginPolicyUnknown;}
    let flag=u32::from_le_bytes(bytes[..4].try_into().unwrap());
    match flag{
        2|6 if bytes[4..].iter().all(|&b|b==0)=>State::Enabled,
        3|7=>State::LoginSuppressed,
        _=>State::LoginPolicyUnknown,
    }
}
fn portable_login_state(path:&Path)->State{
    let Some(name)=path.file_name()else{return State::LoginPolicyUnknown;};
    let key=text(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder");
    let name=wide(name);let mut bytes=[0u8;12];let mut size=bytes.len() as u32;
    let result=unsafe{RegGetValueW(HKEY_CURRENT_USER,PCWSTR(key.as_ptr()),PCWSTR(name.as_ptr()),
        RRF_RT_REG_BINARY,None,Some(bytes.as_mut_ptr().cast()),Some(&mut size))};
    if result.0==0&&size==12{startup_approval(&bytes)}else{State::LoginPolicyUnknown}
}
pub fn inspect(kind:Kind,exe:&Path)->io::Result<State>{
    if kind==Kind::NativeShare{return Ok(native_share_state(exe));}
    if !portable(){return if kind==Kind::Login{packaged_inspect()}else{Ok(State::Unavailable)};}
    if kind==Kind::Classic{return super::win_protocol::legacy::inspect(exe);}
    if kind==Kind::NotificationActivation{return super::win_protocol::inspect(exe);}
    let _apartment=Apartment::new()?;
    let (path,marker,args)=entry(kind)?;
    let state=inspect_at(&path,marker,args,exe)?;
    Ok(if kind==Kind::Login&&state==State::Enabled{portable_login_state(&path)}else{state})
}
pub fn apply(kind:Kind,change:Change,exe:&Path)->io::Result<()>{
    if !portable(){return if kind==Kind::Login{packaged_apply(change)}else{Err(invalid("packaged registration is managed by Windows"))};}
    if kind==Kind::Classic{return super::win_protocol::legacy::apply(exe,change);}
    if kind==Kind::NotificationActivation{return super::win_protocol::apply(exe,change);}
    let _apartment=Apartment::new()?;
    let (path,marker,args)=entry(kind)?;
    if kind==Kind::Login&&change==Change::Enable&&inspect_at(&path,marker,args,exe)?==State::Enabled&&portable_login_state(&path)==State::LoginSuppressed{
        return Err(io::Error::new(io::ErrorKind::PermissionDenied,"re-enable the entry in Windows Startup Apps"));
    }
    apply_at(&path,marker,args,exe,change)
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
    #[test]fn startup_approval_only_recognizes_known_layouts(){
        let mut bytes=[0u8;12];bytes[0]=2;assert_eq!(startup_approval(&bytes),State::Enabled);
        bytes[0]=6;assert_eq!(startup_approval(&bytes),State::Enabled);
        bytes[0]=3;assert_eq!(startup_approval(&bytes),State::LoginSuppressed);
        bytes[0]=7;assert_eq!(startup_approval(&bytes),State::LoginSuppressed);
        bytes[0]=9;assert_eq!(startup_approval(&bytes),State::LoginPolicyUnknown);
        assert_eq!(startup_approval(&[2]),State::LoginPolicyUnknown);
        bytes[0]=2;bytes[5]=1;assert_eq!(startup_approval(&bytes),State::LoginPolicyUnknown);
    }
    #[test]fn native_launcher_has_portable_notification_identity(){
        let _apartment=Apartment::new().unwrap();
        let tmp=tempfile::tempdir().unwrap();let exe=std::env::current_exe().unwrap();
        let path=tmp.path().join("ShareCraft.lnk");
        apply_at(&path,LAUNCH,"",&exe,Change::Enable).unwrap();
        assert!(launcher_id(&load(&path).unwrap()).unwrap());
        assert_eq!(inspect_at(&path,LAUNCH,"",&exe).unwrap(),State::Enabled);
        apply_at(&path,LAUNCH,"",&exe,Change::Disable).unwrap();
        assert!(!path.exists());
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

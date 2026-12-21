//! macOS 13+ ServiceManagement login item for the main signed app bundle.
//! Do not create LaunchAgents, helpers, or override user approval.
use super::*;
use objc2::{available,rc::autoreleasepool};
use objc2_service_management::{SMAppService,SMAppServiceStatus};
fn supported(exe:&Path)->bool{
    available!(macos = 13.0) && bundle_layout(exe)
}
fn bundle_layout(exe:&Path)->bool{
    let Some(macos)=exe.parent()else{return false;};
    let Some(contents)=macos.parent()else{return false;};
    let Some(bundle)=contents.parent()else{return false;};
    macos.file_name().is_some_and(|n|n=="MacOS")
        &&contents.file_name().is_some_and(|n|n=="Contents")
        &&bundle.extension().is_some_and(|n|n=="app")
        &&contents.join("Info.plist").is_file()
}
fn state(status:SMAppServiceStatus)->State{
    match status{
        SMAppServiceStatus::Enabled=>State::Enabled,
        SMAppServiceStatus::NotRegistered=>State::Disabled,
        SMAppServiceStatus::RequiresApproval=>State::ApprovalRequired,
        _=>State::Unavailable,
    }
}
fn share_state(exe:&Path)->State{
    if !bundle_layout(exe){return State::NotBundled;}
    let Some(contents)=exe.parent().and_then(Path::parent)else{return State::NotBundled;};
    let extension=contents.join("PlugIns/ShareCraftShare.appex/Contents");
    if extension.join("Info.plist").is_file()&&extension.join("MacOS/ShareCraftShare").is_file(){
        State::BundleManaged
    }else{State::NotBundled}
}
pub fn open_login_settings()->bool{
    if !available!(macos = 13.0){return false;}
    unsafe{SMAppService::openSystemSettingsLoginItems();}
    true
}
pub fn inspect(kind:Kind,exe:&Path)->io::Result<State>{
    if kind==Kind::NativeShare{return Ok(share_state(exe));}
    if kind!=Kind::Login||!supported(exe){return Ok(State::Unavailable);}
    Ok(autoreleasepool(|_|unsafe{state(SMAppService::mainAppService().status())}))
}
pub fn apply(kind:Kind,change:Change,exe:&Path)->io::Result<()>{
    if kind!=Kind::Login||!supported(exe){return Err(invalid("login registration requires macOS 13+ and ShareCraft.app"));}
    autoreleasepool(|_|unsafe{
        let service=SMAppService::mainAppService();
        let before=state(service.status());
        match (change,before){
            (Change::Enable,State::Enabled)|(Change::Disable,State::Disabled)=>return Ok(()),
            (Change::Enable,State::ApprovalRequired)=>return Err(io::Error::new(io::ErrorKind::PermissionDenied,"approve ShareCraft in System Settings Login Items")),
            (Change::Enable,State::Disabled)=>service.registerAndReturnError().map_err(|_|io::Error::other("ServiceManagement registration rejected; check bundle signature and approval"))?,
            (Change::Disable,State::Enabled|State::ApprovalRequired)=>service.unregisterAndReturnError().map_err(|_|io::Error::other("ServiceManagement unregister failed"))?,
            _=>return Err(invalid("login item unavailable")),
        }
        let after=state(service.status());
        if matches!((change,after),(Change::Enable,State::Enabled)|(Change::Disable,State::Disabled)){Ok(())}
        else{Err(io::Error::new(io::ErrorKind::PermissionDenied,"check Login Items approval and signed bundle"))}
    })
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn native_state_mapping(){
        assert_eq!(state(SMAppServiceStatus::Enabled),State::Enabled);
        assert_eq!(state(SMAppServiceStatus::NotRegistered),State::Disabled);
        assert_eq!(state(SMAppServiceStatus::RequiresApproval),State::ApprovalRequired);
        assert_eq!(state(SMAppServiceStatus::NotFound),State::Unavailable);
    }
    #[test]fn standalone_binary_not_eligible(){
        let tmp=tempfile::tempdir().unwrap();
        assert!(!bundle_layout(&tmp.path().join("sharecraft-desktop")));
        let contents=tmp.path().join("ShareCraft.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::write(contents.join("Info.plist"),b"fixture").unwrap();
        let exe=contents.join("MacOS/sharecraft-desktop");
        assert!(bundle_layout(&exe));
        assert_eq!(share_state(&exe),State::NotBundled);
        let extension=contents.join("PlugIns/ShareCraftShare.appex/Contents");
        std::fs::create_dir_all(extension.join("MacOS")).unwrap();
        std::fs::write(extension.join("Info.plist"),b"fixture").unwrap();
        std::fs::write(extension.join("MacOS/ShareCraftShare"),b"fixture").unwrap();
        assert_eq!(share_state(&exe),State::BundleManaged);
    }
}

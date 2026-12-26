//! Native per-user registration. Actual OS artifacts determine status.
use std::{io,path::{Path,PathBuf},sync::mpsc,thread,ffi::OsString};
#[cfg(any(target_os="linux",target_os="freebsd",windows))]
use std::{fs,io::{Read,Write}};
#[cfg(any(target_os="linux",target_os="freebsd"))]
mod unix;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod win_protocol;
#[cfg(target_os="macos")]
mod mac;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind{Launcher,Gnome,Kde,SendTo,Classic,Login,NativeShare,NotificationActivation}
impl Kind{
    pub fn id(self)->&'static str{match self{Self::Launcher=>"launcher",Self::Gnome=>"gnome",Self::Kde=>"kde",Self::Classic=>"explorer-classic",Self::SendTo=>"send-to",Self::Login=>"login",Self::NativeShare=>"native-share",Self::NotificationActivation=>"notification-activation"}}
    pub fn label(self)->&'static str{match self{Self::Launcher=>"Application launcher",Self::Gnome=>"GNOME Files (Nautilus Scripts)",Self::Kde=>"KDE Dolphin (service menu)",Self::Classic=>"Explorer · Classic menu",Self::SendTo=>"Explorer · Send To",Self::Login=>"Launch at login",Self::NativeShare=>if cfg!(windows){"Windows 11 · Primary menu"}else{"Native share menu"},Self::NotificationActivation=>"Notification activation after exit"}}
    pub fn parse(value:&str)->Option<Self>{[Self::Launcher,Self::Gnome,Self::Kde,Self::SendTo,Self::Classic,Self::Login,Self::NativeShare,Self::NotificationActivation].into_iter().find(|k|k.id()==value)}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
// Status vocabulary is shared by platform-specific backends and the common UI.
#[allow(dead_code)]
pub enum State{Disabled,Enabled,Repair,Conflict,Unavailable,ApprovalRequired,PolicyEnabled,PolicyDisabled,UserDisabled,LoginSuppressed,LoginPolicyUnknown,AssociationPending,XdgSystemDefault,XdgSuppressed,PackageManaged,PackageOverride,BundleManaged,NotBundled,ExplorerReady,ExplorerUnavailable}
impl State{
    pub fn label(self)->&'static str{match self{Self::Disabled=>"Not registered",Self::Enabled=>"Registered",Self::Repair=>"Registered; repair recommended",Self::Conflict=>"Unmanaged entry; left untouched",Self::Unavailable=>"Unavailable or inaccessible",Self::ApprovalRequired=>"Requires approval in macOS System Settings → Login Items",Self::PolicyEnabled=>"Enabled by system policy",Self::PolicyDisabled=>"Disabled by system policy",Self::UserDisabled=>"Disabled by user in Windows Startup Apps; re-enable there",Self::LoginSuppressed=>"Shortcut registered; Windows Startup Apps indicates disabled",Self::LoginPolicyUnknown=>"Shortcut registered; check Windows Startup Apps for approval",Self::AssociationPending=>"Registered; Windows has not selected this URL handler",Self::XdgSystemDefault=>"System autostart entry; desktop rules apply",Self::XdgSuppressed=>"Disabled by per-user autostart override",Self::PackageManaged=>"Installed by native package; manage through package manager",Self::PackageOverride=>"Duplicate user launcher; remove to use system launcher",Self::ExplorerReady=>"MSIX command verified. Explorer controls placement.",Self::ExplorerUnavailable=>"Explorer command unavailable. Repair the MSIX installation.",Self::BundleManaged=>"Supplied by installation; OS availability not verified",Self::NotBundled=>"Native share menu not included in this installation"}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Change{Enable,Disable}
#[derive(Clone,Copy,Debug)]
pub struct Row{pub kind:Kind,pub state:State}
pub fn kinds()->&'static [Kind]{
    #[cfg(any(target_os="linux",target_os="freebsd"))]{&[Kind::Launcher,Kind::Gnome,Kind::Kde,Kind::Login]}
    #[cfg(windows)] {
        match (win::portable(), win::primary_menu_supported()) {
            (true, true) => &[Kind::Launcher,Kind::SendTo,Kind::Classic,Kind::Login,Kind::NativeShare,Kind::NotificationActivation],
            (true, false) => &[Kind::Launcher,Kind::SendTo,Kind::Classic,Kind::Login,Kind::NotificationActivation],
            (false, true) => &[Kind::Login,Kind::NativeShare],
            (false, false) => &[Kind::Login],
        }
    }
    #[cfg(target_os="macos")]{&[Kind::Login,Kind::NativeShare]}
    #[cfg(not(any(target_os="linux",target_os="freebsd",target_os="macos",windows)))]{&[]}
}
pub fn platform_note()->&'static str{
    #[cfg(any(target_os="linux",target_os="freebsd"))]{
        let desktop=std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
        if desktop.contains("gnome"){return "GNOME detected; Nautilus Scripts integration recommended.";}
        if desktop.contains("kde")||desktop.contains("plasma"){return "KDE detected; Dolphin service menu recommended.";}
        "Choose the integration for your file manager; availability depends on your desktop session."
    }
    #[cfg(windows)]{
        if !win::primary_menu_supported() {
            return if win::portable() {
                "Use the classic Explorer menu for one item or Send To for multiple items."
            } else {
                "Run install-msix.ps1 -Action EnableSendTo to add ShareCraft to the Explorer Send To menu."
            };
        }
        if win::portable(){"Use Show more options for one item or Send To for multiple items. Install MSIX for the Windows 11 primary menu."}
        else{"Packaged Windows: primary context-menu registration is managed by MSIX. Startup uses Windows StartupTask and respects system policy."}
    }
    #[cfg(target_os="macos")]{"Finder registration is supplied by ShareCraft.app. Login Items requires a code-signed app on macOS 13 or later. The signed distribution can provide a native Share Extension; availability depends on installation and system settings."}
    #[cfg(not(any(target_os="linux",target_os="freebsd",target_os="macos",windows)))]{"Native registration unavailable on this target."}
}
#[cfg(target_os="macos")]
pub fn open_login_settings()->bool{mac::open_login_settings()}
#[cfg(windows)]
pub fn prepare_notification_launcher(){
    if !win::portable(){return;}
    if let Ok(exe)=executable(){
        if matches!(inspect(Kind::Launcher,&exe),State::Disabled|State::Repair){
            if let Err(e)=apply_verified(Kind::Launcher,Change::Enable,&exe){eprintln!("Notification launcher unavailable: {}",e.kind());}
        }
    }
}
#[cfg(windows)]
pub fn portable_notifications()->bool{win::portable()}
#[cfg(windows)]
pub fn portable_notification_id()->io::Result<&'static str>{win::portable_notification_id()}
#[cfg(windows)]
pub fn set_portable_process_id(){win::set_portable_process_id()}
#[cfg(windows)]
pub fn portable_cold_activation()->bool{win::portable()&&executable().ok().is_some_and(|exe|win_protocol::inspect(&exe).is_ok_and(|state|state==State::Enabled))}
fn invalid(message:&str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,message)}
fn executable()->io::Result<PathBuf>{
    let path=std::env::current_exe()?;
    if !path.is_absolute()||!path.is_file(){return Err(invalid("current executable unavailable"));}
    Ok(path)
}
#[cfg(any(target_os="linux",target_os="freebsd",windows))]
fn read_entry(path:&Path)->io::Result<Option<Vec<u8>>>{
    let m=match fs::symlink_metadata(path){
        Ok(m)=>m,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e),
    };
    #[cfg(windows)]{
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes()&0x400!=0{return Err(invalid("refusing reparse-point integration entry"));}
    }
    if !m.is_file()||m.file_type().is_symlink()||m.len()>65536{return Err(invalid("refusing unexpected integration entry"));}
    let mut bytes=Vec::new();fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
    if bytes.len()>65536{return Err(invalid("integration entry too large"));}
    Ok(Some(bytes))
}
#[cfg(any(target_os="linux",target_os="freebsd",windows))]
fn publish(path:&Path,bytes:&[u8],mode:u32,replace:bool)->io::Result<()>{
    let parent=path.parent().ok_or_else(||invalid("integration parent unavailable"))?;
    fs::create_dir_all(parent)?;
    let mut temp=tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    #[cfg(unix)]{
        use std::os::unix::fs::PermissionsExt;
        temp.as_file().set_permissions(fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]let _=mode;
    temp.as_file().sync_all()?;
    if replace{temp.persist(path).map_err(|e|e.error)?;}
    else{temp.persist_noclobber(path).map_err(|e|e.error)?;}
    Ok(())
}
fn inspect(kind:Kind,exe:&Path)->State{
    #[cfg(any(target_os="linux",target_os="freebsd"))]{unix::inspect(kind,exe).unwrap_or(State::Unavailable)}
    #[cfg(windows)]{win::inspect(kind,exe).unwrap_or(State::Unavailable)}
    #[cfg(target_os="macos")]{mac::inspect(kind,exe).unwrap_or(State::Unavailable)}
    #[cfg(not(any(target_os="linux",target_os="freebsd",target_os="macos",windows)))]{let _=(kind,exe);State::Unavailable}
}
fn apply(kind:Kind,change:Change,exe:&Path)->io::Result<()>{
    if kind==Kind::NativeShare{return Err(invalid("native share menu is managed by the installation and OS settings"));}
    if !kinds().contains(&kind){return Err(invalid("integration not available for this installation"));}
    #[cfg(any(target_os="linux",target_os="freebsd"))]{unix::apply(kind,change,exe)}
    #[cfg(windows)]{win::apply(kind,change,exe)}
    #[cfg(target_os="macos")]{mac::apply(kind,change,exe)}
    #[cfg(not(any(target_os="linux",target_os="freebsd",target_os="macos",windows)))]{let _=(change,exe);Err(invalid("integration unavailable"))}
}
// Re-read the real OS artifact rather than reporting a successful write
// as successful registration. A removed duplicate can reveal a package
// launcher or an unmanaged system entry, neither is ours to remove.
fn verify_change(kind:Kind,change:Change,state:State)->bool{
    match change{
        Change::Enable=>state==State::Enabled||(kind==Kind::Login&&state==State::LoginPolicyUnknown)||(kind==Kind::NotificationActivation&&state==State::AssociationPending),
        Change::Disable=>matches!(state,State::Disabled|State::XdgSuppressed)
            ||(kind==Kind::Launcher&&matches!(state,State::PackageManaged|State::Conflict))||(kind==Kind::NotificationActivation&&state==State::Conflict),
    }
}
fn apply_verified(kind:Kind,change:Change,exe:&Path)->io::Result<()>{
    apply(kind,change,exe)?;
    if verify_change(kind,change,inspect(kind,exe)){Ok(())}
    else{Err(io::Error::other("registration did not reach the requested state"))}
}
fn status(exe:&Path)->Vec<Row>{kinds().iter().copied().map(|kind|Row{kind,state:inspect(kind,exe)}).collect()}
struct Report{rows:Vec<Row>,message:Option<String>}
pub struct Controller{pub rows:Vec<Row>,pending:Option<mpsc::Receiver<Report>>,pub message:String}
impl Controller{
    pub fn new()->Self{
        let mut controller=Self{rows:Vec::new(),pending:None,message:String::new()};
        controller.request(None);controller
    }
    pub fn busy(&self)->bool{self.pending.is_some()}
    pub fn request(&mut self,change:Option<(Kind,Change)>){
        if self.busy(){return;}
        let (tx,rx)=mpsc::sync_channel(1);
        match thread::Builder::new().name("system-integration".into()).spawn(move||{
            let report=match executable(){
                Ok(exe)=>{
                    let message=change.map(|(kind,action)|match apply_verified(kind,action,&exe){
                        Ok(())=>format!("{}: registration updated.",kind.label()),
                        Err(e)=>format!("{}: registration failed ({:?}). Check permissions or conflicting entries.",kind.label(),e.kind()),
                    });
                    Report{rows:status(&exe),message}
                }
                Err(_)=>Report{rows:Vec::new(),message:Some("Current executable unavailable.".into())},
            };
            let _=tx.send(report);
        }){
            Ok(_)=>{self.pending=Some(rx);self.message="Checking system registration…".into();}
            Err(_)=>self.message="Integration worker could not start.".into(),
        }
    }
    pub fn poll(&mut self){
        let Some(rx)=self.pending.as_ref()else{return;};
        match rx.try_recv(){
            Ok(report)=>{self.rows=report.rows;self.message=report.message.unwrap_or_else(||"Registration status refreshed.".into());self.pending=None;}
            Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.message="Integration worker stopped.".into();}
            Err(mpsc::TryRecvError::Empty)=>{}
        }
    }
}
// Headless registration never starts the receiver or unlocks an identity.
pub fn cli(args:&[OsString])->io::Result<()>{
    let exe=executable()?;
    if args.len()==1&&args[0]=="status"{
        println!("{}",platform_note());
        for row in status(&exe){println!("{}: {}",row.kind.id(),row.state.label());}
        return Ok(());
    }
    if args.len()!=2{return Err(invalid("usage: --integration status | enable KIND | disable KIND"));}
    let change=match args[0].to_str(){Some("enable")=>Change::Enable,Some("disable")=>Change::Disable,_=>return Err(invalid("unknown integration action"))};
    let kind=args[1].to_str().and_then(Kind::parse).ok_or_else(||invalid("unknown integration kind"))?;
    apply_verified(kind,change,&exe)?;
    println!("{}: {}",kind.id(),inspect(kind,&exe).label());Ok(())
}

#[cfg(test)]
mod verification_tests{
    use super::*;
    #[test]fn registration_requires_observed_state(){
        assert!(verify_change(Kind::Login,Change::Enable,State::Enabled));
        assert!(!verify_change(Kind::Login,Change::Enable,State::Repair));
        assert!(!verify_change(Kind::Login,Change::Enable,State::ApprovalRequired));
        assert!(verify_change(Kind::Login,Change::Enable,State::LoginPolicyUnknown));
        assert!(!verify_change(Kind::Login,Change::Enable,State::LoginSuppressed));
        assert!(verify_change(Kind::Login,Change::Disable,State::XdgSuppressed));
        assert!(verify_change(Kind::Launcher,Change::Disable,State::PackageManaged));
        assert!(!verify_change(Kind::Login,Change::Disable,State::Unavailable));
    }
}

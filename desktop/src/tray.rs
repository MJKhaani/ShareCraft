//! Native tray/status item owned and polled on the GPUI event thread.
//! Linux/FreeBSD use a StatusNotifierItem D-Bus backend instead of GTK.
//! Only generic counts appear outside the main application.
use tray_icon::{Icon,TrayIcon,TrayIconBuilder,menu::{Menu,MenuEvent,MenuItem,MenuId}};
use std::io;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{Open,Transfers,Review,Devices,History,Diagnostics,ToggleQueue,PauseReceiver,ResumeReceiver,Quit}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Status{pub active:usize,pub pending:usize,pub queued:usize,pub paused:bool,pub listening:bool,pub invitations:usize}
impl Status{
    pub fn label(self)->String{
        format!("{} · {} active · {} queued · {} awaiting review · {} invitations",if self.listening{"Receiver running"}else{"Receiver stopped"},self.active,self.queued,self.pending,self.invitations)
    }
}
pub fn minimize_on_close(enabled:bool,tray_available:bool,unlocked:bool)->bool{
    enabled&&tray_available&&unlocked
}
pub struct Tray{
    _icon:TrayIcon,status:MenuItem,open:MenuId,transfers:MenuId,history:MenuId,diagnostics:MenuId,queue:MenuItem,review:MenuItem,devices:MenuItem,pause:MenuItem,resume:MenuItem,quit:MenuId,last:Option<Status>,
}
pub fn pixels()->io::Result<Vec<u8>>{
        let image=image::load_from_memory_with_format(include_bytes!("../../resources/brand/logo-32.png"),image::ImageFormat::Png)
            .map_err(|_|io::Error::other("tray logo could not be decoded"))?
            .resize_exact(32,32,image::imageops::FilterType::Lanczos3).to_rgba8();
        Ok(image.into_raw())
}
impl Tray{
    pub fn new(pixels:Vec<u8>)->io::Result<Self>{
        let icon=Icon::from_rgba(pixels,32,32).map_err(|_|io::Error::other("tray logo unavailable"))?;
        let menu=Menu::new();
        let status=MenuItem::new("Receiver starting",false,None);
        let open=MenuItem::new("Open ShareCraft",true,None);
        let transfers=MenuItem::new("View transfers",true,None);
        let history=MenuItem::new("Transfer history",true,None);
        let diagnostics=MenuItem::new("Diagnostics",true,None);
        let queue=MenuItem::new("Pause outgoing queue",true,None);
        let review=MenuItem::new("Review pending transfers",false,None);
        let devices=MenuItem::new("View incoming invitations",false,None);
        let pause=MenuItem::new("Pause LAN receiver",false,None);
        let resume=MenuItem::new("Resume LAN receiver",false,None);
        let quit=MenuItem::new("Quit and cancel transfers",true,None);
        for item in [&status,&open,&transfers,&review,&devices,&history,&queue,&pause,&resume,&diagnostics,&quit]{
            menu.append(item).map_err(|_|io::Error::other("tray menu unavailable"))?;
        }
        let builder=TrayIconBuilder::new();
        #[cfg(windows)]
        let builder=builder.with_guid(crate::notifications::tray_guid());
        let icon=builder.with_menu(Box::new(menu)).with_tooltip("ShareCraft")
            .with_icon(icon).build().map_err(|_|io::Error::other("native tray unavailable"))?;
        Ok(Self{_icon:icon,status,open:open.id().clone(),transfers:transfers.id().clone(),history:history.id().clone(),diagnostics:diagnostics.id().clone(),queue,review,devices,pause,resume,quit:quit.id().clone(),last:None})
    }
    pub fn update(&mut self,status:Status){
        if self.last!=Some(status){
            self.status.set_text(status.label());
            self.queue.set_text(if status.paused{"Resume outgoing queue"}else{"Pause outgoing queue"});
            let _=self._icon.set_tooltip(Some(format!("ShareCraft · {}",status.label())));
            self.review.set_enabled(status.pending>0);
            self.devices.set_enabled(status.invitations>0);
            self.pause.set_enabled(status.listening);self.resume.set_enabled(!status.listening);
            self.last=Some(status);
        }
    }
    pub fn next_action(&self)->Option<Action>{
        // Consume pointer motion too so tray-icon's global channel stays bounded in practice.
        for event in tray_icon::TrayIconEvent::receiver().try_iter().take(64){
            if matches!(event,tray_icon::TrayIconEvent::DoubleClick{ref id,button:tray_icon::MouseButton::Left,..} if id==self._icon.id()){
                return Some(Action::Open);
            }
        }
        for _ in 0..8{
            let event=MenuEvent::receiver().try_recv().ok()?;
            if event.id==self.open{return Some(Action::Open);}
            if event.id==self.history{return Some(Action::History);}
            if event.id==self.diagnostics{return Some(Action::Diagnostics);}
            if &event.id==self.queue.id(){return Some(Action::ToggleQueue);}
            if event.id==self.transfers{return Some(Action::Transfers);}
            if &event.id==self.review.id()&&self.last.is_some_and(|s|s.pending>0){return Some(Action::Review);}
            if &event.id==self.devices.id()&&self.last.is_some_and(|s|s.invitations>0){return Some(Action::Devices);}
            if &event.id==self.pause.id()&&self.last.is_some_and(|s|s.listening){return Some(Action::PauseReceiver);}
            if &event.id==self.resume.id()&&self.last.is_some_and(|s|!s.listening){return Some(Action::ResumeReceiver);}
            if event.id==self.quit{return Some(Action::Quit);}
        }
        None
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn close_policy_is_opt_in_and_requires_unlocked_tray(){
        for enabled in [false,true]{for tray in [false,true]{for unlocked in [false,true]{
            assert_eq!(minimize_on_close(enabled,tray,unlocked),enabled&&tray&&unlocked);
        }}}
    }
    #[test]fn status_contains_counts_only(){
        assert_eq!(Status{active:2,pending:1,queued:3,paused:false,listening:true,invitations:4}.label(),"Receiver running · 2 active · 3 queued · 1 awaiting review · 4 invitations");
    }
}

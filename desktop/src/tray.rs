//! Native tray/status item owned and polled on the GPUI event thread.
//! Linux/FreeBSD use a StatusNotifierItem D-Bus backend instead of GTK.
//! Only generic counts appear outside the main application.
use tray_icon::{Icon,TrayIcon,TrayIconBuilder,menu::{Menu,MenuEvent,MenuItem,MenuId}};
use std::io;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{Open,Transfers,Quit}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Status{pub active:usize,pub pending:usize,pub queued:usize,pub listening:bool}
impl Status{
    pub fn label(self)->String{
        format!("{} · {} active · {} queued · {} awaiting review",if self.listening{"Receiver running"}else{"Receiver stopped"},self.active,self.queued,self.pending)
    }
}
pub fn minimize_on_close(enabled:bool,tray_available:bool,unlocked:bool)->bool{
    enabled&&tray_available&&unlocked
}
pub struct Tray{
    _icon:TrayIcon,status:MenuItem,open:MenuId,transfers:MenuId,quit:MenuId,last:Option<Status>,
}
impl Tray{
    pub fn new()->io::Result<Self>{
        let image=image::load_from_memory_with_format(include_bytes!("../../resources/logo.png"),image::ImageFormat::Png)
            .map_err(|_|io::Error::other("tray logo could not be decoded"))?
            .resize(32,32,image::imageops::FilterType::Lanczos3).to_rgba8();
        let (w,h)=image.dimensions();
        let icon=Icon::from_rgba(image.into_raw(),w,h).map_err(|_|io::Error::other("tray logo unavailable"))?;
        let menu=Menu::new();
        let status=MenuItem::new("Receiver starting",false,None);
        let open=MenuItem::new("Open ShareCraft",true,None);
        let transfers=MenuItem::new("View transfers",true,None);
        let quit=MenuItem::new("Quit and cancel transfers",true,None);
        for item in [&status,&open,&transfers,&quit]{
            menu.append(item).map_err(|_|io::Error::other("tray menu unavailable"))?;
        }
        let icon=TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("ShareCraft")
            .with_icon(icon).build().map_err(|_|io::Error::other("native tray unavailable"))?;
        Ok(Self{_icon:icon,status,open:open.id().clone(),transfers:transfers.id().clone(),quit:quit.id().clone(),last:None})
    }
    pub fn update(&mut self,status:Status){
        if self.last!=Some(status){
            self.status.set_text(status.label());
            self.last=Some(status);
        }
    }
    pub fn next_action(&self)->Option<Action>{
        for _ in 0..8{
            let event=MenuEvent::receiver().try_recv().ok()?;
            if event.id==self.open{return Some(Action::Open);}
            if event.id==self.transfers{return Some(Action::Transfers);}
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
        assert_eq!(Status{active:2,pending:1,queued:3,listening:true}.label(),"Receiver running · 2 active · 3 queued · 1 awaiting review");
    }
}

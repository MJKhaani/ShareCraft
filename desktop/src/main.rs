//! Native GPUI development preview; portable core remains separately buildable.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod nearby;
mod devices_view;
mod composer;
mod transfers_view;
mod history_page;
mod settings_view;
mod diagnostics_view;
mod updates;
mod runtime;
#[cfg(any(target_os="macos",all(test,feature="layout-tests")))]
mod mac_menu;
mod platform_log;
mod health;
mod unlock;
mod account_photo;
mod file_icons;
mod launch_args;
mod instance;
mod tray;
mod notifications;
mod notice_timer;
mod native_input;
mod native_open;
#[cfg(any(target_os="macos",test))]
mod share_inbox;
mod integration;
mod nautilus;
mod text_edit;
mod selection;
mod setup_flow;
mod rates;
mod preflight;
mod send_queue;
mod recovery;
mod history_view;
mod avatar;
mod direct_peer;
#[cfg(feature="remote-connectivity")]
mod remote_controller;
#[cfg(feature="remote-connectivity")]
mod turn_secret;
#[cfg(any(feature="remote-connectivity",test))]
mod remote_reconnect;
use text_edit::Editor;
use selection::Selection;
use setup_flow::Step as SetupStep;
use std::{cell::Cell,rc::Rc};
use gpui::{App,Application,Bounds,ClipboardItem,Context,Div,IntoElement,PathPromptOptions,Render,SharedString,Window,WindowBounds,WindowOptions,div,prelude::*,px,rgb,size};
use runtime::Runtime;
use zeroize::{Zeroize,Zeroizing};
use sharecraft::{identity,identity_store};
use k256::ecdsa::SigningKey;
use gpui::{ExternalPaths,FocusHandle,KeyDownEvent};
use sharecraft::diagnostics::{self,Event};
use std::{collections::HashMap,path::PathBuf,time::Instant};
use sharecraft::{discovery,manager::{Phase,Snapshot},state::Settings};
use std::{net::SocketAddr,sync::mpsc,thread,time::Duration};

#[derive(Clone,Copy,PartialEq,Eq)]
enum Page{Devices,Transfers,History,Settings}
impl Page{
    fn label(self)->&'static str{match self{Self::Devices=>"Devices",Self::Transfers=>"Transfers",Self::History=>"History",Self::Settings=>"Settings"}}
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum SettingsSection{Profile,Transfers,Network,System,Diagnostics,About}
impl SettingsSection{
    fn label(self)->&'static str{match self{Self::Profile=>"Profile",Self::Transfers=>"Transfers",Self::Network=>"Network",Self::System=>"System",Self::Diagnostics=>"Diagnostics",Self::About=>"About"}}
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum TransferFilter{All,Pending,Active,Queued,Finished}
impl TransferFilter{
    fn label(self)->&'static str{match self{Self::All=>"All",Self::Pending=>"Needs review",Self::Active=>"Active",Self::Queued=>"Queued",Self::Finished=>"Finished"}}
    fn matches(self,phase:Phase)->bool{
        match self{Self::All=>true,Self::Pending=>matches!(phase,Phase::Verify|Phase::AwaitingApproval),Self::Active=>!phase.terminal(),Self::Queued=>false,Self::Finished=>phase.terminal()}
    }
}
#[derive(Clone)]
struct Peer{checksum:Option<String>,expires:Option<Instant>,key:String,name:String,address:SocketAddr,kind:String,manual:bool}
mod theme;
mod widgets;
mod artwork;
use artwork::Art;
mod incoming;
mod photo;
mod peer_photo;
use theme::{Colors,Theme};
use sharecraft::display_path;
use widgets::{Input,Icon,button,tab,switch,panel,progress,device_avatar,heading,title,subtitle};

struct Desktop{
    preview_after:Rc<Cell<Option<Instant>>>,
    pictures:peer_photo::Cache,
    updates:updates::Updates,
    pulse_start:Instant,root_focus:FocusHandle,initial_focus:bool,rt:Runtime,page:Page,text_mode:bool,search:Editor,search_focus:FocusHandle,show_direct:bool,settings_section:SettingsSection,
    peers:Vec<Peer>,selected:Option<String>,peer_details:bool,file_details:bool,refresh_metadata:bool,photo_menu:bool,
    scan:Option<mpsc::Receiver<std::io::Result<Vec<discovery::Peer>>>>,
    notice:String,notice_timer:notice_timer::NoticeTimer,opening_picker:bool,
    auto_scan:bool,next_scan:Instant,seen:HashMap<u64,Phase>,
    pending_files:Selection,draft:Editor,draft_focus:FocusHandle,
    network_edit:Option<u8>,remote_ca_path:Option<PathBuf>,name_draft:Editor,listen_draft:Editor,name_focus:FocusHandle,listen_focus:FocusHandle,
    quit_prompt:bool,tray_ready:bool,close_policy:Rc<Cell<bool>>,
    notifier:notifications::Notifier,
    ime:native_input::State,
    integration:integration::Controller,
    rates:rates::Rates,preflight:preflight::Preflight,transfer_filter:TransferFilter,
    retry_files:HashMap<u64,(String,Vec<PathBuf>)>,
    send_queue:send_queue::Queue,
    photo:Option<std::sync::Arc<gpui::RenderImage>>,
    review:incoming::Review,review_focus:FocusHandle,
    review_pages:HashMap<u64,usize>,
    recovery:recovery::Recovery,
    picker_status:Option<&'static str>,credential_status:Option<&'static str>,
    health_busy:bool,health_results:Vec<String>,
    history_busy:bool,history_view:history_view::View,
    unlock_credential_busy:bool,unlock_credential_confirm:bool,unlock_enroll:bool,
    unlock_password:Zeroizing<Vec<u8>>,unlock_focus:FocusHandle,
    #[cfg(target_os="macos")]
    show_inbox:bool,
    #[cfg(target_os="macos")]
    share_inbox:share_inbox::Controller,
    direct_draft:Editor,direct_focus:FocusHandle,label_draft:Editor,label_focus:FocusHandle,
    remote_enabled:bool,remote_startup:bool,remote_relay_only:bool,remote_advertise:bool,remote_query:bool,remote_fields:[Editor;5],remote_focus:[FocusHandle;5],
    #[cfg(feature="remote-connectivity")]
    remote_test:Option<mpsc::Receiver<std::io::Result<()>>>,
    #[cfg(feature="remote-connectivity")]
    turn_secret:Option<std::sync::Arc<turn_secret::TurnSecret>>,
    #[cfg(feature="remote-connectivity")]
    turn_keychain_busy:bool,
    #[cfg(feature="remote-connectivity")]
    turn_url:Editor,
    #[cfg(feature="remote-connectivity")]
    turn_user:Editor,
    #[cfg(feature="remote-connectivity")]
    turn_password:Zeroizing<Vec<u8>>,
    #[cfg(feature="remote-connectivity")]
    turn_focus:[FocusHandle;3],
    #[cfg(feature="remote-connectivity")]
    remote_controller:remote_controller::Controller,
    #[cfg(feature="remote-connectivity")]
    remote_peer:Editor,
    #[cfg(feature="remote-connectivity")]
    remote_peer_focus:FocusHandle,
    #[cfg(feature="remote-connectivity")]
    remote_text:Editor,
    #[cfg(feature="remote-connectivity")]
    remote_text_focus:FocusHandle,
    #[cfg(feature="remote-connectivity")]
    remote_job:Option<u64>,
    #[cfg(feature="remote-connectivity")]
    remote_seen:std::collections::BTreeSet<String>,
}
impl Desktop{
    fn new(rt:Runtime,close_policy:Rc<Cell<bool>>,cx:&mut Context<Self>)->Self{
        cx.on_app_quit(|this,_|{
            let _=this.rt.flush_profile();
            async {}
        }).detach();
        let timer=cx.background_executor().clone();
        cx.spawn(async move |this,cx|{
            loop{
                timer.timer(Duration::from_millis(200)).await;
                if this.update(cx,|view,cx|{view.tick();cx.notify();}).is_err(){break;}
            }
        }).detach();
        let auto_scan=rt.settings.auto_refresh_devices;
        let notifier=notifications::Notifier::new(rt.settings.native_notifications);
        let name_draft=Editor::new(rt.settings.device_name.clone());let listen_draft=Editor::new(rt.settings.listen.to_string());
        let remote_enabled=rt.settings.remote.enabled;
        let remote_fields=Self::remote_editors(&rt.settings.remote);
        let remote_startup=rt.settings.remote.connect_on_startup;
        let remote_relay_only=rt.settings.remote.relay_only;
        let remote_advertise=rt.settings.remote.advertise_presence;let remote_query=rt.settings.remote.query_presence;
        #[cfg(feature="remote-connectivity")]
        let remote_controller={
            let mut controller=remote_controller::Controller::default();
            if rt.settings.remote.startup_allowed(){
                controller.reconnect.enable(Instant::now());
                controller.status="Startup signaling scheduled…".into();
            }
            controller
        };
        Self{preview_after:Default::default(),pictures:Default::default(),updates:Default::default(),pulse_start:Instant::now(),root_focus:cx.focus_handle(),initial_focus:true,quit_prompt:false,network_edit:None,remote_ca_path:rt.settings.remote.ca_certificate.clone(),photo:photo::preview(&rt.settings),remote_enabled,remote_startup,remote_relay_only,remote_advertise,remote_query,remote_fields,remote_focus:std::array::from_fn(|_|cx.focus_handle()),#[cfg(feature="remote-connectivity")]remote_test:None,#[cfg(feature="remote-connectivity")]turn_secret:None,#[cfg(feature="remote-connectivity")]turn_keychain_busy:false,#[cfg(feature="remote-connectivity")]turn_url:Editor::default(),#[cfg(feature="remote-connectivity")]turn_user:Editor::default(),#[cfg(feature="remote-connectivity")]turn_password:Zeroizing::new(Vec::with_capacity(1024)),#[cfg(feature="remote-connectivity")]turn_focus:std::array::from_fn(|_|cx.focus_handle()),#[cfg(feature="remote-connectivity")]remote_controller,#[cfg(feature="remote-connectivity")]remote_peer:Editor::default(),#[cfg(feature="remote-connectivity")]remote_peer_focus:cx.focus_handle(),#[cfg(feature="remote-connectivity")]remote_text:Editor::default(),#[cfg(feature="remote-connectivity")]remote_text_focus:cx.focus_handle(),#[cfg(feature="remote-connectivity")]remote_job:None,#[cfg(feature="remote-connectivity")]remote_seen:Default::default(),rt,page:Page::Devices,text_mode:false,search:Editor::default(),search_focus:cx.focus_handle(),show_direct:false,settings_section:SettingsSection::Profile,peers:Vec::new(),selected:None,peer_details:false,file_details:false,refresh_metadata:false,photo_menu:false,scan:None,notice:String::new(),notice_timer:Default::default(),opening_picker:false,auto_scan,next_scan:Instant::now(),seen:HashMap::new(),pending_files:Selection::default(),draft:Editor::default(),draft_focus:cx.focus_handle(),name_draft,listen_draft,name_focus:cx.focus_handle(),listen_focus:cx.focus_handle(),tray_ready:false,close_policy,notifier,ime:Default::default(),integration:integration::Controller::new(),rates:rates::Rates::default(),preflight:preflight::Preflight::default(),transfer_filter:TransferFilter::All,retry_files:HashMap::new(),send_queue:send_queue::Queue::default(),review:Default::default(),review_focus:cx.focus_handle(),review_pages:HashMap::new(),recovery:recovery::Recovery::default(),picker_status:None,credential_status:None,health_busy:false,health_results:Vec::new(),history_busy:false,history_view:Default::default(),unlock_credential_busy:false,unlock_credential_confirm:false,unlock_enroll:false,unlock_password:Zeroizing::new(Vec::with_capacity(1024)),unlock_focus:cx.focus_handle(),#[cfg(target_os="macos")]show_inbox:false,#[cfg(target_os="macos")]share_inbox:Default::default(),direct_draft:Editor::default(),direct_focus:cx.focus_handle(),label_draft:Editor::default(),label_focus:cx.focus_handle()}
    }
    fn tick(&mut self){
        if let Err(e)=self.rt.poll_profile(){
            diagnostics::failure(diagnostics::Operation::SaveSettings,&e);
            self.notice=format!("Could not save device name: {e}");
        }
        self.notice_timer.update(&mut self.notice,Instant::now());
        if let Some(result)=self.notifier.test_result(){self.notice=result;}
        self.rt.reap_failed_receiver();
        self.notifier.categories(self.rt.settings.notify_requests,self.rt.settings.notify_results);
        #[cfg(feature="remote-connectivity")]
        {self.poll_remote_test();
        self.remote_controller.update_contacts(self.rt.settings.trusted_devices.keys().cloned().collect(),self.rt.settings.presence_viewers.iter().cloned().collect());
        if let Some(id)=self.remote_controller.poll(){self.remote_job=Some(id);self.page=Page::Transfers;self.transfer_filter=TransferFilter::All;self.notice=format!("Remote job #{id} started. Compare verification codes before transferring.");}
        if self.remote_job.is_some_and(|id|!self.rt.manager.snapshots().iter().any(|s|s.id==id&&!s.phase.terminal())){
            self.remote_job=None;self.remote_controller.reconnect.finished(Instant::now());
        }
        if !self.remote_controller.running()&&self.remote_job.is_none()&&self.remote_test.is_none()&&self.remote_controller.reconnect.take_due(Instant::now()){
            self.start_remote_worker();
        }
        let current:std::collections::BTreeSet<String>=self.remote_controller.invitations.iter().map(|i|i.session.clone()).collect();
        if current.iter().any(|id|!self.remote_seen.contains(id)){self.notifier.observe_invitation();}
        if current.is_empty(){self.notifier.clear_invitation();}
        self.remote_seen=current;}
        self.integration.poll();
        self.preflight.poll();
        if self.page==Page::Devices&&!self.text_mode&&!self.pending_files.is_empty()&&!self.preflight.busy()&&self.preflight.result().is_none(){
            if let Err(e)=self.preflight.start(self.pending_files.paths().to_vec()){
                diagnostics::failure(diagnostics::Operation::FileCheck,&e);
                self.preflight.stop();
                self.notice="Could not start file check. Retry from file options.".into();
            }
        }
        self.recovery.poll();
        #[cfg(target_os="macos")]
        if let Some(result)=self.share_inbox.poll(){
            match result{
                Ok(paths)=>{self.page=Page::Devices;self.stage_files(paths);},
                Err(_)=>self.notice="Share inbox batch unavailable or changed. Refresh and review again.".into(),
            }
        }
        self.dispatch_queue();
        self.poll_scan();
        self.pictures.poll(&self.peers,&self.rt);
        if let Some(message)=self.updates.poll(self.rt.settings.check_updates){self.notice=message;}
        if self.auto_scan&&self.page==Page::Devices&&self.scan.is_none()&&Instant::now()>=self.next_scan{self.refresh();}
        let snapshots=self.rt.manager.snapshots();
        self.rates.update(&snapshots,Instant::now());
        self.retry_files.retain(|id,_|snapshots.iter().any(|s|s.id==*id&&!matches!(s.phase,Phase::Completed|Phase::Declined)));
        self.seen.retain(|id,_|snapshots.iter().any(|s|s.id==*id));
        self.review_pages.retain(|id,_|snapshots.iter().any(|s|s.id==*id&&s.phase==Phase::AwaitingApproval));
        let has_pending=snapshots.iter().any(|s|matches!(s.phase,Phase::Verify|Phase::AwaitingApproval));
        if has_pending&&snapshots.iter().any(|s|!s.outgoing&&s.phase==Phase::AwaitingApproval&&self.seen.get(&s.id)!=Some(&s.phase)){
            self.notice="Incoming transfer ready for review in Transfers.".into();
        }
        for s in snapshots{
            if self.seen.insert(s.id,s.phase)!=Some(s.phase){self.notifier.observe(s.phase);}
        }
        self.notifier.flush(has_pending);
        // Tray, notification and remote-job navigation can change pages
        // without using the navigation buttons. Clear abandoned drafts too.
        if self.page!=Page::Settings||self.settings_section!=SettingsSection::Profile{
            self.clear_unlock_enrollment();self.unlock_credential_confirm=false;
        }
    }
    fn report<T>(&mut self,r:std::io::Result<T>,success:&str){self.notice=match r{Ok(_)=>success.into(),Err(e)=>format!("Operation failed: {e}")};}
    fn select_peer_key(&mut self,key:String){
        self.label_draft=Editor::new(self.rt.settings.trusted_devices.get(&key).cloned().unwrap_or_default());
        self.peer_details=false;self.selected=Some(key);
    }
    fn add_direct_peer(&mut self,text:&str){
        let result=direct_peer::parse(text,&self.rt.manager.public_id());
        let (address,key)=match result{Ok(pair)=>pair,Err(e)=>{self.notice=e.to_string();return;}};
        if self.peers.iter().filter(|p|p.manual&&p.key!=key).count()>=256{
            self.notice="Manual peer limit reached (256). Remove a manual peer first.".into();return;
        }
        self.peers.retain(|p|p.key!=key);
        self.peers.push(Peer{checksum:None,expires:None,key:key.clone(),name:"Manual peer".into(),address,kind:"Direct IP".into(),manual:true});
        self.select_peer_key(key);
        self.notice="Manual endpoint selected; no connection made. Verification is still required.".into();
    }
    fn paste_peer(&mut self,cx:&mut Context<Self>){
        let Some(text)=cx.read_from_clipboard().and_then(|item|item.text())else{self.notice="Clipboard has no text.".into();return;};
        self.add_direct_peer(&text);
    }
    fn select_saved_peer(&mut self,key:&str){
        let Some(address)=self.rt.settings.saved_endpoints.get(key).copied()else{self.notice="Saved endpoint unavailable.".into();return;};
        self.add_direct_peer(&format!("{address} {key}"));
        self.page=Page::Devices;
    }
    fn update_selected_label(&mut self){
        let Some(peer)=self.selected_peer()else{return;};
        let mut next=self.rt.settings.clone();
        let result=next.rename_remembered(&peer.key,self.label_draft.text().trim().to_owned()).and_then(|_|self.rt.save_settings(next));
        self.report(result,"Remembered device label saved.");
    }
    fn save_selected_endpoint(&mut self){
        let Some(peer)=self.selected_peer()else{return;};
        let mut next=self.rt.settings.clone();
        let result=next.save_endpoint(&peer.key,peer.address).and_then(|_|self.rt.save_settings(next));
        self.report(result,"Endpoint saved. Future sessions still require verification.");
    }

    fn send_clipboard(&mut self,cx:&mut Context<Self>){
        let Some(peer)=self.selected_peer()else{self.notice="Select a device first.".into();return;};
        let Some(text)=cx.read_from_clipboard().and_then(|v|v.text())else{self.notice="Clipboard contains no text.".into();return;};
        let r=self.rt.manager.send_text(peer.address,peer.key,text);
        self.report(r,"Text job started. Waiting for the recipient.");self.page=Page::Transfers;
    }
    // A drop or picker selection never starts network activity by itself.
    fn navigate(&mut self,page:Page){
        self.page=page;
        self.photo_menu=false;
        self.notice.clear();
        self.clear_unlock_enrollment();
        self.unlock_credential_confirm=false;
    }
    fn stage_window_drop(&mut self,paths:Vec<PathBuf>){
        self.handle_drop(None,paths);
    }
    fn handle_drop(&mut self,target:Option<&str>,paths:Vec<PathBuf>){
        let before=self.pending_files.len();
        let page=self.pending_files.page_index();
        if paths.is_empty(){return;}
        if let Some(key)=target{
            if !self.stage_for_peer(key,paths){diagnostics::record(Event::DropRejected);return;}
        }else if !self.stage_files(paths){diagnostics::record(Event::DropRejected);return;}
        self.navigate(Page::Devices);
        self.pending_files.remember_drop(before,page);
        let added=self.pending_files.len()-before;
        diagnostics::record(Event::DropStaged(added));
        if added==0{self.notice="These items are already in the selection.".into();}
    }
    fn undo_drop(&mut self){
        if self.pending_files.drop_count()==0{return;}
        self.pending_files.undo_drop();
        self.preflight.invalidate();
        self.refresh_metadata=true;
        self.notice="Last drop removed from selection.".into();
    }
    fn stage_files(&mut self,paths:Vec<PathBuf>)->bool{
        if paths.is_empty(){return false;}
        let before=self.pending_files.len();
        let selected=self.selected_peer().map(|peer|peer.key);
        match self.pending_files.add(paths){
            Ok(())=>{
                self.text_mode=false;
                let added=self.pending_files.len()-before;
                if added>0{self.refresh_metadata=true;if before==0{self.file_details=false;}self.preflight.invalidate();if before==0{if let Some(key)=selected{self.pending_files.assign(key);}}}
                self.notice.clear();true
            }
            Err(message)=>{self.notice=message.into();false}
        }
    }
    fn stage_for_peer(&mut self,key:&str,paths:Vec<PathBuf>)->bool{
        if !self.peers.iter().any(|p|p.key==key){self.notice="Device no longer available.".into();return false;}
        if paths.is_empty(){return false;}
        let before=self.pending_files.len();
        match self.pending_files.add_for(key,paths){
            Ok(())=>{
                self.text_mode=false;
                let added=self.pending_files.len()-before;
                if added>0{self.refresh_metadata=true;if before==0{self.file_details=false;}self.preflight.invalidate();}
                self.select_peer_key(key.to_owned());
                self.notice.clear();true
            }
            Err(message)=>{self.notice=message.into();false},
        }
    }
    fn set_auto_refresh(&mut self){
        let mut next=self.rt.settings.clone();next.auto_refresh_devices=!self.auto_scan;
        let result=self.rt.save_settings(next);
        if result.is_ok(){
            self.auto_scan=self.rt.settings.auto_refresh_devices;
            if self.auto_scan{self.refresh();}
        }
        self.report(result,"Auto-refresh preference saved.");
    }
    fn file_peer_allowed(&mut self,key:&str)->bool{
        if self.pending_files.accepts(key){true}
        else{self.notice="Staged files are assigned to another device. Review the selection and explicitly change its recipient.".into();false}
    }
    fn toggle_queue(&mut self){
        let pause=!self.send_queue.paused();self.send_queue.set_paused(pause);
        diagnostics::record(if pause{Event::QueuePaused}else{Event::QueueResumed});
    }
    fn dispatch_queue(&mut self){
        if self.send_queue.is_empty()||self.send_queue.paused(){return;}
        let manager=&self.rt.manager;
        match self.send_queue.dispatch(manager.available_slots()>0,|entry|{
            let address=entry.recipient.address;
            let key=entry.recipient.key.clone();
            let result=match &entry.payload{
                send_queue::Payload::Files(paths)=>manager.send_files(address,key.clone(),paths.clone()).inspect(|id|{
                    self.retry_files.insert(*id,(key,paths.clone()));
                }),
                send_queue::Payload::Text(text)=>manager.send_text(address,key,text.clone()),
            };
            result.inspect(|job|diagnostics::record(Event::QueueDispatched(entry.id,*job)))
        }){
            send_queue::Dispatch::Started(id)=>self.notice=format!("Queued transfer #{id} started."),
            send_queue::Dispatch::Paused(kind)=>{
                diagnostics::failure(diagnostics::Operation::Send,&kind.into());
                self.notice=format!("Queue paused: could not start job ({kind}). Review, remove or resume.");
            },
            _=>{}
        }
    }
    fn enqueue_selected(&mut self,files:bool){
        if !files&&self.ime.active(0){self.notice="Finish or cancel text composition before queueing.".into();return;}
        let Some(peer)=self.selected_peer()else{self.notice="Select a recipient first.".into();return;};
        if files&&!self.file_peer_allowed(&peer.key){return;}
        let recipient=send_queue::Recipient{address:peer.address,key:peer.key,label:peer.name};
        let payload=if files{send_queue::Payload::Files(self.pending_files.paths().to_vec())}
            else{send_queue::Payload::Text(self.draft.text().to_owned())};
        match self.send_queue.enqueue(recipient,payload){
            Ok(id)=>{
                diagnostics::record(Event::QueueAdded(id));
                if files{self.pending_files.clear();self.preflight.invalidate();}else{self.draft.clear();}
                self.transfer_filter=TransferFilter::All;self.page=Page::Transfers;
                self.notice=if self.send_queue.paused(){format!("Queued job #{id}; resume the queue when ready.")}
                    else{format!("Queued job #{id}; starts when a slot opens. The recipient must approve the transfer.")};
            }
            Err(e)=>self.notice=format!("Could not queue transfer: {e}"),
        }
    }
    fn tray_status(&self)->tray::Status{
            let jobs=self.rt.manager.snapshots();
            tray::Status{active:jobs.iter().filter(|s|!s.phase.terminal()).count(),
                pending:jobs.iter().filter(|s|matches!(s.phase,Phase::Verify|Phase::AwaitingApproval)).count(),
                queued:self.send_queue.len(),paused:self.send_queue.paused(),listening:self.rt.receiver_running(),
                invitations:{#[cfg(feature="remote-connectivity")]{self.remote_controller.invitations.len()}#[cfg(not(feature="remote-connectivity"))]{0}}}
    }
    fn request_quit(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.quit_prompt{return;}
        if !self.tray_status().has_work(){
            self.close_policy.set(false);
            cx.quit();
            return;
        }
        self.quit_prompt=true;
        let answer=window.prompt(gpui::PromptLevel::Warning,"Quit ShareCraft?",
            Some("Active transfers will stop. Queued transfers and pending requests will be discarded."),
            &["Cancel","Quit and cancel transfers"],cx);
        cx.spawn(async move|view,cx|{
            let quit=matches!(answer.await,Ok(1));
            let _=view.update(cx,|this,cx|{
                this.quit_prompt=false;
                if quit{this.close_policy.set(false);this.cancel_all_transfers();cx.quit();}
            });
        }).detach();
    }
    fn cancel_all_transfers(&mut self){
        self.send_queue.cancel_all();
        #[cfg(feature="remote-connectivity")]
        self.remote_controller.disconnect();
        self.rt.manager.cancel_all();
        self.notice="Queue cleared and paused; active cancellation requested.".into();
    }
    fn review_retry(&mut self,id:u64){
        if !self.pending_files.is_empty(){self.notice="Send or clear the current file selection first.".into();return;}
        let Some((key,paths))=self.retry_files.get(&id).cloned()else{self.notice="This retry is no longer available.".into();return;};
        if !self.rt.manager.snapshots().iter().any(|s|s.id==id&&matches!(s.phase,Phase::Failed|Phase::Cancelled)){return;}
        if !self.peers.iter().any(|p|p.key==key){self.notice="Original device unavailable. Refresh Devices and try again.".into();return;}
        self.stage_for_peer(&key,paths);
        if self.pending_files.recipient()==Some(&key){
            self.navigate(Page::Devices);
            self.notice="Review the current files before sending again. Compatible devices can resume interrupted data.".into();
            diagnostics::record(Event::RetryStaged);
        }
    }
    fn send_pending(&mut self){
        let Some(peer)=self.selected_peer()else{self.notice="Select a recipient first.".into();return;};
        if self.pending_files.is_empty()||!self.file_peer_allowed(&peer.key){return;}
        let paths=self.pending_files.paths().to_vec();
        let result=self.rt.manager.send_files(peer.address,peer.key.clone(),paths.clone());
        if let Ok(id)=&result{self.retry_files.insert(*id,(peer.key,paths));}
        if result.is_ok(){self.pending_files.clear();self.preflight.invalidate();self.transfer_filter=TransferFilter::All;self.page=Page::Transfers;}
        self.report(result,"File job started. Waiting for the recipient.");
    }
    fn send_draft(&mut self){
        if self.ime.active(0){self.notice="Finish or cancel text composition before sending.".into();return;}
        let Some(peer)=self.selected_peer()else{self.notice="Select a recipient first.".into();return;};
        if self.draft.is_empty(){self.notice="Enter text before sending.".into();return;}
        let result=self.rt.manager.send_text(peer.address,peer.key,self.draft.text().to_owned());
        if result.is_ok(){self.draft.clear();self.transfer_filter=TransferFilter::All;self.page=Page::Transfers;}
        self.report(result,"Text job started. Waiting for the recipient.");
    }
    fn apply_device_name(&mut self){
        let name=self.name_draft.text().trim();
        if name==self.rt.settings.device_name||widgets::profile_error(false,name).is_some(){return;}
        if let Err(e)=self.rt.edit_name(name){self.notice=format!("Could not update device name: {e}");}
    }
    fn finish_network_edit(&mut self){
        match self.network_edit.take(){
            Some(2)=>self.save_network(),
            Some(_)=>self.save_remote(),
            None=>{}
        }
    }
    fn save_network(&mut self){
        let mut next=self.rt.settings.clone();
        match self.listen_draft.text().trim().parse::<SocketAddr>(){
            Ok(addr) if addr==next.listen=>return,
            Ok(addr) if addr.port()!=0=>next.listen=addr,
            _=>{self.notice="Enter a valid listening address and port.".into();return;}
        }
        if let Err(e)=self.rt.save_settings(next){
            self.notice=format!("Address unchanged ({}): {e}",self.rt.listen);
        }
    }
    fn remote_editors(config:&sharecraft::remote_config::RemoteConfig)->[Editor;5]{
        [Editor::new(config.endpoint.map(|a|a.to_string()).unwrap_or_default()),
         Editor::new(config.server_name.clone()),
         Editor::new(config.ca_certificate.as_ref().map(|p|display_path(p)).unwrap_or_default()),
         Editor::new(config.stun_servers.join(", ")),Editor::new(config.ca_fingerprint.clone())]
    }
    fn remote_draft(&self)->std::io::Result<sharecraft::remote_config::RemoteConfig>{
        use std::io::{Error,ErrorKind};
        let endpoint=self.remote_fields[0].text().trim();
        let ca=self.remote_fields[2].text().trim();
        let config=sharecraft::remote_config::RemoteConfig{
            enabled:self.remote_enabled,
            connect_on_startup:self.remote_startup,
            relay_only:self.remote_relay_only,
            advertise_presence:self.remote_advertise,query_presence:self.remote_query,
            endpoint:if endpoint.is_empty(){None}else{Some(endpoint.parse::<SocketAddr>().map_err(|_|Error::new(ErrorKind::InvalidInput,"Use numeric IP:PORT for signaling."))?)},
            server_name:self.remote_fields[1].text().trim().to_owned(),
            ca_certificate:if ca.is_empty(){None}else{self.remote_ca_path.clone().filter(|p|display_path(p)==ca).or_else(||Some(PathBuf::from(ca)))},
            ca_fingerprint:self.remote_fields[4].text().trim().to_ascii_lowercase().replace(':',""),
            stun_servers:self.remote_fields[3].text().split(',').map(str::trim).filter(|s|!s.is_empty()).map(str::to_owned).collect(),
        };
        config.validate()?;Ok(config)
    }
    fn save_remote(&mut self){
        #[cfg(feature="remote-connectivity")]
        if self.turn_keychain_busy||self.remote_test.is_some()||self.remote_controller.running()||self.remote_controller.reconnect.wanted()||self.remote_job.is_some(){self.notice="Disconnect and finish remote operations before changing settings.".into();return;}
        if self.remote_draft().as_ref().ok()==Some(&self.rt.settings.remote){return;}
        let result=self.remote_draft().and_then(|config|{
            let mut next=self.rt.settings.clone();next.remote=config;
            self.rt.save_settings(next)
        });
        self.report(result,"Remote settings saved. No connection initiated.");
    }
    fn choose_remote_ca(&mut self,cx:&mut Context<Self>){
        if self.opening_picker{return;}
        self.opening_picker=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:true,directories:false,multiple:false,prompt:Some("Choose trusted DER CA certificate".into())});
        cx.spawn(async move|view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.opening_picker=false;
                if let Ok(Ok(Some(paths)))=result{
                    if let Some(path)=paths.first(){
                        if path.is_absolute()&&path.to_str().is_some(){this.remote_ca_path=Some(path.clone());this.remote_fields[2]=Editor::new(display_path(path));this.save_remote();}
                        else{this.notice="Choose an absolute Unicode certificate path.".into();}
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    #[cfg(feature="remote-connectivity")]
    fn test_remote(&mut self){
        if self.turn_keychain_busy||self.remote_test.is_some()||self.remote_controller.running()||self.remote_controller.reconnect.wanted()||self.remote_job.is_some(){self.notice="Finish or disconnect the existing remote connection first.".into();return;}
        let config=match self.remote_draft(){Ok(c)=>c,Err(e)=>{self.notice=format!("Invalid remote settings: {e}");return;}};
        let key=self.rt.key.clone();
        let(tx,rx)=mpsc::sync_channel(1);
        match thread::Builder::new().name("desktop-remote-test".into()).spawn(move||{
            let result=config.connect(&key).and_then(|mut client|client.ping());
            let _=tx.send(result);
        }){
            Ok(_)=>{self.remote_test=Some(rx);self.notice="Testing TLS and signaling identity…".into();}
            Err(e)=>self.notice=format!("Cannot start test ({})",e.kind()),
        }
    }
    #[cfg(feature="remote-connectivity")]
    fn poll_remote_test(&mut self){
        let Some(rx)=self.remote_test.as_ref()else{return;};
        match rx.try_recv(){
            Ok(result)=>{self.remote_test=None;self.notice=match result{Ok(())=>"TLS and signaling authentication succeeded. No transfer started.".into(),Err(e)=>format!("Remote test failed ({}). Check endpoint, CA, server name and allowlist.",e.kind())};}
            Err(mpsc::TryRecvError::Disconnected)=>{self.remote_test=None;self.notice="Remote test worker exited.".into();}
            Err(mpsc::TryRecvError::Empty)=>{}
        }
    }
    #[cfg(feature="remote-connectivity")]
    fn turn_idle(&self)->bool{
        !self.turn_keychain_busy&&!self.remote_controller.running()&&!self.remote_controller.reconnect.wanted()&&self.remote_job.is_none()&&self.remote_test.is_none()
    }
    #[cfg(feature="remote-connectivity")]
    fn turn_keychain(&mut self,action:u8,cx:&mut Context<Self>){
        if !self.turn_idle(){self.notice="Disconnect and finish remote operations before changing TURN credentials.".into();return;}
        let slot=turn_secret::slot(&self.rt.manager.public_id());
        match action{
            0|3|4=>{
                let result=if action==0{
                    turn_secret::TurnSecret::from_environment(&self.rt.settings.remote).and_then(|v|v.ok_or(std::io::ErrorKind::InvalidInput.into()))
                }else{
                    turn_secret::TurnSecret::from_input(self.turn_url.text().trim(),self.turn_user.text(),&self.turn_password,&self.rt.settings.remote)
                };
                let secret=match result{
                    Ok(secret)=>secret,
                    Err(_)=>{self.notice="Complete remote settings, then provide a valid TURN URL, username and password.".into();return;}
                };
                self.turn_password.zeroize();self.turn_password.clear();
                if action==4{
                    self.turn_secret=Some(std::sync::Arc::new(secret));
                    self.notice="TURN credentials loaded for this session only.".into();return;
                }
                self.turn_keychain_busy=true;
                let task=cx.write_credentials(&slot,"ShareCraft TURN",secret.bytes());
                cx.spawn(async move|view,cx|{
                    let result=task.await;
                    let _=view.update(cx,|this,cx|{
                        this.turn_keychain_busy=false;
                        if result.is_ok(){this.turn_secret=Some(std::sync::Arc::new(secret));this.notice="TURN credentials saved and loaded for this session.".into();}
                        else{this.notice="Could not save TURN credentials in the OS keychain.".into();}
                        cx.notify();
                    });
                }).detach();
            }
            1=>{
                self.turn_keychain_busy=true;
                let task=cx.read_credentials(&slot);
                cx.spawn(async move|view,cx|{
                    let result=task.await;
                    let _=view.update(cx,|this,cx|{
                        this.turn_keychain_busy=false;
                        match result{
                            Ok(Some((account,bytes)))=>{
                                let bytes=Zeroizing::new(bytes);
                                if account=="ShareCraft TURN"{
                                    match turn_secret::TurnSecret::decode(bytes,&this.rt.settings.remote){
                                        Ok(secret)=>{this.turn_secret=Some(std::sync::Arc::new(secret));this.notice="TURN credentials loaded for this session.".into();}
                                        Err(_)=>this.notice="Saved TURN credentials are invalid for current settings.".into(),
                                    }
                                }else{this.notice="Unexpected keychain credential account.".into();}
                            }
                            Ok(None)=>this.notice="No saved TURN credentials for this identity.".into(),
                            Err(_)=>this.notice="OS keychain unavailable or locked.".into(),
                        }
                        cx.notify();
                    });
                }).detach();
            }
            _=>{
                self.turn_keychain_busy=true;
                let task=cx.delete_credentials(&slot);
                cx.spawn(async move|view,cx|{
                    let result=task.await;
                    let _=view.update(cx,|this,cx|{
                        this.turn_keychain_busy=false;
                        if result.is_ok(){this.turn_secret=None;this.notice="Saved TURN credentials removed. Process environment, if configured, still applies.".into();}
                        else{this.notice="Could not remove saved TURN credentials.".into();}
                        cx.notify();
                    });
                }).detach();
            }
        }
    }
    #[cfg(feature="remote-connectivity")]
    fn turn_password_field(&self,c:Colors,window:&Window,cx:&mut Context<Self>)->impl IntoElement{
        let focus=self.turn_focus[2].clone();
        let focused=focus.is_focused(window);
        let input=Input{colors:c,focused,empty:self.turn_password.is_empty(),placeholder:"Relay password",error:None};
        input.frame("turn-password",&focus)
            .child(input.secret(masked(&self.turn_password))).on_click(move|_,window,_|window.focus(&focus))
            .on_key_down(cx.listener(|this,event:&KeyDownEvent,_,cx|{
                if this.turn_idle(){secret_edit(&mut this.turn_password,event);cx.notify();}
            }))
    }
    fn remote_settings(&self,c:Colors,window:&Window,cx:&mut Context<Self>)->Div{
        let body=panel(c).child("Remote connectivity")
            .child(subtitle("Experimental, opt-in. Configure a trusted signaling service; saving never connects.",c))
            .child(switch("remote-enable","Remote connectivity",c,self.remote_enabled,cx.listener(|this,_,_,cx|{this.remote_enabled=!this.remote_enabled;if !this.remote_enabled{this.remote_startup=false;this.remote_relay_only=false;this.remote_advertise=false;this.remote_query=false;}this.save_remote();cx.notify();})))
            .child(switch("remote-startup","Connect after unlock",c,self.remote_startup,cx.listener(|this,_,_,cx|{
                if this.remote_enabled&&!this.remote_relay_only{this.remote_startup=!this.remote_startup;}
                else{this.notice="Enable remote connectivity and disable relay-only mode to use startup connections.".into();}
                this.save_remote();cx.notify();
            })))
            .child(subtitle("Optional startup connection uses saved settings only after identity unlock. Relay-only mode always requires manual connection. Disconnect stops listening for this session.",c))
            .child(switch("remote-relay-only","Require TURN relay",c,self.remote_relay_only,cx.listener(|this,_,_,cx|{
                if this.remote_enabled{this.remote_relay_only=!this.remote_relay_only;if this.remote_relay_only{this.remote_startup=false;}}
                else{this.notice="Enable remote connectivity first.".into();}
                this.save_remote();cx.notify();
            })))
            .child(subtitle("Relay-only mode suppresses direct ICE candidates and requires valid TURN credentials. It does not affect LAN sharing.",c))
            .child(switch("remote-advertise","Advertise remote presence",c,self.remote_advertise,cx.listener(|this,_,_,cx|{
                if this.remote_enabled{this.remote_advertise=!this.remote_advertise;}else{this.notice="Enable remote connectivity first.".into();}this.save_remote();cx.notify();
            })))
            .child(switch("remote-query","Check remembered peers",c,self.remote_query,cx.listener(|this,_,_,cx|{
                if this.remote_enabled{this.remote_query=!this.remote_query;}else{this.notice="Enable remote connectivity first.".into();}this.save_remote();cx.notify();
            })))
            .child(subtitle("Both presence options are off by default. Advertising grants visibility only to explicitly enabled remembered peers (up to 64). Set individual permissions below; changes update the live connection. Both advertisement and queries disclose remembered peer keys to the signaling service. Save while disconnected.",c))
            .child(subtitle("Signaling server (numeric IP:PORT)",c)).child(self.field(5,c,window,cx))
            .child(subtitle("Expected TLS server name",c)).child(self.field(6,c,window,cx))
            .child(subtitle("Automatic system CA trust (default). Private CA: enter its independently verified SHA-256 fingerprint to retrieve it from the server.",c)).child(self.field(9,c,window,cx))
            .child(subtitle("Manual CA file (optional alternative to fingerprint)",c)).child(self.field(7,c,window,cx))
            .child(button("remote-ca-picker","Choose CA certificate",c,false,cx.listener(|this,_,_,cx|{this.choose_remote_ca(cx);cx.notify();})))
            .child(subtitle("STUN servers (optional, comma separated)",c)).child(self.field(8,c,window,cx))
            .child(subtitle("Leave both CA fields empty to use system trust. Fingerprint and manual file are mutually exclusive. TLS verification is mandatory.",c))
            .when(self.remote_draft().as_ref().ok()!=Some(&self.rt.settings.remote),|row|row
                .child(subtitle("Remote changes pending. Complete valid settings and disconnect active sessions.",c))
                .child(button("remote-reset","Revert pending edits",c,false,cx.listener(|this,_,_,cx|{
                    let config=&this.rt.settings.remote;
                    this.remote_enabled=config.enabled;this.remote_startup=config.connect_on_startup;
                    this.remote_relay_only=config.relay_only;this.remote_advertise=config.advertise_presence;this.remote_query=config.query_presence;
                    this.remote_ca_path=config.ca_certificate.clone();this.remote_fields=Self::remote_editors(config);this.network_edit=None;cx.notify();
                }))));
        #[cfg(feature="remote-connectivity")]
        let body=body.child(button("remote-test",if self.remote_test.is_some(){"Testing…"}else{"Test TLS connection"},c,false,cx.listener(|this,_,_,cx|{this.test_remote();cx.notify();})));
        #[cfg(feature="remote-connectivity")]
        let body=body.child(subtitle("TURN relay credentials: enter credentials for this session or save them in the OS keychain. Nothing is saved to settings.",c))
            .child(subtitle("TURN server URL",c)).child(self.field(12,c,window,cx))
            .child(subtitle("TURN username",c)).child(self.field(13,c,window,cx))
            .child(subtitle("TURN password (masked)",c)).child(self.turn_password_field(c,window,cx))
            .child(div().flex().flex_wrap().gap_2()
                .child(button("turn-use-session","Use for this session",c,true,cx.listener(|this,_,_,cx|{this.turn_keychain(4,cx);cx.notify();})))
                .child(button("turn-save-entered","Save in OS keychain",c,false,cx.listener(|this,_,_,cx|{this.turn_keychain(3,cx);cx.notify();})))
                .child(button("turn-clear-draft","Clear entered credentials",c,false,cx.listener(|this,_,_,cx|{if this.turn_idle(){this.turn_url=Editor::default();this.turn_user=Editor::default();this.turn_password.zeroize();this.turn_password.clear();}cx.notify();})))
                .child(button("turn-unload","Unload session credentials",c,false,cx.listener(|this,_,_,cx|{if this.turn_idle(){this.turn_secret=None;this.notice="Session TURN credentials unloaded; environment may still apply.".into();}cx.notify();}))))
            .child(subtitle(if self.turn_keychain_busy{"Keychain operation in progress…"}else if self.turn_secret.is_some(){"TURN credential loaded for this session"}else{"No saved TURN credential loaded; launch environment may apply"},c))
            .child(div().flex().flex_wrap().gap_2()
                .child(button("turn-save","Save environment TURN credentials",c,false,cx.listener(|this,_,_,cx|{this.turn_keychain(0,cx);cx.notify();})))
                .child(button("turn-load","Load saved TURN credentials",c,false,cx.listener(|this,_,_,cx|{this.turn_keychain(1,cx);cx.notify();})))
                .child(button("turn-remove","Remove saved TURN credentials",c,false,cx.listener(|this,_,_,cx|{this.turn_keychain(2,cx);cx.notify();}))));
        #[cfg(not(feature="remote-connectivity"))]
        let body=body.child(subtitle("Connection testing requires a build with the remote-connectivity feature.",c));
        body
    }
    #[cfg(feature="remote-connectivity")]
    fn connect_remote(&mut self){
        if self.turn_keychain_busy||self.remote_test.is_some()||self.remote_job.is_some(){self.notice="Finish the current remote operation first.".into();return;}
        if !self.rt.settings.remote.enabled{self.notice="Complete remote settings first.".into();return;}
        self.remote_controller.reconnect.enable(Instant::now());
        if self.remote_controller.reconnect.take_due(Instant::now()){self.start_remote_worker();}
    }
    #[cfg(feature="remote-connectivity")]
    fn start_remote_worker(&mut self){
        let result=self.remote_controller.start(self.rt.settings.remote.clone(),self.rt.key.clone(),self.rt.manager.clone(),self.rt.root.clone(),self.turn_secret.clone(),self.rt.settings.trusted_devices.keys().cloned().collect(),self.rt.settings.presence_viewers.iter().cloned().collect());
        if let Err(ref e)=result{if e.kind()==std::io::ErrorKind::InvalidInput{self.remote_controller.reconnect.disable();self.notice="Invalid remote configuration or missing TURN credentials. Review Settings before connecting.".into();return;}self.remote_controller.reconnect.failed(Instant::now());}
        self.report(result,"Connecting with saved remote settings.");
    }
    #[cfg(feature="remote-connectivity")]
    fn remote_devices(&self,c:Colors,window:&Window,cx:&mut Context<Self>)->Div{
        let controller=&self.remote_controller;
        let mut body=panel(c).child("Remote devices")
            .child(subtitle(if self.rt.settings.remote.relay_only{"Remote transport: TURN relay required"}else{"Remote transport: automatic ICE"},c))
            .child(subtitle(if controller.status.is_empty(){"Disconnected".to_string()}else{controller.status.clone()},c))
            .child(subtitle("Connect manually or enable Connect after unlock in Settings. Listening resumes after a job or temporary disconnect. Transfers are never retried. Only one remote job at a time.",c));
        if let Some(seconds)=controller.reconnect.retry_in(Instant::now()){
            body=body.child(div().flex().gap_2().items_center()
                .child(subtitle(format!("Reconnecting in {seconds}s"),c))
                .child(button("retry-signaling","Retry now",c,false,cx.listener(|this,_,_,cx|{
                    if this.remote_controller.reconnect.retry_in(Instant::now()).is_some(){this.remote_controller.reconnect.enable(Instant::now());}
                    cx.notify();
                }))));
        }
        if controller.running()||controller.reconnect.wanted(){
            body=body.child(button("remote-disconnect","Disconnect / stop reconnecting",c,false,cx.listener(|this,_,_,cx|{this.remote_controller.disconnect();cx.notify();})));
        }else if self.remote_job.is_none(){
            body=body.child(button("remote-connect","Connect to signaling",c,true,cx.listener(|this,_,_,cx|{this.connect_remote();cx.notify();})));
        }
        if !controller.connected||controller.busy(){return body;}
        body=body.child(subtitle("Recipient public key",c)).child(self.field(10,c,window,cx));
        for (key,label) in &self.rt.settings.trusted_devices{
            let k=key.clone();
            let label=format!("{label} · {}",controller.presence_label(key));
            body=body.child(button(format!("remote-peer-{key}"),label,c,false,cx.listener(move|this,_,_,cx|{this.remote_peer=Editor::new(k.clone());cx.notify();})));
        }
        body=body.child(subtitle("Send the files staged on this page or compose a remote message below. The recipient must accept the invitation, compare codes, and approve content.",c))
            .child(self.field(11,c,window,cx))
            .child(button("remote-send-text","Send text remotely",c,false,cx.listener(|this,_,_,cx|{
                let key=this.remote_peer.text().trim().to_owned();
                if key==this.rt.manager.public_id(){this.notice="Cannot send to your own identity.".into();return;}
                if this.ime.active(11){this.notice="Finish or cancel text composition before sending.".into();cx.notify();return;}
                let result=this.remote_controller.text(key,this.remote_text.text().to_owned());
                this.report(result,"Remote text request queued; draft retained.");cx.notify();
            })))
            .child(button("remote-send-files","Send staged files remotely",c,false,cx.listener(|this,_,_,cx|{
                let key=this.remote_peer.text().trim().to_owned();
                if key==this.rt.manager.public_id(){this.notice="Cannot send to your own identity.".into();return;}
                if !this.file_peer_allowed(&key){cx.notify();return;}
                let result=this.remote_controller.files(key,this.pending_files.paths().to_vec());
                this.report(result,"Remote file request queued; selection retained.");cx.notify();
            })))
            .child(subtitle("Incoming invitations",c));
        if controller.invitations.is_empty(){body=body.child(subtitle("No pending invitations.",c));}
        for invitation in &controller.invitations{
            let yes=invitation.session.clone();let no=yes.clone();
            let label=self.rt.settings.trusted_devices.get(&invitation.initiator).cloned().unwrap_or_else(||"Unknown peer".into());
            body=body.child(panel(c).child(label).child(subtitle(invitation.initiator.clone(),c))
                .child(div().flex().gap_2()
                    .child(button(format!("remote-accept-{yes}"),"Accept invitation",c,true,cx.listener(move|this,_,_,cx|{let r=this.remote_controller.decide(&yes,true);this.report(r,"Invitation decision queued.");cx.notify();})))
                    .child(button(format!("remote-decline-{no}"),"Decline",c,false,cx.listener(move|this,_,_,cx|{let r=this.remote_controller.decide(&no,false);this.report(r,"Invitation decision queued.");cx.notify();})))));
        }
        body
    }
    fn field_meta(&self,which:u8)->(FocusHandle,&Editor,&'static str,usize){
        match which{
            0=>(self.draft_focus.clone(),&self.draft,"Click and type a message",65536),
            1=>(self.name_focus.clone(),&self.name_draft,"Enter device name",256),
            14=>(self.search_focus.clone(),&self.search,"Find a device",256),
            2=>(self.listen_focus.clone(),&self.listen_draft,"0.0.0.0:52638",128),
            3=>(self.direct_focus.clone(),&self.direct_draft,"IP:PORT PUBLIC_KEY",512),
            #[cfg(feature="remote-connectivity")]
            10=>(self.remote_peer_focus.clone(),&self.remote_peer,"Recipient public key",128),
            #[cfg(feature="remote-connectivity")]
            11=>(self.remote_text_focus.clone(),&self.remote_text,"Type a remote message",65536),
            #[cfg(feature="remote-connectivity")]
            12=>(self.turn_focus[0].clone(),&self.turn_url,"turn:relay.example.org:3478",300),
            #[cfg(feature="remote-connectivity")]
            13=>(self.turn_focus[1].clone(),&self.turn_user,"Relay username",512),
            5..=9=>{let i=usize::from(which-5);(self.remote_focus[i].clone(),&self.remote_fields[i],["127.0.0.1:52639","localhost","Optional CA file","stun:example.org:3478","Optional private CA SHA-256 fingerprint"][i],[128,253,4096,4096,95][i])},
            _=>(self.label_focus.clone(),&self.label_draft,"Remembered device label",256),
        }
    }
    fn field(&self,which:u8,c:Colors,window:&Window,cx:&mut Context<Self>)->impl IntoElement{
        let (focus,editor,hint,limit)=self.field_meta(which);
        let multiline=matches!(which,0|11);
        let focused=focus.is_focused(window);
        let error=match which{
            1|2=>widgets::profile_error(which==2,editor.text()),
            3 if !editor.is_empty()=>direct_peer::parse(editor.text(),&self.rt.manager.public_id()).err().map(|_|"Enter a numeric IP:PORT and another device’s public key."),
            _=>None,
        };
        let input=Input{colors:c,focused,empty:editor.is_empty(),placeholder:hint,error};
        let mut field=input.frame(("edit",u32::from(which)),&focus).debug_selector(move||format!("field-{which}"));
        if which==14{field=field.flex().items_center().gap_2().child(Icon::Search.draw(c.muted,17.));}
        let field=self.native_field(field,which,focus.clone(),focused,input,c,cx);
        input.wrap(field.on_key_down(cx.listener(move|this,event:&KeyDownEvent,_,cx|{
                if this.ime.active(which){if event.keystroke.key=="escape"{this.ime.cancel();cx.stop_propagation();cx.notify();}return;}
                #[cfg(feature="remote-connectivity")]
                if matches!(which,12|13)&&!this.turn_idle(){return;}
                let k=&event.keystroke;
                if multiline&&matches!(k.key.as_str(),"up"|"down")
                    &&!k.modifiers.control&&!k.modifiers.platform&&!k.modifiers.alt&&!k.modifiers.function{
                    this.message_vertical(which,k.key=="down",k.modifiers.shift);
                    cx.stop_propagation();cx.notify();return;
                }
                if matches!(which,2|5..=9)&&k.key=="enter"{
                    this.network_edit=Some(which);this.finish_network_edit();cx.stop_propagation();cx.notify();return;
                }
                let target=this.input_parts(which).1;
                let before=matches!(which,2|5..=9).then(||target.text().to_owned());
                let shortcut=(k.modifiers.control||k.modifiers.platform)&&!k.modifiers.alt;
                let shift=k.modifiers.shift;
                let mut result=Ok(());
                // macOS uses Option for word navigation; other targets use Ctrl.
                let word_modifier=if cfg!(target_os="macos"){k.modifiers.alt&&!k.modifiers.control&&!k.modifiers.platform}else{k.modifiers.control&&!k.modifiers.alt&&!k.modifiers.platform};
                if word_modifier&&matches!(k.key.as_str(),"left"|"right"|"backspace"|"delete")&&!k.modifiers.function{
                    match k.key.as_str(){
                        "left"=>target.word_left(shift),
                        "right"=>target.word_right(shift),
                        "backspace"=>target.delete_word_left(),
                        "delete"=>target.delete_word_right(),
                        _=>unreachable!(),
                    }
                }else if shortcut{
                    match k.key.as_str(){
                        "a"=>target.select_all(),
                        "z" if shift=>target.redo(),
                        "z"=>target.undo(),
                        "y"=>target.redo(),
                        "c"|"x"=>{
                            if !target.selected().is_empty(){
                                cx.write_to_clipboard(ClipboardItem::new_string(target.selected().to_owned()));
                                if k.key=="x"{target.delete_selection();}
                            }
                        }
                        "v"=>{
                            if let Some(text)=cx.read_from_clipboard().and_then(|item|item.text()){
                                result=target.insert(&text,limit,multiline);
                            }
                        }
                        "home"=>target.home(shift,true),
                        "end"=>target.end(shift,true),
                        _=>return,
                    }
                }else{
                    if k.modifiers.control||k.modifiers.platform||k.modifiers.function{return;}
                    match k.key.as_str(){
                        "left"=>target.left(shift),
                        "right"=>target.right(shift),
                        "up" if multiline=>target.vertical(false,shift),
                        "down" if multiline=>target.vertical(true,shift),
                        "home"=>target.home(shift,false),
                        "end"=>target.end(shift,false),
                        "backspace"=>target.backspace(),
                        "delete"=>target.delete(),
                        "enter" if multiline=>result=target.insert("\n",limit,true),
                        _=>return, // GPUI delivers printable input through EntityInputHandler.
                    }
                }
                if let Err(message)=result{this.notice=message.into();}
                else if before.is_some_and(|s|s!=target.text()){this.network_edit=Some(which);}
                else if which==1{this.apply_device_name();}
                cx.stop_propagation();cx.notify();
            })))
    }
    fn choose_files(&mut self,dirs:bool,cx:&mut Context<Self>){
        if self.opening_picker{return;}
        self.opening_picker=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:!dirs,directories:dirs,multiple:true,prompt:Some("Select items to send".into())});
        cx.spawn(async move |view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.opening_picker=false;
                match result{
                    Ok(Ok(Some(paths))) if !paths.is_empty()=>{
                        this.stage_files(paths);
                    }
                    Ok(Ok(_))=>this.notice="Selection cancelled.".into(),
                    _=>this.notice="File picker unavailable. Check platform portal/file-dialog support.".into(),
                }
                cx.notify();
            });
        }).detach();
    }
    fn choose_root(&mut self,cx:&mut Context<Self>){
        if self.opening_picker{return;}
        self.opening_picker=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:false,directories:true,multiple:false,prompt:Some("Choose a private receive directory".into())});
        let background=cx.background_executor().clone();
        let mut draft=self.rt.settings.clone();
        cx.spawn(async move |view,cx|{
            let result=match picker.await{
                Ok(Ok(Some(paths))) if !paths.is_empty()=>{
                    draft.download_dir=paths.into_iter().next();
                    background.spawn(async move{setup_flow::writable_receive_path(&draft)}).await.map(Some)
                }
                Ok(Ok(_))=>Ok(None),
                _=>Err(std::io::Error::other("Native directory picker unavailable")),
            };
            let _=view.update(cx,|this,cx|{
                this.opening_picker=false;
                match result{
                    Ok(Some(path))=>{let mut s=this.rt.settings.clone();s.download_dir=Some(path);this.save(s);}
                    Ok(None)=>this.notice="Directory selection cancelled.".into(),
                    Err(e)=>this.notice=format!("Choose an existing writable receive directory: {e}"),
                }
                cx.notify();
            });
        }).detach();
    }
    fn save(&mut self,settings:Settings){
        let r=self.rt.save_settings(settings);
        self.report(r,"Settings updated.");
    }
    #[cfg(target_os="macos")]
    fn share_discard_idle(&self)->bool{
        if self.opening_picker||self.preflight.busy()||!self.pending_files.is_empty()||!self.send_queue.is_empty()
            ||self.share_inbox.busy()||self.rt.manager.snapshots().iter().any(|s|!s.phase.terminal()){return false;}
        #[cfg(feature="remote-connectivity")]
        if self.remote_controller.running()||self.remote_job.is_some()||self.remote_controller.reconnect.wanted(){return false;}
        true
    }
    #[cfg(target_os="macos")]
    fn share_inbox_panel(&self,c:Colors,cx:&mut Context<Self>)->Div{
        let mut card=panel(c).child("macOS Share inbox")
            .child(subtitle("Review files prepared by the Share Extension. Staging never sends them. Discard requires an empty selection, idle transfers and disconnected remote service.",c))
            .child(button("share-inbox-refresh",if self.share_inbox.busy(){"Checking…"}else{"Refresh Share inbox"},c,false,cx.listener(|this,_,_,cx|{
                if !this.share_inbox.busy(){
                    if this.share_inbox.refresh().is_err(){this.notice="Could not start Share inbox check.".into();}
                    cx.notify();
                }
            })));
        match &self.share_inbox.result{
            None=>{},
            Some(Err(_))=>{card=card.child(subtitle("Share inbox unavailable. Requires a signed app with its matching App Group entitlement.",c));},
            Some(Ok(inventory))=>{
                if inventory.batches.is_empty(){card=card.child(subtitle("No valid published batches.",c));}
                for batch in &inventory.batches{
                    let id=batch.id.clone();let discard_id=id.clone();
                    card=card.child(div().flex().items_center().justify_between().gap_2()
                        .child(file_icons::folder(32.))
                        .child(subtitle(format!("Batch {} · {} file(s) · {} bytes",&batch.id[..8],batch.count,batch.bytes),c))
                        .child(button(format!("share-inbox-stage-{}",batch.id),"Add to selection",c,false,cx.listener(move|this,_,_,cx|{
                            if !this.share_inbox.busy(){
                                if this.share_inbox.stage(id.clone()).is_err(){this.notice="Batch unavailable. Refresh Share inbox.".into();}
                                cx.notify();
                            }
                        })))
                        .child(button(format!("share-inbox-discard-{}",batch.id),"Discard copy",c,false,cx.listener(move|this,_,_,cx|{
                            if this.share_discard_idle(){this.share_inbox.request_discard(discard_id.clone(),false);}
                            else{this.notice="Clear selection and finish file, queue and remote operations before discarding.".into();}
                            cx.notify();
                        }))));
                }
                for id in &inventory.partial_ids{
                    let key=id.clone();
                    card=card.child(div().flex().items_center().justify_between().gap_2()
                        .child(subtitle(format!("Incomplete batch {}",&id[..8]),c))
                        .child(button(format!("share-inbox-partial-{id}"),"Discard incomplete",c,false,cx.listener(move|this,_,_,cx|{
                            if this.share_discard_idle(){this.share_inbox.request_discard(key.clone(),true);}
                            else{this.notice="Clear selection and finish file, queue and remote operations before discarding.".into();}
                            cx.notify();
                        }))));
                }
                if inventory.partial>0||inventory.invalid>0{
                    card=card.child(subtitle(format!("{} incomplete · {} invalid or unsupported. Preserved for explicit recovery.",inventory.partial,inventory.invalid),c));
                }
            }
        }
        if let Some((id,partial))=&self.share_inbox.confirm{
            card=card.child(panel(c).child(format!("Permanently discard {}batch {}?",if *partial{"incomplete "}else{""},&id[..8]))
                .child(subtitle("Only the private inbox copy will be removed. Original files are not changed.",c))
                .child(div().flex().gap_2()
                    .child(button("share-discard-cancel","Keep copy",c,false,cx.listener(|this,_,_,cx|{this.share_inbox.confirm=None;cx.notify();})))
                    .child(button("share-discard-confirm","Permanently discard",c,false,cx.listener(|this,_,_,cx|{
                        if !this.share_discard_idle(){this.notice="File or remote operation is active. Discard not performed.".into();}
                        else{this.notice=match this.share_inbox.discard_confirmed(){
                            Ok(())=>"Private inbox copy discarded.".into(),
                            Err(_)=>"Discard incomplete or unavailable. Refresh inbox; unexpected files are preserved.".into(),
                        };}
                        cx.notify();
                    })))));
        }
        card
    }
    fn listener_avatar(&self,c:Colors,online:bool,cx:&mut Context<Self>)->impl IntoElement{
        // Reuse the desktop tick. Only a live, advertised receiver pulses.
        let s=&self.rt.settings;
        let color=if !self.rt.receiver_running(){c.error}
            else if online{c.online}
            else if !s.discoverable{c.focus}
            else{0xe89c32};
        let alpha=if online{match (self.pulse_start.elapsed().as_millis()/200)%10{
            0|2=>255,1|3=>210,_=>162
        }}else{255};
        let fallback=if s.avatar_style==0{device_avatar(&self.rt.manager.public_id(),c)}
            else{widgets::initials(&s.device_name,s.avatar_style,38.,c).rounded(px(9.))};
        div().id("listener-avatar").debug_selector(||"listener-avatar".into())
            .size(px(44.)).flex_none().rounded(px(12.)).border_2()
            .border_color(gpui::rgba((color<<8)|alpha)).p(px(1.)).cursor_pointer()
            .child(photo::sidebar(&self.photo,s,fallback))
            .on_click(cx.listener(|this,_,_,cx|{
                this.navigate(Page::Settings);this.settings_section=SettingsSection::Network;cx.notify();
            }))
    }
    fn profile_avatar(&self,c:Colors,side:f32)->Div{
        let s=&self.rt.settings;
        let fallback=if s.avatar_style==0{device_avatar(&self.rt.manager.public_id(),c)}
            else{widgets::initials(&s.device_name,s.avatar_style,side,c)};
        photo::avatar(&self.photo,s,side,fallback)
    }
    fn recovery_panel(&self,c:Colors,cx:&mut Context<Self>)->Div{
        use sharecraft::transfer::BatchStatus;
        let mut section=panel(c).child("Received batches")
            .child(subtitle("Inspect received batches. Abandoned leased partials can be quarantined without deleting or publishing their bytes.",c));
        if self.recovery.busy(){return section.child(subtitle(if self.recovery.quarantining{"Quarantining batch…"}else{"Inspecting local directory…"},c));}
        section=section.child(button("recovery","Refresh received batches",c,false,cx.listener(|this,_,_,cx|{
            let result=this.recovery.refresh(this.rt.root.clone());
            this.report(result,"Inspecting local receive directory.");cx.notify();
        })));
        if let Some(message)=&self.recovery.message{section=section.child(subtitle(message.clone(),c));}
        if let Some(result)=self.recovery.result.as_ref(){
            match result{
                Err(kind)=>section=section.child(subtitle(format!("Inventory failed ({kind})."),c)),
                Ok(inventory)=>{
                    let published=inventory.batches.iter().filter(|b|b.status==BatchStatus::Published).count();
                    let quarantined=inventory.batches.iter().filter(|b|b.status==BatchStatus::Quarantined).count();
                    section=section.child(subtitle(format!("{published} published · {} incomplete or active · {quarantined} quarantined · {} entries scanned",inventory.batches.len()-published-quarantined,inventory.scanned),c));
                    if inventory.limited{section=section.child(subtitle("Inventory limit reached; results are not exhaustive.",c));}
                    if inventory.batches.is_empty(){section=section.child(subtitle("No recognized batches found.",c));}
                    for (index,batch) in self.recovery.visible().iter().enumerate(){
                        let directory=batch.directory.clone();let quarantine=directory.clone();let expected=batch.status;
                        let mut row=div().flex().items_center().justify_between().gap_2()
                            .child(file_icons::folder(36.))
                            .child(div().flex_1().min_w_0().flex().flex_col().gap_1()
                                .child(format!("{:?}",directory.file_name().unwrap_or_default()))
                                .child(subtitle(match expected{BatchStatus::Published=>"Published",BatchStatus::IncompleteOrActive=>"Incomplete or active — quarantine only if writer is absent",BatchStatus::Quarantined=>"Quarantined — incomplete, not verified"},c)))
                            .child(button(format!("reveal-batch-{index}"),"Show in file manager",c,false,cx.listener(move|this,_,_,cx|{
                                match sharecraft::transfer::checked_batch_directory(&this.rt.root,&directory,expected){
                                    Ok(target)=>{cx.reveal_path(&target);this.notice="File manager reveal requested.".into();}
                                    Err(e)=>this.notice=format!("Batch changed or cannot be revealed ({}). Refresh inventory.",e.kind()),
                                }cx.notify();
                            })));
                        if expected==BatchStatus::IncompleteOrActive{
                            row=row.child(button(format!("quarantine-batch-{index}"),"Quarantine",c,false,cx.listener(move|this,_,_,cx|{
                                this.recovery.confirm=Some(quarantine.clone());cx.notify();
                            })));
                        }
                        section=section.child(row);
                    }
                    if let Some(directory)=self.recovery.confirm.as_ref(){
                        section=section.child(panel(c).child(format!("Quarantine {:?}?",directory.file_name().unwrap_or_default()))
                            .child(subtitle("Retains incomplete bytes locally. The active writer lease must be available; older unleased batches are refused. This does not resume or verify the transfer.",c))
                            .child(div().flex().gap_2()
                                .child(button("cancel-quarantine","Cancel",c,false,cx.listener(|this,_,_,cx|{this.recovery.confirm=None;cx.notify();})))
                                .child(button("confirm-quarantine","Quarantine copy",c,true,cx.listener(|this,_,_,cx|{
                                    let result=this.recovery.quarantine(this.rt.root.clone());
                                    this.report(result,"Checking batch lease and quarantining if abandoned.");cx.notify();
                                })))));
                    }
                    if self.recovery.page_count()>1{
                        section=section.child(div().flex().items_center().gap_2()
                            .child(button("previous-batch","Previous",c,false,cx.listener(|this,_,_,cx|{this.recovery.previous();cx.notify();})))
                            .child(subtitle(format!("Page {} of {}",self.recovery.page()+1,self.recovery.page_count()),c))
                            .child(button("next-batch","Next",c,false,cx.listener(|this,_,_,cx|{this.recovery.next();cx.notify();}))));
                    }
                }
            }
        }
        section
    }
}
impl Render for Desktop{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if std::mem::take(&mut self.initial_focus){window.focus(&self.root_focus);}
        // Commit complete network fields on blur or Enter, never a partial port while typing.
        if let Some(field)=self.network_edit{
            let focused=if field==2{self.listen_focus.is_focused(window)}else{self.remote_focus[usize::from(field-5)].is_focused(window)};
            if !focused||self.page!=Page::Settings||self.settings_section!=SettingsSection::Network{self.finish_network_edit();}
        }
        if std::mem::take(&mut self.refresh_metadata){
            for path in self.pending_files.paths(){file_icons::invalidate(path,cx);}
        }
        if self.ime.has_stale_owner(self.input_owner_for_render(window)){self.ime.cancel();}
        if self.input_owner_for_render(window).is_none(){self.ime.drag_owner=None;*self.ime.geometry.borrow_mut()=None;}

        let c=Theme::current(&self.rt.settings).colors();
        let jobs=self.rt.manager.snapshots();
        let overlay=self.incoming(&jobs,c,window,cx);
        let pending=jobs.iter().filter(|s|matches!(s.phase,Phase::Verify|Phase::AwaitingApproval)).count();
        let active=jobs.iter().filter(|s|!s.phase.terminal()).count();
        let expanded=self.rt.settings.sidebar_expanded;
        let mut nav=div().debug_selector(||"sidebar".into()).w(px(if expanded{208.}else{69.}))
            .flex_none().flex().flex_col().gap_2().p_3().bg(rgb(c.rail)).border_r_1().border_color(rgb(c.border))
            .child(widgets::sidebar_toggle(expanded,c,cx.listener(|this,_,_,cx|{
                let mut next=this.rt.settings.clone();
                next.sidebar_expanded=!next.sidebar_expanded;
                if let Err(e)=this.rt.save_settings(next){this.notice=format!("Could not save sidebar preference. {e}");}
                cx.notify();
            })));
        for (page,icon) in [(Page::Devices,Icon::Laptop),(Page::Transfers,Icon::Transfers),(Page::History,Icon::History),(Page::Settings,Icon::Settings)]{
            if page==Page::Settings{nav=nav.child(div().flex_1());}
            let count=if page==Page::Transfers{active+self.send_queue.len()}else{0};
            nav=nav.child(widgets::navigation(page.label(),icon,c,self.page==page,count,expanded,cx.listener(move|this,_,_,cx|{
                this.navigate(page);cx.notify();
            })));
        }
        let (status,online)=self.rt.sidebar_status();
        nav=nav.child(div().debug_selector(||"profile-footer".into()).flex_none().flex().items_center().gap_2().pt_3().border_t_1().border_color(rgb(c.border))
            .child(self.listener_avatar(c,online,cx))
            .when(expanded,|footer|footer.child(div().flex_1().min_w_0().flex().flex_col()
                .child(div().w_full().font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(self.rt.settings.device_name.clone()))
                .child(div().flex().w_full().min_w_0().items_center().gap_1()
                    .when(online,|d|d.child(widgets::status_dot(c)))
                    .child(subtitle(status,c).debug_selector(||"profile-status".into()).min_w_0().flex_1().truncate())))));
        let content=match self.page{
            Page::Devices=>self.devices(c,window,cx),Page::Transfers=>self.transfers(c,cx),Page::History=>self.history(c,cx),
            Page::Settings=>self.settings(c,window,cx),
        };
        // GPUI consumes a drop on the innermost matching element first, so
        // dropping on a device keeps its explicit recipient assignment.
        let blocked=overlay.is_some()||self.quit_prompt;
        div().id("desktop-window").track_focus(&self.root_focus)
            .on_key_down(cx.listener(move|this,event:&KeyDownEvent,window,cx|{
                let k=&event.keystroke;
                if blocked||this.opening_picker||k.modifiers.alt||k.modifiers.shift||!(k.modifiers.control||k.modifiers.platform){return;}
                if this.input_owner_for_render(window).is_some_and(|which|this.ime.active(which)){return;}
                let page=match k.key.as_str(){
                    "1"|"f"=>Page::Devices,"2"=>Page::Transfers,"3"=>Page::History,"4"=>Page::Settings,_=>return
                };
                this.navigate(page);
                if k.key=="f"{this.search.select_all();window.focus(&this.search_focus);}
                else{window.focus(&this.root_focus);}
                cx.stop_propagation();cx.notify();
            })).size_full().relative().flex().bg(rgb(c.bg)).text_color(rgb(c.text))
            .on_drop(cx.listener(|this,paths:&ExternalPaths,_,cx|{
                this.stage_window_drop(paths.paths().to_vec());
                cx.notify();
            }))
            .child(nav)
            .child(div().flex_1().min_w_0().min_h_0().flex().flex_col()
                .child(div().id(("content-scroll",match self.page{Page::Settings=>100+self.settings_section as u32,Page::Transfers=>200+self.transfer_filter as u32,_=>self.page as u32})).flex_1().min_h_0().p_5()
                    .when(self.page==Page::Devices,|body|body.overflow_hidden())
                    .when(self.page!=Page::Devices,|body|body.overflow_y_scroll()).child(content))
                .when(!self.notice.is_empty()||pending>0,|body|body.child(div().flex_none().px_4().py_2().flex().items_center().gap_2().border_t_1().border_color(rgb(c.border))
                    .child(div().flex_1().min_w_0().child(subtitle(self.notice.clone(),c)))
                    .when(pending>0,|row|row.child(button("review-incoming",format!("Review pending ({pending})"),c,true,cx.listener(|this,_,_,cx|{this.review.reopen();this.page=Page::Transfers;this.transfer_filter=TransferFilter::Pending;cx.notify();}))))
                    .when(!self.notice.is_empty(),|row|row.child(button("dismiss-notice","Dismiss",c,false,cx.listener(|this,_,_,cx|{this.notice.clear();this.notice_timer=Default::default();cx.notify();}))))))
                .when(self.page==Page::Devices,|body|body.when_some(jobs.iter().find(|job|job.phase==Phase::Transferring&&job.total>0),|body,job|{
                    let fraction=job.done as f32/job.total as f32;
                    body.child(div().flex_none().flex().items_center().gap_3().p_3().border_t_1().border_color(rgb(c.border)).bg(rgb(c.panel))
                        .child(heading(if job.outgoing{Icon::Upload}else{Icon::Download},if job.outgoing{"Sending"}else{"Receiving"},c))
                        .child(div().flex_1().child(progress(c,fraction)))
                        .child(subtitle(format!("{} / {}",rates::bytes(job.done),rates::bytes(job.total)),c))
                        .child(button("live-transfers","Transfers",c,false,cx.listener(|this,_,_,cx|{this.page=Page::Transfers;this.transfer_filter=TransferFilter::Active;cx.notify();}))))
                })))
            .when_some(overlay,|root,dialog|root.child(dialog))
    }
}
/// Startup is a separate view so missing configuration is not a fatal GUI exit.
#[derive(Clone,Copy,PartialEq,Eq)]
enum IdentityMode{Existing,Create,Temporary,Unavailable}
/// Owns typed secret bytes; the rendered tree contains only mask glyphs.
/// This deliberately minimal keyboard control does not accept clipboard/IME input.
fn secret_edit(value:&mut Zeroizing<Vec<u8>>,event:&KeyDownEvent){
    let k=&event.keystroke;
    if k.modifiers.control||k.modifiers.platform||k.modifiers.function{return;}
    if k.key=="backspace"{
        if let Some(n)=std::str::from_utf8(value).ok().and_then(|s|s.char_indices().last().map(|(i,_)|i)){
            value[n..].zeroize();value.truncate(n);
        }
    }else if let Some(text)=&k.key_char{
        if !text.chars().any(char::is_control)&&value.len()+text.len()<=1024{value.extend_from_slice(text.as_bytes());}
    }
}
fn masked(value:&[u8])->String{
    let n=std::str::from_utf8(value).map(|s|s.chars().count()).unwrap_or(0);
    "•".repeat(n.min(64))
}
struct Ready{rt:Runtime,via_keychain:bool,remember:Option<(String,Zeroizing<Vec<u8>>)>}
struct Launch{
    settings:Option<Settings>,path:Option<PathBuf>,step:SetupStep,
    identity_path:Option<PathBuf>,mode:IdentityMode,
    password:Zeroizing<Vec<u8>>,confirmation:Zeroizing<Vec<u8>>,
    password_focus:FocusHandle,confirm_focus:FocusHandle,
    setup_photo:Option<std::sync::Arc<gpui::RenderImage>>,
    avatar_menu:bool,advanced:bool,last_step:Option<SetupStep>,
    ime:native_input::State,setup_name:Editor,setup_name_focus:FocusHandle,setup_listen:Editor,setup_listen_focus:FocusHandle,
    restore_source:Option<PathBuf>,replacement:bool,original_slot:Option<String>,remember:bool,checked_keychain:bool,keychain_busy:bool,forget_confirm:bool,
    starting:Option<mpsc::Receiver<std::io::Result<Ready>>>,
    desktop:Option<gpui::Entity<Desktop>>,
    notice:String,picking:bool,
    initial_paths:Vec<PathBuf>,
    instance:instance::Primary,
    native_events:mpsc::Receiver<Result<Vec<PathBuf>,&'static str>>,
    tray:Option<tray::Tray>,tray_retry:Option<Instant>,tray_pixels:Option<mpsc::Receiver<std::io::Result<Option<Vec<u8>>>>>,close_policy:Rc<Cell<bool>>,
    last_status:Option<tray::Status>,
}
impl Launch{
    fn new(initial_paths:Vec<PathBuf>,instance:instance::Primary,native_events:mpsc::Receiver<Result<Vec<PathBuf>,&'static str>>,window_handle:gpui::WindowHandle<Launch>,close_policy:Rc<Cell<bool>>,cx:&mut Context<Self>)->Self{
        let loaded=sharecraft::state::config_root().and_then(|p|{
            let path=p.join("settings.json");
            let fresh=!path.try_exists()?;
            Settings::load(&path).map(|mut settings|{if fresh{settings.dark_theme=false;settings.avatar_style=1;}(path,settings)})
        });
        let (path,settings,mut notice)=match loaded{
            Ok((p,s))=>(Some(p),Some(s),String::new()),
            Err(e)=>(None,None,format!("Cannot load configuration: {e}. Existing settings were not modified.")),
        };
        if let Some(s)=&settings{platform_log::configure(s);}
        let (identity_path,mode)=match identity_store::default_path(){
            Ok(p)=>match std::fs::symlink_metadata(&p){
                Ok(_)=>(Some(p),IdentityMode::Existing),
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(Some(p),IdentityMode::Create),
                Err(_)=>{notice="Cannot inspect identity file; check permissions.".into();(Some(p),IdentityMode::Unavailable)}
            },
            Err(_)=>{notice="Cannot locate identity file.".into();(None,IdentityMode::Unavailable)}
        };
        let timer=cx.background_executor().clone();
        cx.spawn(async move|_this,cx|{
            loop{
                timer.timer(Duration::from_millis(100)).await;
                if window_handle.update(cx,|view,window,cx|{view.poll_forward(window,cx);view.poll(cx);view.poll_tray(window,cx);}).is_err(){break;}
            }
        }).detach();
        let setup_name=Editor::new(settings.as_ref().map(|s|s.device_name.clone()).unwrap_or_default());
        let setup_listen=Editor::new(settings.as_ref().map(|s|s.listen.to_string()).unwrap_or_default());
        let step=if settings.as_ref().is_some_and(|s|setup_flow::receive_path(s).is_ok()){SetupStep::Identity}else{SetupStep::Profile};
        Self{setup_photo:settings.as_ref().and_then(photo::preview),avatar_menu:false,advanced:false,last_step:None,settings,path,step,identity_path,mode,ime:Default::default(),setup_name,setup_name_focus:cx.focus_handle(),setup_listen,setup_listen_focus:cx.focus_handle(),password:Zeroizing::new(Vec::with_capacity(1024)),confirmation:Zeroizing::new(Vec::with_capacity(1024)),password_focus:cx.focus_handle(),confirm_focus:cx.focus_handle(),restore_source:None,replacement:false,original_slot:None,remember:false,checked_keychain:false,keychain_busy:false,forget_confirm:false,starting:None,desktop:None,notice,picking:false,initial_paths,instance,native_events,tray:None,tray_retry:None,tray_pixels:None,close_policy,last_status:None}
    }
    fn stage_launch(&mut self,paths:Vec<PathBuf>,window:&mut Window,cx:&mut Context<Self>){
        foreground(window,cx);
        if let Some(desktop)=&self.desktop{
            desktop.update(cx,|view,cx|{
                view.navigate(Page::Devices);
                if paths.is_empty(){view.notice="ShareCraft is already running.".into();}
                else{view.stage_files(paths);}
                cx.notify();
            });
        }else{
            match native_open::merge_paths(&self.initial_paths,paths){
                Ok(next)=>self.initial_paths=next,
                Err(message)=>{self.notice=message.into();cx.notify();return;}
            }
            self.notice=format!("{} launch item(s) staged for review after identity unlock.",self.initial_paths.len());
        }
        cx.notify();
    }
    fn poll_forward(&mut self,window:&mut Window,cx:&mut Context<Self>){
        for _ in 0..4{
            let Some(paths)=self.instance.try_recv()else{break;};
            self.stage_launch(paths,window,cx);
        }
        for _ in 0..4{
            match self.native_events.try_recv(){
                Ok(Ok(paths))=>self.stage_launch(paths,window,cx),
                Ok(Err(message))=>{
                    if let Some(desktop)=&self.desktop{desktop.update(cx,|view,cx|{view.notice=message.into();cx.notify();});}
                    else{self.notice=message.into();}
                    cx.notify();
                }
                Err(_)=>break,
            }
        }
    }
    fn poll_registration(&mut self,cx:&mut Context<Self>){
        let Some(desktop)=self.desktop.clone()else{return;};
        if (self.tray.is_none()||cfg!(any(target_os="linux",target_os="freebsd")))&&self.tray_retry.is_none_or(|when|Instant::now()>=when){
            if self.tray_pixels.is_none(){
                let (tx,rx)=mpsc::sync_channel(1);
                let existing=self.tray.is_some();
                let _=thread::Builder::new().name("tray-registration".into()).spawn(move||{let _=tx.send(tray::prepare(existing));});
                self.tray_pixels=Some(rx);
            }
            let pixels=match self.tray_pixels.as_ref().unwrap().try_recv(){
                Ok(result)=>result,
                Err(mpsc::TryRecvError::Empty)=>return,
                Err(_)=>Err(std::io::Error::other("tray image worker unavailable")),
            };
            self.tray_pixels=None;
            let initial=self.tray_retry.is_none()||self.tray.is_some();
            self.tray_retry=Some(Instant::now()+Duration::from_secs(30));
            self.tray=match pixels.and_then(|image|image.map(tray::Tray::new).transpose()){
                Ok(None)=>return,
                Ok(Some(tray))=>{diagnostics::record(Event::TrayReady);Some(tray)},
                Err(e)=>{diagnostics::failure(diagnostics::Operation::Tray,&e);eprintln!("ShareCraft: native tray unavailable");None}
            };
            let available=self.tray.is_some();
            desktop.update(cx,|view,cx|{
                view.tray_ready=available;
                view.close_policy.set(tray::minimize_on_close(view.rt.settings.background_on_close,available,true));
                if !available&&initial{view.notice="Tray unavailable. Closing exits ShareCraft. Retrying in 30 seconds.".into();}
                cx.notify();
            });
        }
    }
    fn poll_tray(&mut self,window:&mut Window,cx:&mut Context<Self>){
        self.poll_registration(cx);
        let Some(desktop)=self.desktop.clone()else{return;};
        let status=desktop.read(cx).tray_status();
        if self.last_status!=Some(status){
            let title=if status.pending>0{format!("ShareCraft — {} awaiting review",status.pending)}else if status.invitations>0{format!("ShareCraft — {} incoming invitations",status.invitations)}else{"ShareCraft".into()};
            window.set_window_title(&title);self.last_status=Some(status);
        }
        // Notification callbacks only navigate, never approve or start a job.
        for _ in 0..4{
            let route=desktop.update(cx,|view,_|view.notifier.next_navigation());
            let Some(route)=route else{break;};
            let valid=desktop.update(cx,|view,cx|{
                match route{
                    notifications::Navigation::Review=>{
                        if !view.rt.manager.snapshots().iter().any(|s|matches!(s.phase,Phase::Verify|Phase::AwaitingApproval)){return false;}
                        view.review.reopen();view.page=Page::Transfers;view.transfer_filter=TransferFilter::Pending;
                    }
                    notifications::Navigation::Devices=>{
                        #[cfg(feature="remote-connectivity")]
                        {if view.remote_controller.invitations.is_empty(){return false;}}
                        #[cfg(not(feature="remote-connectivity"))]
                        {return false;}
                        #[cfg(feature="remote-connectivity")]
                        {view.page=Page::Devices;}
                    }
                    notifications::Navigation::Transfers=>{view.page=Page::Transfers;view.transfer_filter=TransferFilter::All;}
                }
                cx.notify();true
            });
            if valid{foreground(window,cx);}
        }
        if let Some(tray)=self.tray.as_mut(){
            tray.update(status);
            for _ in 0..8{
                match tray.next_action(){
                    Some(tray::Action::Open)=>{foreground(window,cx);}
                    Some(tray::Action::Transfers)=>{
                        desktop.update(cx,|view,cx|{view.page=Page::Transfers;view.transfer_filter=TransferFilter::All;cx.notify();});
                        foreground(window,cx);
                    }
                    Some(tray::Action::Review)=>{
                        desktop.update(cx,|view,cx|{view.review.reopen();view.page=Page::Transfers;view.transfer_filter=TransferFilter::Pending;cx.notify();});
                        foreground(window,cx);
                    }
                    Some(tray::Action::Devices)=>{
                        desktop.update(cx,|view,cx|{view.page=Page::Devices;cx.notify();});
                        foreground(window,cx);
                    }
                    Some(tray::Action::ToggleQueue)=>desktop.update(cx,|view,cx|{view.toggle_queue();cx.notify();}),
                    Some(action @ (tray::Action::History|tray::Action::Settings|tray::Action::Diagnostics))=>{
                        desktop.update(cx,|view,cx|{
                            if action==tray::Action::History{view.navigate(Page::History);}
                            else{view.navigate(Page::Settings);view.settings_section=if action==tray::Action::Settings{SettingsSection::System}else{SettingsSection::Diagnostics};}
                            cx.notify();
                        });
                        foreground(window,cx);
                    }
                    Some(tray::Action::PauseReceiver)=>{
                        desktop.update(cx,|view,cx|{
                            view.rt.pause_receiver();view.notice="LAN receiver and discovery paused. Existing transfers and remote signaling are unchanged.".into();cx.notify();
                        });
                    }
                    Some(tray::Action::ResumeReceiver)=>{
                        desktop.update(cx,|view,cx|{
                            let result=view.rt.resume_receiver();view.report(result,"LAN receiver resumed.");cx.notify();
                        });
                    }
                    Some(tray::Action::Quit)=>{
                        foreground(window,cx);
                        desktop.update(cx,|view,cx|view.request_quit(window,cx));
                        break;
                    }
                    None=>break,
                }
            }
        }
    }
    fn busy(&self)->bool{self.starting.is_some()||self.keychain_busy}
    fn choose_backup(&mut self,cx:&mut Context<Self>){
        if self.busy()||self.picking||self.mode!=IdentityMode::Create||self.replacement{return;}
        self.clear_secrets();self.notice.clear();
        if self.restore_source.take().is_some(){cx.notify();return;}
        self.picking=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:true,directories:false,multiple:false,prompt:Some("Choose an encrypted ShareCraft identity (.scid)".into())});
        cx.spawn(async move|view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.picking=false;
                if this.mode!=IdentityMode::Create||this.replacement||this.step!=SetupStep::Identity{return;}
                this.clear_secrets();
                match result{
                    Ok(Ok(Some(paths))) if paths.len()==1=>{this.restore_source=paths.into_iter().next();this.last_step=None;}
                    Ok(Ok(_))=>{}
                    _=>this.notice="Native file picker unavailable.".into(),
                }
                cx.notify();
            });
        }).detach();
    }
    fn choose(&mut self,cx:&mut Context<Self>){
        if self.picking||self.busy(){return;}
        self.picking=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:false,directories:true,multiple:false,prompt:Some("Choose a private receive directory".into())});
        cx.spawn(async move|view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.picking=false;
                match result{
                    Ok(Ok(Some(paths)))=>{
                        if let Some(p)=paths.first(){
                            match std::fs::canonicalize(p){
                                Ok(p) if p.is_dir()=>{if let Some(s)=this.settings.as_mut(){s.download_dir=Some(p);}this.notice="Receive directory selected.".into();}
                                _=>this.notice="Choose an existing directory.".into(),
                            }
                        }
                    }
                    Ok(Ok(None))=>this.notice="Directory selection cancelled.".into(),
                    _=>this.notice="Native directory picker unavailable.".into(),
                }
                cx.notify();
            });
        }).detach();
    }
    fn advance_setup(&mut self){
        if self.ime.active(1)||self.ime.active(2){return;}
        if self.busy()||self.picking{return;}
        let Some(settings)=self.settings.as_ref()else{return;};
        let mut draft=settings.clone();
        if self.step==SetupStep::Profile{
            match self.setup_listen.text().trim().parse::<SocketAddr>(){
                Ok(address)=>draft.listen=address,
                Err(_)=>{self.advanced=true;self.notice="Use a numeric IP:PORT listener address.".into();return;}
            }
        }
        match self.step.next(&draft,self.setup_name.text()){
            Ok(next)=>{self.settings=Some(draft);self.step=next;self.notice.clear();}
            Err(e)=>{if self.step==SetupStep::Profile{self.advanced=true;}self.notice=format!("Cannot continue: {e}");},
        }
    }
    fn select_replacement(&mut self,enabled:bool){
        if self.busy()||self.step!=SetupStep::Identity||self.original_slot.is_none()||std::env::var_os("SHARECRAFT_IDENTITY").is_some(){return;}
        self.clear_secrets();
        self.replacement=enabled;
        self.mode=if enabled{IdentityMode::Create}else{IdentityMode::Existing};
        self.forget_confirm=false;
        self.remember=false;
        self.last_step=None;
        self.notice.clear();
    }
    fn back_setup(&mut self){
        if self.busy()||self.picking{return;}
        if self.replacement{self.select_replacement(false);return;}
        if let Some(previous)=self.step.previous(){
            self.clear_secrets();self.forget_confirm=false;self.step=previous;self.notice.clear();
        }
    }
    fn clear_secrets(&mut self){self.password.zeroize();self.confirmation.zeroize();}
    fn take_password(&mut self)->Zeroizing<Vec<u8>>{
        self.confirmation.zeroize();
        std::mem::replace(&mut self.password,Zeroizing::new(Vec::with_capacity(1024)))
    }
    fn begin(&mut self){
        if self.busy()||self.picking||self.step!=SetupStep::Identity{return;}
        if let Some(settings)=self.settings.as_ref(){
            if let Err(e)=setup_flow::validate_profile(settings,self.setup_name.text()).and_then(|_|setup_flow::receive_path(settings).map(|_|())){
                self.notice=format!("Review setup settings: {e}");return;
            }
        }else{return;}
        if self.mode==IdentityMode::Create&&(self.password.len()<12||*self.password!=*self.confirmation){
            self.notice="Use at least 12 UTF-8 bytes and matching passphrases.".into();return;
        }
        if self.mode==IdentityMode::Existing&&self.password.len()<12{self.notice="Enter the full ShareCraft passphrase (at least 12 UTF-8 bytes).".into();return;}
        let secret=self.take_password();
        let remember=self.remember;self.start_with(secret,remember,None);
    }
    fn start_with(&mut self,secret:Zeroizing<Vec<u8>>,remember:bool,expected_slot:Option<String>){
        if self.busy()||self.picking{return;}
        let (Some(mut settings),Some(path),Some(id_path))=(self.settings.clone(),self.path.clone(),self.identity_path.clone())else{return;};
        if settings.download_dir.is_none(){self.notice="Select a private receive directory first.".into();return;}
        settings.device_name=self.setup_name.text().trim().to_owned();
        if let Err(e)=settings.validate(){self.notice=format!("Invalid setup settings: {e}. Check device name and network.");return;}
        let mode=self.mode;
        if mode==IdentityMode::Unavailable{return;}
        let restore_source=self.restore_source.clone();
        if restore_source.is_some()&&(mode!=IdentityMode::Create||self.replacement||std::env::var_os("SHARECRAFT_IDENTITY").is_some()){return;}
        let backup_slot=if self.replacement {
            if mode!=IdentityMode::Create||std::env::var_os("SHARECRAFT_IDENTITY").is_some(){return;}
            let Some(slot)=self.original_slot.clone() else{return;};
            Some(slot)
        }else{None};
        let(tx,rx)=mpsc::sync_channel(1);
        match thread::Builder::new().name("desktop-startup".into()).spawn(move||{
            let result=(||->std::io::Result<Ready>{
                settings.download_dir=Some(setup_flow::writable_receive_path(&settings)?);
                let (key,slot):(SigningKey,Option<String>)=match mode{
                    IdentityMode::Existing=>{
                        let (key,slot)=identity_store::load_with_slot(&id_path,&secret).map_err(|e|{
                            if !e.get_ref().is_some_and(|cause|cause.is::<identity_store::UnlockFailed>()){return e;}
                            std::io::Error::new(e.kind(),if expected_slot.is_some(){
                                "The saved credential did not unlock this identity. Enter its original ShareCraft passphrase."
                            }else{
                                "Could not unlock this identity. Check the original ShareCraft passphrase and keyboard layout. Removing a keychain entry does not reset it."
                            })
                        })?;
                        (key,Some(slot))
                    },
                    IdentityMode::Create if restore_source.is_some()=>{
                        let (key,slot)=identity_store::restore_new(restore_source.as_deref().unwrap(),&id_path,&secret)?;
                        (key,Some(slot))
                    }
                    IdentityMode::Create=>{
                        let key=identity();
                        let slot=if let Some(old)=backup_slot{
                            identity_store::replace_with_backup(&id_path,&old,&key,&secret)?
                        }else{identity_store::save_new_with_slot(&id_path,&key,&secret)?};
                        (key,Some(slot))
                    }
                    IdentityMode::Temporary=>{
                        // Never bypass or replace an existing identity.
                        match std::fs::symlink_metadata(&id_path){
                            Err(e) if e.kind()==std::io::ErrorKind::NotFound&&std::env::var_os("SHARECRAFT_IDENTITY").is_none()=>(identity(),None),
                            _=>return Err(std::io::Error::other("Existing or explicitly selected identity cannot be bypassed")),
                        }
                    }
                    IdentityMode::Unavailable=>return Err(std::io::Error::other("Identity unavailable")),
                };
                if expected_slot.as_ref().is_some_and(|expected|slot.as_ref()!=Some(expected)){return Err(std::io::Error::other("Encrypted identity changed during keychain unlock"));}
                let persistent=slot.is_some();
                let credential=if persistent&&remember{Some((slot.clone().ok_or_else(||std::io::Error::other("Unlock credential slot unavailable"))?,secret))}else{None};
                #[cfg(windows)]
                let enroll_notifications=settings.native_notifications&&!Settings::load(&path).map(|old|old.native_notifications).unwrap_or(false);
                settings.save(&path)?;
                #[cfg(windows)]
                if enroll_notifications{integration::prepare_notification_launcher();}
                let mut rt=Runtime::start(key,persistent)?;
                rt.unlock_credential_slot=slot;
                Ok(Ready{rt,via_keychain:expected_slot.is_some(),remember:credential})
            })();
            let _=tx.send(result);
        }){
            Ok(_)=>{self.starting=Some(rx);self.notice="Unlocking identity and starting local receiver…".into();}
            Err(e)=>self.notice=format!("Cannot start worker: {}",e.kind()),
        }
    }
    fn unlock_keychain(&mut self,cx:&mut Context<Self>){
        if self.busy()||self.picking||self.step!=SetupStep::Identity||self.mode!=IdentityMode::Existing{return;}
        if self.settings.as_ref().and_then(|s|s.download_dir.as_ref()).is_none(){self.notice="Select a private receive directory first.".into();return;}
        let Some(path)=self.identity_path.clone() else{return;};
        self.checked_keychain=true;
        self.clear_secrets();self.keychain_busy=true;self.notice="Checking the system keychain…".into();
        let lookup=cx.background_executor().spawn(async move{identity_store::credential_slot(&path)});
        cx.spawn(async move|view,cx|{
            let Ok(slot)=lookup.await else{
                let _=view.update(cx,|this,cx|{
                    this.keychain_busy=false;
                    this.notice="Encrypted identity is unavailable or damaged.".into();
                    cx.notify();
                });
                return;
            };
            let Ok(task)=cx.update(|app|{
                #[cfg(all(test,feature="layout-tests"))]
                if let Some(store)=app.try_global::<layout_tests::TestKeychain>(){
                    return store.read(&slot);
                }
                app.read_credentials(&slot)
            }) else{return;};
            let result=task.await.map(|item|item.map(|(name,secret)|(name,Zeroizing::new(secret))));
            let _=view.update(cx,|this,cx|{
                this.keychain_busy=false;
                this.original_slot=Some(slot.clone());
                match result{
                    Ok(Some((account,secret)))=>{
                        if account=="ShareCraft identity"&&(12..=1024).contains(&secret.len()){
                            this.start_with(secret,false,Some(slot));
                        }else{this.notice="Saved credential is invalid. Enter your passphrase manually.".into();}
                    }
                    Ok(None)=>this.notice="No saved keychain credential. Enter your passphrase manually.".into(),
                    Err(_)=>this.notice="OS keychain unavailable or locked. Enter your passphrase manually.".into(),
                }
                cx.notify();
            });
        }).detach();
    }
    fn forget_keychain(&mut self,cx:&mut Context<Self>){
        if self.busy()||self.mode!=IdentityMode::Existing||!self.forget_confirm{return;}
        self.forget_confirm=false;
        let Some(path)=&self.identity_path else{return;};
        let Ok(slot)=identity_store::credential_slot(path)else{self.notice="Encrypted identity unavailable.".into();return;};
        self.keychain_busy=true;
        let task=cx.delete_credentials(&slot);
        cx.spawn(async move|view,cx|{
            let result=task.await;
            let _=view.update(cx,|this,cx|{
                this.keychain_busy=false;this.remember=false;
                this.notice=if result.is_ok(){"Saved unlock credential removed; encrypted identity preserved.".into()}else{"Could not remove saved credential. Check OS keychain.".into()};
                cx.notify();
            });
        }).detach();
    }
    fn show_desktop(&mut self,rt:Runtime,notice:Option<String>,cx:&mut Context<Self>){
        self.clear_secrets();
        let initial_paths=std::mem::take(&mut self.initial_paths);
        let close_policy=self.close_policy.clone();
        self.desktop=Some(cx.new(|cx|{
            let mut desktop=Desktop::new(rt,close_policy,cx);
            if let Some(notice)=notice{desktop.notice=notice;}
            desktop.stage_files(initial_paths);
            desktop
        }));
        cx.notify();
    }
    fn poll(&mut self,cx:&mut Context<Self>){
        let Some(rx)=self.starting.as_ref()else{return;};
        match rx.try_recv(){
            Ok(Ok(Ready{rt,remember,via_keychain}))=>{
                self.starting=None;
                if let Some((slot,secret))=remember{
                    self.keychain_busy=true;
                    self.notice="Saving unlock credential to OS keychain…".into();
                    let task=cx.write_credentials(&slot,"ShareCraft identity",&secret);
                    cx.spawn(async move|view,cx|{
                        let result=task.await;
                        drop(secret);
                        let _=view.update(cx,|this,cx|{
                            this.keychain_busy=false;
                            let notice=if result.is_ok(){"Unlock credential saved in OS keychain."}else{"Keychain save failed. Identity remains encrypted; use your passphrase next time."};
                            this.show_desktop(rt,Some(notice.into()),cx);
                        });
                    }).detach();
                }else{
                    self.show_desktop(rt,via_keychain.then(||"Unlocked with the system keychain.".into()),cx);
                }
                cx.notify();
            }
            Ok(Err(e))=>{
                self.starting=None;self.clear_secrets();
                // Creation can succeed even if a later listener/config step fails.
                if self.mode==IdentityMode::Create&&self.identity_path.as_ref().is_some_and(|p|std::fs::symlink_metadata(p).is_ok()){
                    self.mode=IdentityMode::Existing;self.restore_source=None;self.replacement=false;self.original_slot=None;self.last_step=None;
                }
                self.notice=e.to_string();cx.notify();
            }
            Err(mpsc::TryRecvError::Disconnected)=>{self.starting=None;self.notice="Startup worker stopped.".into();cx.notify();}
            Err(mpsc::TryRecvError::Empty)=>{},
        }
    }
    fn setup_field(&self,listen:bool,c:Colors,window:&Window,cx:&mut Context<Self>)->impl IntoElement{
        let (editor,focus)=if listen{(&self.setup_listen,&self.setup_listen_focus)}else{(&self.setup_name,&self.setup_name_focus)};
        let focus=focus.clone();let focused=focus.is_focused(window);
        let input=Input{colors:c,focused,empty:editor.is_empty(),placeholder:if listen{"0.0.0.0:52638"}else{"Enter device name"},error:widgets::profile_error(listen,editor.text())};
        let which=if listen{2}else{1};
        let field=input.frame(if listen{"setup-listen"}else{"setup-device-name"},&focus);
        let field=self.native_field(field,which,focus.clone(),focused,input,c,cx);
        input.wrap(field.on_key_down(cx.listener(move|this,event:&KeyDownEvent,window,cx|{
                if this.busy(){return;}
                if this.ime.active(which){
                    if event.keystroke.key=="escape"{this.ime.cancel();cx.stop_propagation();cx.notify();}
                    return;
                }
                let k=&event.keystroke;let shift=k.modifiers.shift;
                let shortcut=(k.modifiers.control||k.modifiers.platform)&&!k.modifiers.alt;
                let editor=if listen{&mut this.setup_listen}else{&mut this.setup_name};
                let mut result=Ok(());
                if shortcut{match k.key.as_str(){
                    "a"=>editor.select_all(),
                    "z" if shift=>editor.redo(),
                    "z"=>editor.undo(),
                    "y"=>editor.redo(),
                    "c"|"x"=>{
                        if !editor.selected().is_empty(){
                            cx.write_to_clipboard(ClipboardItem::new_string(editor.selected().to_owned()));
                            if k.key=="x"{editor.delete_selection();}
                        }
                    }
                    "v"=>if let Some(text)=cx.read_from_clipboard().and_then(|item|item.text()){result=editor.insert(&text,256,false);},
                    _=>return,
                }}else{match k.key.as_str(){
                    "left"=>editor.left(shift),"right"=>editor.right(shift),"home"=>editor.home(shift,true),"end"=>editor.end(shift,true),
                    "backspace"=>editor.backspace(),"delete"=>editor.delete(),
                    "enter"=>this.advance_setup(),
                    "tab" if this.advanced=>window.focus(if listen{&this.setup_name_focus}else{&this.setup_listen_focus}),
                    _=>return,
                }}
                if let Err(message)=result{this.notice=message.into();}
                cx.stop_propagation();cx.notify();
            })))
    }
    fn secret_field(&self,confirm:bool,c:Colors,window:&Window,cx:&mut Context<Self>)->gpui::AnyElement{
        let focus=if confirm{self.confirm_focus.clone()}else{self.password_focus.clone()};
        let text=if confirm{masked(&self.confirmation)}else{masked(&self.password)};
        let input_focus=focus.clone();let entity=cx.entity();let focused=focus.is_focused(window);
        let empty=if confirm{self.confirmation.is_empty()}else{self.password.is_empty()};
        let error=if self.mode!=IdentityMode::Create||empty{None}
            else if confirm&&self.password.as_slice()!=self.confirmation.as_slice(){Some("Passphrases do not match.")}
            else if !confirm&&self.password.len()<12{Some("Use at least 12 UTF-8 bytes.")}
            else{None};
        let input=Input{colors:c,focused,empty,placeholder:if confirm{"Repeat passphrase"}else{"Enter passphrase"},error};
        input.wrap(input.frame(if confirm{"confirm-field"}else{"password-field"},&focus)
            .child(input.secret(text))
            .child(gpui::canvas(|_,_,_|(),move|bounds,(),window,cx|{
                if input_focus.is_focused(window){window.handle_input(&input_focus,gpui::ElementInputHandler::new(bounds,entity),cx);}
            }).absolute().size_full().top_0().left_0())
            .on_mouse_down(gpui::MouseButton::Left,cx.listener(move|_,_,window,cx|{window.focus(&focus);cx.notify();}))
            .on_key_down(cx.listener(move|this,event:&KeyDownEvent,window,cx|{
                if this.busy(){return;}
                let k=&event.keystroke;
                let value=if confirm{&mut this.confirmation}else{&mut this.password};
                if k.key=="backspace"{secret_edit(value,event);}
                else if k.key=="v"&&(k.modifiers.control||k.modifiers.platform){
                    if let Some(raw)=cx.read_from_clipboard().and_then(|item|item.text()){
                        let raw=Zeroizing::new(raw);if !unlock::replace(value,None,&raw){this.notice="Paste rejected. Use a single line of at most 1024 bytes.".into();}
                    }
                }else if k.key=="tab"&&this.mode==IdentityMode::Create{
                    window.focus(if confirm{&this.password_focus}else{&this.confirm_focus});
                }else if k.key=="enter"{if !confirm&&this.mode==IdentityMode::Create{window.focus(&this.confirm_focus);}else if !this.replacement{this.begin();}}
                else{return;}
                cx.stop_propagation();cx.notify();
            }))).into_any_element()
    }
}

#[test] fn secret_commits_are_bounded_and_masked(){
    let mut value=Zeroizing::new(Vec::new());unlock::replace(&mut value,None,"päss");assert_eq!(masked(&value),"••••");
    unlock::replace(&mut value,None,"a\nb");unlock::replace(&mut value,None,&"x".repeat(1024));assert_eq!(value.as_slice(),"päss".as_bytes());
}
mod wizard;
#[cfg(all(test,feature="layout-tests"))]
mod layout_tests;
#[cfg(windows)]
fn show_windows_window(window:&Window,command:i32)->bool{
    use raw_window_handle::{HasWindowHandle,RawWindowHandle};
    let Ok(handle)=HasWindowHandle::window_handle(window) else{return false;};
    let RawWindowHandle::Win32(info)=handle.as_raw() else{return false;};
    // GPUI owns the HWND. Post visibility changes outside the close callback.
    unsafe{windows_sys::Win32::UI::WindowsAndMessaging::ShowWindowAsync(info.hwnd.get() as *mut _,command)!=0}
}
fn background_window(window:&mut Window,_cx:&mut App){
    #[cfg(target_os="macos")]
    {let _=window;_cx.hide();}
    #[cfg(windows)]
    if !show_windows_window(window,windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE){window.minimize_window();}
    #[cfg(not(any(windows,target_os="macos")))]
    window.minimize_window();
}
fn foreground(window:&mut Window,cx:&mut App){
    #[cfg(windows)]
    show_windows_window(window,windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW);
    cx.activate(true);window.activate_window();
}
fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    #[cfg(all(unix,not(target_os="macos")))]
    if args.first().is_some_and(|arg|arg=="--result-alert"){
        if args.len()!=1||notifications::unix_result::run().is_err(){std::process::exit(2);}
        return;
    }
    if args.first().is_some_and(|arg|arg=="--integration"){
        if let Err(e)=integration::cli(&args[1..]){eprintln!("ShareCraft integration: {e}");std::process::exit(2);}
        return;
    }
    let paths=if args.first().is_some_and(|arg|arg=="--native-selection"){
        match native_open::service_paths(args[1..].to_vec()){
            Ok(paths)=>paths,
            Err(e)=>{eprintln!("ShareCraft native selection: {e}");std::process::exit(2);}
        }
    }else if args.first().is_some_and(|arg|arg=="--nautilus-selection"){
        match std::env::var("NAUTILUS_SCRIPT_CURRENT_URI").map_err(std::io::Error::other)
            .and_then(|uri|nautilus::resolve(&uri,args[1..].to_vec())){
            Ok(paths)=>paths,
            Err(e)=>{eprintln!("ShareCraft native selection: {e}");std::process::exit(2);}
        }
    }else{
        match launch_args::parse(args,std::env::current_dir()){
            Ok(launch_args::Action::Help)=>{println!("ShareCraft Desktop\nUsage: sharecraft-desktop [--] [PATH ...]\n  --integration status | enable KIND | disable KIND\n  --native-selection ABSOLUTE_PATH ...\nPaths are staged for review; never sent automatically.");return;}
            Ok(launch_args::Action::Version)=>{println!("sharecraft-desktop {} ({})",updates::VERSION,env!("SHARECRAFT_REVISION"));return;}
            Ok(launch_args::Action::Open(paths))=>paths,
            Err(e)=>{eprintln!("ShareCraft Desktop: {e}");std::process::exit(2);}
        }
    };
    let primary=match sharecraft::state::config_root().and_then(|root|instance::start(&root,&paths)){
        Ok(instance::Start::Forwarded)=>{println!("Launch request queued in running ShareCraft instance; review before sending.");return;}
        Ok(instance::Start::Primary(primary))=>primary,
        Err(e)=>{eprintln!("ShareCraft Desktop instance: {e}");std::process::exit(1);}
    };
    #[cfg(all(unix,not(target_os="macos")))]
    notifications::unix_result::invalidate();
    #[cfg(windows)]integration::set_portable_process_id();
    let app=Application::new().with_assets(widgets::Icons);
    let (native_tx,native_rx)=mpsc::sync_channel(8);
    let open_tx=native_tx.clone();
    app.on_open_urls(move|urls|{
        if open_tx.try_send(native_open::file_urls(urls)).is_err(){eprintln!("ShareCraft: native open queue full or closed");}
    });
    app.on_reopen(move|_|{let _=native_tx.try_send(Ok(Vec::new()));});
    app.run(move|cx:&mut App|{

        cx.on_window_closed(|cx|{if cx.windows().is_empty(){cx.quit();}}).detach();
        // Setup and the responsive desktop share one native window. Keep
        // its minimum in logical pixels so DPI changes preserve the layout.
        let minimum=size(px(768.),px(530.));
        let bounds=Bounds::centered(None,minimum,cx);
        let _main_window=cx.open_window(WindowOptions{window_min_size:Some(minimum),window_bounds:Some(WindowBounds::Windowed(bounds)),..Default::default()},move|window,cx|{
            let policy=Rc::new(Cell::new(false));
            let close_policy=policy.clone();
            window.on_window_should_close(cx,move|window,cx|{
                if close_policy.get(){background_window(window,cx);false}else{true}
            });
            let handle=gpui::WindowHandle::<Launch>::new(window.window_handle().window_id());
            window.set_window_title("ShareCraft");
            window.on_next_frame(|_,_|updates::acknowledge_startup());
            cx.new(|cx|Launch::new(paths,primary,native_rx,handle,policy,cx))
        }).expect("open ShareCraft window");
        #[cfg(target_os="macos")]
        mac_menu::install(_main_window,cx);
        cx.activate(true);
    });
    diagnostics::flush();
}

// Keep pointer selection, native caret placement and composition identical in setup and the main window.
macro_rules! native_field_renderer {
    ($view:ty) => {
    impl $view {
        fn native_field(&self,mut field:gpui::Stateful<Div>,which:u8,focus:FocusHandle,focused:bool,input:Input,c:Colors,cx:&mut Context<Self>)->gpui::Stateful<Div>{
        {
            let (text,marked,selected,_)=self.input_snapshot(which);
            let styled=native_input::message_text(&text,marked,selected.clone(),focused,input.placeholder,c);
            let layout=styled.layout().clone();
            let click_layout=layout.clone();let drag_layout=layout.clone();
            let click_text=text.clone();let drag_text=text.clone();
            let input_focus=focus.clone();let click_focus=focus.clone();
            let slot=self.ime.geometry.clone();let entity=cx.entity();
            field=field.child(styled)
                .child(gpui::canvas(|_,_,_|(),move|bounds,(),window,cx|{
                    if input_focus.is_focused(window){
                        if selected.is_empty(){
                            if let Some(origin)=layout.position_for_index(selected.start){
                                window.paint_quad(gpui::fill(Bounds::new(origin,size(px(1.5),layout.line_height())),rgb(c.focus)));
                            }
                        }
                        *slot.borrow_mut()=Some(native_input::Geometry{owner:which,text,layout,field:bounds});
                        window.handle_input(&input_focus,gpui::ElementInputHandler::new(bounds,entity),cx);
                    }
                }).absolute().size_full().top_0().left_0())
                .on_mouse_down(gpui::MouseButton::Left,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                    window.focus(&click_focus);
                    // Do not discard an in-progress native composition with a pointer event.
                    this.ime.drag_owner=None;
                    if !this.ime.active(which)&&this.input_editor(which).text()==click_text{
                        let index=native_input::pointer_index(&click_layout,&click_text,event.position);
                        let editor=this.input_parts(which).1;
                        if !event.modifiers.shift&&event.click_count>=3{editor.select_line_at(index);}
                        else if !event.modifiers.shift&&event.click_count==2{editor.select_word_at(index);}
                        else{
                            editor.pointer_select(index,event.modifiers.shift);
                            this.ime.drag_owner=Some(which);
                        }
                    }
                    cx.notify();
                }))
                .on_mouse_move(cx.listener(move|this,event:&gpui::MouseMoveEvent,window,cx|{
                    if !event.dragging(){if this.ime.drag_owner==Some(which){this.ime.drag_owner=None;}return;}
                    if this.ime.drag_owner==Some(which)&&this.input_owner_for_render(window)==Some(which)
                        &&!this.ime.active(which)&&this.input_editor(which).text()==drag_text{
                        let index=native_input::pointer_index(&drag_layout,&drag_text,event.position);
                        this.input_parts(which).1.pointer_select(index,true);cx.notify();
                    }
                }))
                .on_mouse_up(gpui::MouseButton::Left,cx.listener(move|this,_,_,_|{
                    if this.ime.drag_owner==Some(which){this.ime.drag_owner=None;}
                }))
                .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(move|this,_,_,_|{
                    if this.ime.drag_owner==Some(which){this.ime.drag_owner=None;}
                }));
        }
            field
        }
    }
    };
}
native_field_renderer!(Desktop);
native_field_renderer!(Launch);

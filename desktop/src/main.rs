//! Native GPUI development preview; portable core remains separately buildable.
mod runtime;
use gpui::{App,Application,Bounds,ClickEvent,ClipboardItem,Context,Div,IntoElement,PathPromptOptions,Render,SharedString,Window,WindowBounds,WindowOptions,div,prelude::*,px,rgb,size};
use runtime::Runtime;
use sharecraft::diagnostics::{self,Event};
use std::{collections::HashMap,path::PathBuf,time::Instant};
use sharecraft::{discovery,manager::{Phase,Snapshot},state::Settings};
use std::{net::SocketAddr,sync::mpsc,thread,time::Duration};

#[derive(Clone,Copy,PartialEq,Eq)]
enum Page{Devices,Transfers,History,Settings,Diagnostics}
impl Page{
    fn label(self)->&'static str{match self{Self::Devices=>"Devices",Self::Transfers=>"Transfers",Self::History=>"History",Self::Settings=>"Settings",Self::Diagnostics=>"Diagnostics"}}
}
#[derive(Clone)]
struct Peer{key:String,name:String,address:SocketAddr,kind:String,manual:bool}
#[derive(Clone,Copy)]
struct Colors{bg:u32,panel:u32,raised:u32,border:u32,text:u32,muted:u32,accent:u32}
impl Colors{
    fn new(dark:bool)->Self{
        if dark{Self{bg:0x11151d,panel:0x171d28,raised:0x222b3a,border:0x303a49,text:0xe8edf5,muted:0x9ba9bd,accent:0x3478d8}}
        else{Self{bg:0xf3f5f9,panel:0xffffff,raised:0xe9eef5,border:0xd5dce7,text:0x172437,muted:0x516075,accent:0x2866c1}}
    }
}
fn button(id:impl Into<SharedString>,label:impl Into<SharedString>,c:Colors,primary:bool,click:impl Fn(&ClickEvent,&mut Window,&mut App)+'static)->impl IntoElement{
    div().id(id.into()).px_3().py_2().rounded_md().cursor_pointer()
        .bg(rgb(if primary{c.accent}else{c.raised})).text_color(rgb(if primary{0xffffff}else{c.text}))
        .text_sm().hover(|d|d.opacity(0.85)).child(label.into()).on_click(click)
}
fn panel(c:Colors)->Div{
    div().flex().flex_col().gap_2().p_4().rounded_lg().border_1().border_color(rgb(c.border)).bg(rgb(c.panel))
}
fn title(s:impl Into<SharedString>)->Div{div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD).child(s.into())}
fn subtitle(s:impl Into<SharedString>,c:Colors)->Div{div().text_sm().text_color(rgb(c.muted)).child(s.into())}

struct Desktop{
    rt:Runtime,page:Page,dark:bool,
    peers:Vec<Peer>,selected:Option<String>,
    scan:Option<mpsc::Receiver<std::io::Result<Vec<discovery::Peer>>>>,
    notice:String,opening_picker:bool,
    auto_scan:bool,next_scan:Instant,seen:HashMap<u64,Phase>,
}
impl Desktop{
    fn new(rt:Runtime,cx:&mut Context<Self>)->Self{
        let timer=cx.background_executor().clone();
        cx.spawn(async move |this,cx|{
            loop{
                timer.timer(Duration::from_millis(200)).await;
                if this.update(cx,|view,cx|{view.tick();cx.notify();}).is_err(){break;}
            }
        }).detach();
        Self{rt,page:Page::Devices,dark:true,peers:Vec::new(),selected:None,scan:None,notice:"Refresh to discover devices on your LAN.".into(),opening_picker:false,auto_scan:false,next_scan:Instant::now(),seen:HashMap::new()}
    }
    fn tick(&mut self){
        self.poll_scan();
        if self.auto_scan&&self.page==Page::Devices&&self.scan.is_none()&&Instant::now()>=self.next_scan{self.refresh();}
        let snapshots=self.rt.manager.snapshots();
        self.seen.retain(|id,_|snapshots.iter().any(|s|s.id==*id));
        for s in snapshots{
            if self.seen.insert(s.id,s.phase)!=Some(s.phase){diagnostics::record(Event::JobPhase(s.phase));}
        }
    }
    fn refresh(&mut self){
        if self.scan.is_some(){return;}
        self.next_scan=Instant::now()+Duration::from_secs(20);
        diagnostics::record(Event::DiscoveryStarted);
        let key=self.rt.key.clone();
        let(tx,rx)=mpsc::sync_channel(1);
        match thread::Builder::new().name("desktop-discovery".into()).spawn(move||{let _=tx.send(discovery::scan(&key,Duration::from_secs(5)));}){
            Ok(_)=>{self.scan=Some(rx);self.notice="Searching local IPv4 interfaces…".into();}
            Err(e)=>self.notice=format!("Discovery worker failed: {}",e.kind()),
        }
    }
    fn poll_scan(&mut self){
        let Some(receiver)=self.scan.as_ref()else{return;};
        match receiver.try_recv(){
            Ok(Ok(found))=>{
                self.peers.retain(|p|p.manual);
                for p in found{
                    if !self.peers.iter().any(|old|old.key==p.packet.public_key){
                        self.peers.push(Peer{key:p.packet.public_key,name:p.packet.device_info.name,kind:p.packet.device_info.kind,address:p.address,manual:false});
                    }
                }
                self.notice=format!("{} device(s). Discovery is not identity verification.",self.peers.len());self.scan=None;diagnostics::record(Event::DiscoveryFinished);
            }
            Ok(Err(e))=>{self.peers.retain(|p|p.manual);self.notice=format!("Discovery failed: {e}");self.scan=None;diagnostics::record(Event::DiscoveryFailed);}
            Err(mpsc::TryRecvError::Disconnected)=>{self.notice="Discovery worker exited".into();self.scan=None;}
            Err(mpsc::TryRecvError::Empty)=>{},
        }
    }
    fn selected_peer(&self)->Option<Peer>{self.peers.iter().find(|p|Some(&p.key)==self.selected.as_ref()).cloned()}
    fn report<T>(&mut self,r:std::io::Result<T>,success:&str){self.notice=match r{Ok(_)=>success.into(),Err(e)=>format!("Operation failed: {e}")};}
    fn paste_peer(&mut self,cx:&mut Context<Self>){
        let Some(text)=cx.read_from_clipboard().and_then(|item|item.text())else{self.notice="Clipboard has no text.".into();return;};
        let parts:Vec<_>=text.split_whitespace().collect();
        if parts.len()!=2||parts[1].len()!=44{self.notice="Copy IP:PORT PUBLIC_KEY into the clipboard first.".into();return;}
        let Ok(address)=parts[0].parse::<SocketAddr>()else{self.notice="Invalid numeric peer address.".into();return;};
        if address.port()==0{self.notice="Peer port must be nonzero.".into();return;}
        let key=parts[1].to_owned();
        if key==self.rt.manager.public_id(){self.notice="Cannot add this device as its own peer.".into();return;}
        self.peers.retain(|p|p.key!=key);
        self.peers.push(Peer{key:key.clone(),name:"Manual peer".into(),address,kind:"Direct IP".into(),manual:true});
        self.selected=Some(key);self.notice="Manual peer added; handshake still verifies its key.".into();
    }
    fn send_clipboard(&mut self,cx:&mut Context<Self>){
        let Some(peer)=self.selected_peer()else{self.notice="Select a device first.".into();return;};
        let Some(text)=cx.read_from_clipboard().and_then(|v|v.text())else{self.notice="Clipboard contains no text.".into();return;};
        let r=self.rt.manager.send_text(peer.address,peer.key,text);
        self.report(r,"Text job started. Compare codes before sending.");self.page=Page::Transfers;
    }
    fn choose_files(&mut self,dirs:bool,cx:&mut Context<Self>){
        if self.opening_picker{return;}
        let Some(peer)=self.selected_peer()else{self.notice="Select a device first.".into();return;};
        self.opening_picker=true;
        let picker=cx.prompt_for_paths(PathPromptOptions{files:!dirs,directories:dirs,multiple:true,prompt:Some("Select items to send".into())});
        cx.spawn(async move |view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.opening_picker=false;
                match result{
                    Ok(Ok(Some(paths))) if !paths.is_empty()=>{
                        let r=this.rt.manager.send_files(peer.address,peer.key,paths);
                        this.report(r,"File job started. Compare codes with the recipient.");this.page=Page::Transfers;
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
        cx.spawn(async move |view,cx|{
            let result=picker.await;
            let _=view.update(cx,|this,cx|{
                this.opening_picker=false;
                if let Ok(Ok(Some(paths)))=result{
                    if let Some(path)=paths.first(){
                        match std::fs::canonicalize(path){
                            Ok(path) if path.is_dir()=>{let mut s=this.rt.settings.clone();s.download_dir=Some(path);this.save(s);}
                            _=>this.notice="Choose an existing directory.".into(),
                        }
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn save(&mut self,settings:Settings){
        let r=self.rt.save_settings(settings);self.report(r,"Settings saved. Restart ShareCraft to apply service changes.");
    }
    fn devices(&self,c:Colors,cx:&mut Context<Self>)->Div{
        let mut list=div().flex().flex_col().gap_2()
            .child(title("Nearby devices"))
            .child(subtitle("Select a peer, then choose what to send.",c))
            .child(div().flex().flex_wrap().gap_2()
                .child(button("scan",if self.scan.is_some(){"Scanning…"}else{"Refresh devices"},c,true,cx.listener(|this,_,_,cx|{this.refresh();cx.notify();})))
                .child(button("manual","Paste peer address + key",c,false,cx.listener(|this,_,_,cx|{this.paste_peer(cx);cx.notify();})))
                .child(button("auto-scan",if self.auto_scan{"Stop auto-refresh"}else{"Auto-refresh"},c,false,cx.listener(|this,_,_,cx|{this.auto_scan=!this.auto_scan;if this.auto_scan{this.refresh();}cx.notify();}))));
        if self.peers.is_empty(){list=list.child(panel(c).child("No devices to display").child(subtitle("Check LAN connectivity, or paste a known numeric address and public key.",c)));}
        for p in &self.peers{
            let key=p.key.clone();let selected=self.selected.as_ref()==Some(&p.key);
            let trusted=self.rt.settings.trusted_devices.get(&p.key);
            let label=if let Some(label)=trusted{format!("{label} · remembered key")}else{p.name.chars().filter(|ch|!ch.is_control()).take(80).collect::<String>()};
            list=list.child(panel(c).child(div().flex().items_center().justify_between().gap_2()
                .child(div().flex().flex_col().gap_1().child(label).child(subtitle(format!("{} · {}",p.address,p.kind.chars().filter(|ch|!ch.is_control()).take(30).collect::<String>()),c)))
                .child(button(format!("select-{}",p.key),if selected{"Selected"}else{"Select"},c,selected,cx.listener(move|this,_,_,cx|{this.selected=Some(key.clone());cx.notify();})))));
        }
        if self.selected_peer().is_some(){
            list=list.child(panel(c).child("Send to selected device").child(div().flex().flex_wrap().gap_2()
                .child(button("files","Choose files",c,true,cx.listener(|this,_,_,cx|{this.choose_files(false,cx);cx.notify();})))
                .child(button("folders","Choose folders",c,false,cx.listener(|this,_,_,cx|{this.choose_files(true,cx);cx.notify();})))
                .child(button("clipboard","Send clipboard text",c,false,cx.listener(|this,_,_,cx|{this.send_clipboard(cx);cx.notify();})))));
        }
        list
    }
    fn job_card(&self,s:Snapshot,c:Colors,cx:&mut Context<Self>)->Div{
        let id=s.id;
        let mut card=panel(c).child(div().flex().justify_between().items_center()
            .child(format!("#{} · {}",id,if s.outgoing{"Sending"}else{"Receiving"}))
            .child(subtitle(format!("{:?}",s.phase),c)));
        if !s.description.is_empty(){card=card.child(subtitle(s.description,c));}
        if s.total>0{
            let pct=(s.done as f64/s.total as f64).clamp(0.0,1.0);
            card=card.child(div().h(px(6.)).w_full().rounded_md().bg(rgb(c.raised))
                .child(div().h_full().w(gpui::relative(pct as f32)).rounded_md().bg(rgb(c.accent))))
                .child(subtitle(format!("{} / {} bytes · {:.0}%",s.done,s.total,pct*100.0),c));
        }
        if s.phase==Phase::Verify{
            if let Some(code)=s.verification_code{
                card=card.child(div().text_2xl().child(code.clone()))
                    .child(subtitle("Compare this code over a separate trusted channel. Confirm only if both codes match.",c))
                    .child(div().flex().gap_2()
                        .child(button(format!("verify-{id}"),"Codes match",c,true,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.verify(id,&code);this.report(r,"Verification approved.");cx.notify();})))
                        .child(button(format!("deny-code-{id}"),"Do not match",c,false,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.approve(id,false);this.report(r,"Verification rejected.");cx.notify();}))));
            }
        }else if s.phase==Phase::AwaitingApproval{
            card=card.child(div().flex().gap_2()
                .child(button(format!("accept-{id}"),"Accept",c,true,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.approve(id,true);this.report(r,"Transfer accepted.");cx.notify();})))
                .child(button(format!("reject-{id}"),"Reject",c,false,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.approve(id,false);this.report(r,"Transfer rejected.");cx.notify();}))));
        }
        if !s.phase.terminal(){
            card=card.child(button(format!("cancel-{id}"),"Cancel transfer",c,false,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.cancel(id);this.report(r,"Cancellation requested.");cx.notify();})));
        }
        if let Some(result)=s.result{
            if let Some(text)=result.strip_prefix("Received text: ").and_then(|raw|serde_json::from_str::<String>(raw).ok()){
                let copy=text.clone();
                card=card.child(subtitle(result,c)).child(button(format!("copy-{id}"),"Copy received text",c,false,cx.listener(move|this,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));this.notice="Received text copied.".into();cx.notify();})));
            }else{card=card.child(subtitle(result,c));}
        }
        if s.verified&&s.peer_id.as_ref().is_some_and(|k|!self.rt.settings.trusted_devices.contains_key(k)){
            card=card.child(button(format!("remember-{id}"),"Remember verified device",c,false,cx.listener(move|this,_,_,cx|{
                let mut next=this.rt.settings.clone();
                let r=next.remember_verified(&this.rt.manager,id,format!("Verified device {id}")).and_then(|_|this.rt.save_settings(next));
                this.report(r,"Device remembered; future transfers still require verification.");cx.notify();
            })));
        }
        card
    }
    fn transfers(&self,c:Colors,cx:&mut Context<Self>)->Div{
        let mut body=div().flex().flex_col().gap_3().child(title("Transfers")).child(subtitle("Four concurrent jobs. Verification and consent are per job.",c));
        let jobs=self.rt.manager.snapshots();
        if jobs.is_empty(){body=body.child(panel(c).child("No transfers yet."));}
        for s in jobs.into_iter().rev(){body=body.child(self.job_card(s,c,cx));}
        body
    }
    fn history(&self,c:Colors,cx:&mut Context<Self>)->Div{
        let mut body=div().flex().flex_col().gap_2().child(title("History")).child(subtitle("Redacted local history; no names, text, keys or file paths.",c));
        match &self.rt.history{
            Some(h)=>{
                body=body.child(button("clear-history","Clear retained history",c,false,cx.listener(|this,_,_,cx|{if let Some(history)=this.rt.history.clone(){let r=history.clear();this.report(r,"History cleared.");}cx.notify();})));
                let entries=h.entries();
                if entries.is_empty(){body=body.child(panel(c).child("No retained transfers."));}
                for e in entries.into_iter().rev(){
                    body=body.child(panel(c).child(format!("{} · {}",if e.outgoing{"Sent"}else{"Received"},e.outcome)).child(subtitle(format!("{} / {} bytes · Unix time {}",e.done,e.total,e.timestamp),c)));
                }
            }
            None=>body=body.child(panel(c).child("History is disabled for this session.").child(subtitle("Enable it in Settings and restart.",c))),
        }
        body
    }
    fn settings(&self,c:Colors,cx:&mut Context<Self>)->Div{
        let s=&self.rt.settings;
        let mut body=div().flex().flex_col().gap_3().child(title("Settings"))
            .child(panel(c).child("Device and network")
                .child(subtitle(format!("Name: {} · Listen: {}",s.device_name,s.listen),c))
                .child(button("visible",if s.discoverable{"Disable visibility on next launch"}else{"Enable visibility on next launch"},c,false,cx.listener(|this,_,_,cx|{let mut s=this.rt.settings.clone();s.discoverable=!s.discoverable;this.save(s);cx.notify();})))
                .child(button("theme",if self.dark{"Switch to light theme"}else{"Switch to dark theme"},c,false,cx.listener(|this,_,_,cx|{this.dark=!this.dark;cx.notify();}))))
            .child(panel(c).child("Receive directory")
                .child(subtitle(s.download_dir.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"Not configured".into()),c))
                .child(button("root","Choose receive directory",c,false,cx.listener(|this,_,_,cx|{this.choose_root(cx);cx.notify();}))))
            .child(panel(c).child("Privacy")
                .child(button("history-setting",if s.retain_history{"Disable history on next launch"}else{"Enable history on next launch"},c,false,cx.listener(|this,_,_,cx|{let mut s=this.rt.settings.clone();s.retain_history=!s.retain_history;this.save(s);cx.notify();}))))
            .child(subtitle("Restart to apply saved service changes. Name and port can be edited through the CLI.",c))
            .child(title("Remembered devices"));
        if s.trusted_devices.is_empty(){body=body.child(panel(c).child("No remembered devices."));}
        for (k,label) in &s.trusted_devices{
            let key=k.clone();
            body=body.child(panel(c).child(label.clone()).child(subtitle(k.clone(),c))
                .child(button(format!("forget-{k}"),"Forget device",c,false,cx.listener(move|this,_,_,cx|{let mut s=this.rt.settings.clone();s.forget(&key);this.save(s);cx.notify();}))));
        }
        body
    }
    fn diagnostics(&self,c:Colors,cx:&mut Context<Self>)->Div{
        div().flex().flex_col().gap_3().child(title("Diagnostics"))
            .child(panel(c).child(format!("ShareCraft Desktop {} · {} {}",env!("CARGO_PKG_VERSION"),std::env::consts::OS,std::env::consts::ARCH))
                .child(subtitle(format!("TCP listener: {} · {}",self.rt.listen,if self.rt.receiver_running(){"Running"}else{"Stopped"}),c))
                .child(subtitle(self.rt.discovery_status.clone(),c))
                .child(subtitle(if self.rt.persistent_identity{"Password-encrypted persistent identity"}else{"Ephemeral identity; use CLI identity-init to retain it"},c))
                .child(button("copy-id","Copy own public key",c,false,cx.listener(|this,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(this.rt.manager.public_id()));this.notice="Public key copied.".into();cx.notify();}))))
            .child(panel(c).child("Local data")
                .child(subtitle(format!("Current receive root: {}",self.rt.root.display()),c))
                .child(subtitle(format!("Settings: {}",self.rt.settings_path.display()),c))
                .child(button("recovery","Inspect incomplete batches",c,false,cx.listener(|this,_,_,cx|{
                    this.notice=match sharecraft::transfer::incomplete_batches(&this.rt.root){Ok(p)=>format!("{} incomplete or active batch(es). No files deleted.",p.len()),Err(e)=>format!("Recovery inventory failed: {e}")};cx.notify();
                }))))
            .child(panel(c).child("Redacted diagnostic log")
                .child(subtitle("Last 100 recognized event records; excludes file names, text, keys and verification codes.",c))
                .child(button("copy-log","Copy diagnostic log",c,false,cx.listener(|this,_,_,cx|{match diagnostics::tail(){Ok(log)=>{cx.write_to_clipboard(ClipboardItem::new_string(log));this.notice="Redacted diagnostic log copied.".into();}Err(e)=>this.notice=format!("Could not read diagnostic log: {}",e.kind())}cx.notify();}))))
            .child(subtitle("For detailed network checks run the CLI doctor. No actual LANDrop interoperability or graphical runtime certification yet.",c))
    }
}
impl Render for Desktop{
    fn render(&mut self,_:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let c=Colors::new(self.dark);
        let jobs=self.rt.manager.snapshots();
        let pending=jobs.iter().filter(|s|matches!(s.phase,Phase::Verify|Phase::AwaitingApproval)).count();
        let active=jobs.iter().filter(|s|!s.phase.terminal()).count();
        let mut nav=div().w(px(190.)).flex_none().flex().flex_col().gap_2().p_4().bg(rgb(c.panel)).border_r_1().border_color(rgb(c.border))
            .child(title("ShareCraft")).child(subtitle("LAN sharing",c));
        for page in [Page::Devices,Page::Transfers,Page::History,Page::Settings,Page::Diagnostics]{
            let label=if page==Page::Transfers&&pending>0{format!("Transfers ({pending})")}else{page.label().into()};
            nav=nav.child(button(format!("page-{}",page.label()),label,c,self.page==page,cx.listener(move|this,_,_,cx|{this.page=page;cx.notify();})));
        }
        nav=nav.child(div().flex_1()).child(subtitle(self.rt.settings.device_name.clone(),c)).child(subtitle(self.rt.discovery_status.clone(),c));
        let content=match self.page{
            Page::Devices=>self.devices(c,cx),Page::Transfers=>self.transfers(c,cx),Page::History=>self.history(c,cx),
            Page::Settings=>self.settings(c,cx),Page::Diagnostics=>self.diagnostics(c,cx),
        };
        div().size_full().flex().bg(rgb(c.bg)).text_color(rgb(c.text)).child(nav)
            .child(div().flex_1().min_w_0().min_h_0().flex().flex_col()
                .child(div().flex_none().p_4().border_b_1().border_color(rgb(c.border))
                    .child(format!("{active} active · {pending} awaiting your decision")).child(subtitle(self.notice.clone(),c)))
                .child(div().id("content-scroll").flex_1().min_h_0().overflow_y_scroll().p_5().child(content)))
    }
}
/// Startup is a separate view so missing configuration is not a fatal GUI exit.
struct Launch{
    settings:Option<Settings>,path:Option<PathBuf>,
    starting:Option<mpsc::Receiver<std::io::Result<Runtime>>>,
    desktop:Option<gpui::Entity<Desktop>>,
    notice:String,picking:bool,
}
impl Launch{
    fn new(cx:&mut Context<Self>)->Self{
        let loaded=sharecraft::state::config_root().and_then(|p|{
            let path=p.join("settings.json");
            Settings::load(&path).map(|settings|(path,settings))
        });
        let (path,settings,notice)=match loaded{
            Ok((p,s))=>(Some(p),Some(s),"Choose your receive directory and privacy preferences.".into()),
            Err(e)=>(None,None,format!("Cannot load configuration: {e}. Existing settings were not modified.")),
        };
        let timer=cx.background_executor().clone();
        cx.spawn(async move|this,cx|{
            loop{
                timer.timer(Duration::from_millis(100)).await;
                match this.update(cx,|view,cx|{view.poll(cx);view.desktop.is_some()}){
                    Ok(true)|Err(_)=>break,
                    Ok(false)=>{},
                }
            }
        }).detach();
        Self{settings,path,starting:None,desktop:None,notice,picking:false}
    }
    fn choose(&mut self,cx:&mut Context<Self>){
        if self.picking||self.starting.is_some(){return;}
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
    fn begin(&mut self){
        if self.starting.is_some()||self.picking{return;}
        let (Some(settings),Some(path))=(self.settings.clone(),self.path.clone())else{return;};
        if settings.download_dir.is_none(){self.notice="Select a private receive directory first.".into();return;}
        let(tx,rx)=mpsc::sync_channel(1);
        match thread::Builder::new().name("desktop-startup".into()).spawn(move||{
            let result=settings.save(&path).and_then(|_|Runtime::start());
            let _=tx.send(result);
        }){
            Ok(_)=>{self.starting=Some(rx);self.notice="Starting… If an encrypted identity exists, unlock it in the launching terminal.".into();}
            Err(e)=>self.notice=format!("Cannot start worker: {}",e.kind()),
        }
    }
    fn poll(&mut self,cx:&mut Context<Self>){
        let Some(rx)=self.starting.as_ref()else{return;};
        match rx.try_recv(){
            Ok(Ok(rt))=>{self.starting=None;self.desktop=Some(cx.new(|cx|Desktop::new(rt,cx)));cx.notify();}
            Ok(Err(e))=>{self.starting=None;self.notice=format!("Startup failed: {e}. Correct the configuration or check the terminal, then retry.");cx.notify();}
            Err(mpsc::TryRecvError::Disconnected)=>{self.starting=None;self.notice="Startup worker stopped.".into();cx.notify();}
            Err(mpsc::TryRecvError::Empty)=>{},
        }
    }
}
impl Render for Launch{
    fn render(&mut self,_:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if let Some(view)=&self.desktop{return div().size_full().child(view.clone());}
        let c=Colors::new(true);
        let mut body=div().w_full().max_w(px(650.)).flex().flex_col().gap_3()
            .child(title("Welcome to ShareCraft"))
            .child(subtitle("Private, local file and text sharing. Your device remains hidden unless you enable visibility.",c));
        if let Some(s)=&self.settings{
            body=body.child(panel(c).child("1. Receive directory")
                .child(subtitle(s.download_dir.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"Not selected".into()),c))
                .child(button("setup-dir","Choose folder",c,false,cx.listener(|this,_,_,cx|{this.choose(cx);cx.notify();}))))
                .child(panel(c).child("2. Privacy")
                .child(button("setup-visible",if s.discoverable{"LAN visibility: On"}else{"LAN visibility: Off"},c,false,cx.listener(|this,_,_,cx|{if this.starting.is_none(){if let Some(s)=this.settings.as_mut(){s.discoverable=!s.discoverable;}}cx.notify();})))
                .child(button("setup-history",if s.retain_history{"Retain redacted history: On"}else{"Retain redacted history: Off"},c,false,cx.listener(|this,_,_,cx|{if this.starting.is_none(){if let Some(s)=this.settings.as_mut(){s.retain_history=!s.retain_history;}}cx.notify();}))))
                .child(panel(c).child("3. Device identity")
                .child(subtitle("An existing encrypted identity requires its passphrase in the launching terminal. Otherwise this preview uses a temporary identity. Use CLI identity-init for a reusable key.",c)))
                .child(button("setup-start",if self.starting.is_some(){"Starting…"}else{"Start ShareCraft"},c,true,cx.listener(|this,_,_,cx|{this.begin();cx.notify();})));
        }
        body=body.child(subtitle(self.notice.clone(),c));
        div().id("setup-scroll").size_full().overflow_y_scroll().bg(rgb(c.bg)).text_color(rgb(c.text)).p_6().flex().justify_center().child(body)
    }
}
fn main(){
    Application::new().run(move|cx:&mut App|{
        cx.on_window_closed(|cx|{if cx.windows().is_empty(){cx.quit();}}).detach();
        let bounds=Bounds::centered(None,size(px(1060.),px(720.)),cx);
        cx.open_window(WindowOptions{window_bounds:Some(WindowBounds::Windowed(bounds)),..Default::default()},move|_,cx|cx.new(Launch::new)).expect("open ShareCraft window");
        cx.activate(true);
    });
}

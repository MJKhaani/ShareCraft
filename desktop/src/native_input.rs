//! Native text input for nonsecret desktop fields.
use super::{Desktop,Page};
use crate::text_edit::{Editor,closest_on_row,ime_bridge::{Composition,adjusted_read_range,byte_range,utf16_range}};
use gpui::{Bounds,Context,EntityInputHandler,HighlightStyle,Pixels,Point,StyledText,TextLayout,UTF16Selection,UnderlineStyle,Window,px,rgb,size};
use std::{cell::RefCell,ops::Range,rc::Rc};
// Layout is captured during paint, after GPUI has shaped and wrapped the text.
#[derive(Clone)]
pub(super) struct Geometry{
    pub owner:u8,
    pub text:String,
    pub layout:TextLayout,
    pub field:Bounds<Pixels>,
}
impl Geometry{
    fn vertical_target(&self,cursor:usize,preferred:Option<f32>,down:bool)->Option<(usize,f32)>{
        let start=self.layout.position_for_index(cursor)?;
        let height=self.layout.line_height().to_f64() as f32;
        if height<=0.||!height.is_finite(){return None;}
        let origin_x=self.layout.bounds().origin.x.to_f64() as f32;
        let column=preferred.unwrap_or(start.x.to_f64() as f32-origin_x);
        let x=origin_x+column;
        let y=start.y.to_f64() as f32+if down{height}else{-height};
        // Query the middle of the adjacent visual row, not its boundary.
        let hit=pointer_index(&self.layout,&self.text,Point{x:px(x),y:px(y+height/2.)});
        let next=closest_on_row(&self.text,hit,x,y,height/2.,|i|{
            let p=self.layout.position_for_index(i)?;
            Some((p.x.to_f64() as f32,p.y.to_f64() as f32))
        }).unwrap_or(cursor);
        Some((next,column))
    }
    fn range_bounds(&self,range:Range<usize>)->Option<Bounds<Pixels>>{
        let start=self.layout.position_for_index(range.start)?;
        let end=self.layout.position_for_index(range.end)?;
        // Multi-line ranges cannot be represented by one tight rectangle.
        // Supply the first caret rectangle rather than spanning unrelated lines.
        let (origin,width)=if start.y!=end.y{(start,px(1.))}
            else if end.x<start.x{(end,(start.x-end.x).max(px(1.)))}
            else{(start,(end.x-start.x).max(px(1.)))};
        Some(Bounds::new(origin,size(width,self.layout.line_height())))
    }
}
pub(super) fn pointer_index(layout:&TextLayout,text:&str,point:Point<Pixels>)->usize{
    let index=match layout.index_for_position(point){Ok(i)|Err(i)=>i};
    index.min(text.len())
}
pub(super) fn message_text(text:&str,marked:Option<Range<usize>>,selected:Range<usize>,focused:bool,hint:&str,c:super::Colors)->StyledText{
    let mut highlights=Vec::new();
    if focused{
        let selection=HighlightStyle{background_color:Some(rgb(c.accent).into()),color:Some(rgb(c.on_accent).into()),..Default::default()};
        if let Some(marked)=marked{
            let underline=UnderlineStyle{thickness:px(1.),color:Some(rgb(c.focus).into()),wavy:false};
            let preedit=HighlightStyle{underline:Some(underline),..Default::default()};
            if marked.start<selected.start{highlights.push((marked.start..selected.start,preedit));}
            if !selected.is_empty(){highlights.push((selected.clone(),HighlightStyle{underline:Some(underline),..selection}));}
            if selected.end<marked.end{highlights.push((selected.end..marked.end,preedit));}
        }else if !selected.is_empty(){highlights.push((selected,selection));}
    }
    // A trailing display-only space ensures an empty final line has geometry.
    let visible=if text.is_empty()&&!focused{hint.to_owned()}else if text.is_empty()||text.ends_with('\n'){format!("{text} ")}else{text.to_owned()};
    StyledText::new(visible).with_highlights(highlights)
}
#[derive(Default)]
pub struct State{
    owner:Option<u8>,composition:Composition,
    pub(super) geometry:Rc<RefCell<Option<Geometry>>>,
    pub(super) drag_owner:Option<u8>,
}
impl State{
    pub fn has_stale_owner(&self,current:Option<u8>)->bool{self.owner.is_some()&&self.owner!=current}
    pub fn active(&self,which:u8)->bool{self.owner==Some(which)}
    pub fn cancel(&mut self){self.owner=None;self.composition.cancel();self.drag_owner=None;*self.geometry.borrow_mut()=None;}
}
impl Desktop{
    pub(super) fn input_owner_for_render(&self,window:&Window)->Option<u8>{
        // Only a painted field on the current page can own native input.
        let which=self.ime.geometry.borrow().as_ref()?.owner;
        if !self.field_meta(which).0.is_focused(window){return None;}
        let visible=match which{
            0=>self.page==Page::Devices&&self.text_mode&&self.selected_peer().is_some(),
            1=>self.page==Page::Settings&&self.settings_section==super::SettingsSection::Profile,
            2|5..=9=>self.page==Page::Settings&&self.settings_section==super::SettingsSection::Network,
            3=>self.page==Page::Devices&&self.show_direct,
            4=>self.page==Page::Devices&&self.selected_peer().is_some_and(|p|(self.peer_details||p.manual)&&self.rt.settings.trusted_devices.contains_key(&p.key)),
            14=>self.page==Page::Devices,
            #[cfg(feature="remote-connectivity")]
            10|11=>self.page==Page::Devices,
            #[cfg(feature="remote-connectivity")]
            12|13=>self.page==Page::Settings&&self.settings_section==super::SettingsSection::Network&&self.turn_idle(),
            _=>false
        };
        visible.then_some(which)
    }
    fn native_commit(&mut self,which:u8){
        match which{1=>self.apply_device_name(),2|5..=9=>self.network_edit=Some(which),_=>{}}
    }
    pub(super) fn input_editor(&self,which:u8)->&Editor{self.field_meta(which).1}
    pub(super) fn input_parts(&mut self,which:u8)->(&mut State,&mut Editor){
        let editor=match which{0=>&mut self.draft,1=>&mut self.name_draft,2=>&mut self.listen_draft,3=>&mut self.direct_draft,14=>&mut self.search,5..=9=>&mut self.remote_fields[usize::from(which-5)],#[cfg(feature="remote-connectivity")]10=>&mut self.remote_peer,#[cfg(feature="remote-connectivity")]11=>&mut self.remote_text,#[cfg(feature="remote-connectivity")]12=>&mut self.turn_url,#[cfg(feature="remote-connectivity")]13=>&mut self.turn_user,_=>&mut self.label_draft};
        (&mut self.ime,editor)
    }
    pub(super) fn message_vertical(&mut self,which:u8,down:bool,extend:bool){
        // The layout may be from an earlier frame after a native text edit.
        // Never apply stale hit-test indices to the current document.
        let geometry=self.ime.geometry.borrow().as_ref()
            .filter(|g|g.owner==which&&g.text==self.input_editor(which).text()).cloned();
        let editor=self.input_parts(which).1;
        if !editor.visual_vertical(extend,|cursor,preferred|{
            geometry.as_ref()?.vertical_target(cursor,preferred,down)
        }){editor.vertical(down,extend);}
    }
    fn native_limit(&self,which:u8)->usize{self.field_meta(which).3}
    fn secret_selection(&self,_:&Window)->Option<UTF16Selection>{None}
    fn insert_secret(&mut self,_:Option<Range<usize>>,_:&str,_:&mut Window,_:&mut Context<Self>){}
}
use super::{Launch,SetupStep,IdentityMode,unlock};
impl Launch{
    pub(super) fn input_owner_for_render(&self,window:&Window)->Option<u8>{
        if self.busy()||self.desktop.is_some()||self.step!=SetupStep::Profile{return None;}
        if self.setup_name_focus.is_focused(window){Some(1)}
        else if self.advanced&&self.setup_listen_focus.is_focused(window){Some(2)}else{None}
    }
    pub(super) fn input_editor(&self,which:u8)->&Editor{if which==1{&self.setup_name}else{&self.setup_listen}}
    pub(super) fn input_parts(&mut self,which:u8)->(&mut State,&mut Editor){
        (&mut self.ime,if which==1{&mut self.setup_name}else{&mut self.setup_listen})
    }
    fn native_limit(&self,_:u8)->usize{256}
    fn native_commit(&mut self,_:u8){}
    fn secret_selection(&self,window:&Window)->Option<UTF16Selection>{
        if self.step!=SetupStep::Identity||self.desktop.is_some(){return None;}
        let value=if self.password_focus.is_focused(window){&self.password}else if self.confirm_focus.is_focused(window){&self.confirmation}else{return None};
        let end=unlock::end(value);
        Some(gpui::UTF16Selection{range:end..end,reversed:false})
    }
    fn insert_secret(&mut self,range:Option<std::ops::Range<usize>>,text:&str,window:&mut Window,cx:&mut Context<Self>){
        if self.busy()||self.step!=SetupStep::Identity||self.desktop.is_some(){return;}
        let value=if self.password_focus.is_focused(window){&mut self.password}
            else if self.confirm_focus.is_focused(window)&&self.mode==IdentityMode::Create{&mut self.confirmation}
            else{return;};
        if !unlock::replace(value,range,text){self.notice="Input rejected. Check the passphrase or paste it as one line.".into();}
        cx.notify();
    }
}
// Only ordinary fields expose text to the OS. Secret fields accept committed input only.
macro_rules! native_handler {
    ($view:ty) => {
    impl $view {
    pub(super) fn input_snapshot(&self,which:u8)->(String,Option<Range<usize>>,Range<usize>,bool){
        let e=self.input_editor(which);
        if self.ime.active(which){
            if let Some((text,marked,selected))=self.ime.composition.preview(e){return (text,Some(marked),selected,false);}
        }
        (e.text().into(),None,e.selection(),e.reversed())
    }
}
impl EntityInputHandler for $view{
    fn text_for_range(&mut self,range:Range<usize>,adjusted:&mut Option<Range<usize>>,window:&mut Window,_:&mut Context<Self>)->Option<String>{
        let (text,_,_,_)=self.input_snapshot(self.input_owner_for_render(window)?);
        let (bytes,actual)=adjusted_read_range(&text,range)?;*adjusted=Some(actual);Some(text[bytes].to_owned())
    }
    fn selected_text_range(&mut self,_:bool,window:&mut Window,_:&mut Context<Self>)->Option<UTF16Selection>{
        if let Some(selection)=self.secret_selection(window){return Some(selection);}
        let (text,_,selection,reversed)=self.input_snapshot(self.input_owner_for_render(window)?);
        Some(UTF16Selection{range:utf16_range(&text,selection)?,reversed})
    }
    fn marked_text_range(&self,window:&mut Window,_:&mut Context<Self>)->Option<Range<usize>>{
        let (text,marked,_,_)=self.input_snapshot(self.input_owner_for_render(window)?);
        utf16_range(&text,marked?)
    }
    fn unmark_text(&mut self,window:&mut Window,cx:&mut Context<Self>){
        // Preserve the last preedit when the platform explicitly unmarks it.
        if let Some(which)=self.input_owner_for_render(window){
            let limit=self.native_limit(which);let multiline=matches!(which,0|11);
        let (state,e)=self.input_parts(which);
            if state.active(which){
                if let Some((text,marked,_))=state.composition.preview(e){
                    if let Err(message)=state.composition.commit(e,&text[marked],limit,multiline){self.notice=message.into();}else{self.native_commit(which);}
                }
            }
        }
        self.ime.cancel();cx.notify();
    }
    fn replace_text_in_range(&mut self,range:Option<Range<usize>>,text:&str,window:&mut Window,cx:&mut Context<Self>){
        let Some(which)=self.input_owner_for_render(window)else{self.ime.cancel();self.insert_secret(range,text,window,cx);return;};
        let limit=self.native_limit(which);let multiline=matches!(which,0|11);
        let (state,e)=self.input_parts(which);
        let result=if state.active(which){
            state.composition.commit_native(e,range,text,limit,multiline)
        }else if let Some(range)=range{
            byte_range(e.text(),range).ok_or("Invalid native input range.").and_then(|r|e.replace_bytes(r,text,limit,multiline))
        }else{e.insert(text,limit,multiline)};
        if let Err(message)=result{self.notice=message.into();}else{self.ime.cancel();self.native_commit(which);}
        cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self,range:Option<Range<usize>>,text:&str,selected:Option<Range<usize>>,window:&mut Window,cx:&mut Context<Self>){
        let Some(which)=self.input_owner_for_render(window)else{self.ime.cancel();return;};
        let limit=self.native_limit(which);let multiline=matches!(which,0|11);
        let (state,e)=self.input_parts(which);
        let result=if state.active(which){
            state.composition.update_native(e,range,text,selected,limit,multiline)
        }else{
            state.cancel();
            range.or_else(||utf16_range(e.text(),e.selection())).ok_or("Invalid composition replacement range.").and_then(|r|{
                let end=text.encode_utf16().count();
                state.composition.update(e,r,text,selected.unwrap_or(end..end),limit,multiline)
            })
        };
        match result{Ok(())=>state.owner=Some(which),Err(message)=>self.notice=message.into()}
        cx.notify();
    }
    fn bounds_for_range(&mut self,range:Range<usize>,bounds:Bounds<Pixels>,window:&mut Window,_:&mut Context<Self>)->Option<Bounds<Pixels>>{
        let which=self.input_owner_for_render(window)?;
        let (text,_,_,_)=self.input_snapshot(which);
        let bytes=byte_range(&text,range)?;
        let slot=self.ime.geometry.borrow();
        Some(slot.as_ref().filter(|g|g.owner==which&&g.text==text&&g.field==bounds)
            .and_then(|g|g.range_bounds(bytes)).unwrap_or(bounds))
    }
    fn character_index_for_point(&mut self,point:Point<Pixels>,window:&mut Window,_:&mut Context<Self>)->Option<usize>{
        let which=self.input_owner_for_render(window)?;
        let (text,_,_,_)=self.input_snapshot(which);
        let slot=self.ime.geometry.borrow();
        let g=slot.as_ref().filter(|g|g.owner==which&&g.text==text&&g.field.contains(&point))?;
        let mut index=pointer_index(&g.layout,&text,point);
        while !text.is_char_boundary(index){index-=1;}
        Some(utf16_range(&text,index..index)?.start)
    }
}

    };
}
native_handler!(Launch);
native_handler!(Desktop);

//! Native GPUI 0.2.2 text input for nonsecret message fields.
use super::{Desktop,Page};
use crate::text_edit::{Editor,ime_bridge::{Composition,byte_range,utf16_range}};
use gpui::{Bounds,Context,EntityInputHandler,Pixels,Point,UTF16Selection,Window};
use std::ops::Range;
#[derive(Default)]
pub struct State{owner:Option<u8>,composition:Composition}
impl State{
    pub fn active(&self,which:u8)->bool{self.owner==Some(which)}
    pub fn cancel(&mut self){self.owner=None;self.composition.cancel();}
    pub fn display(&self,which:u8,editor:&Editor)->Option<String>{
        if !self.active(which){return None;}
        let (text,marked,_)=self.composition.preview(editor)?;
        Some(format!("{}⟦{}⟧{}",&text[..marked.start],&text[marked.clone()],&text[marked.end..]))
    }
}
impl Desktop{
    pub(super) fn input_owner_for_render(&self,window:&Window)->Option<u8>{
        if !matches!(self.page,Page::Devices){return None;}
        if self.draft_focus.is_focused(window){return Some(0);}
        #[cfg(feature="remote-connectivity")]
        if self.remote_text_focus.is_focused(window){return Some(11);}
        None
    }
    fn input_editor(&self,which:u8)->&Editor{
        #[cfg(feature="remote-connectivity")]
        if which==11{return &self.remote_text;}
        &self.draft
    }
    fn input_parts(&mut self,which:u8)->(&mut State,&mut Editor){
        #[cfg(feature="remote-connectivity")]
        if which==11{return (&mut self.ime,&mut self.remote_text);}
        (&mut self.ime,&mut self.draft)
    }
    fn input_snapshot(&self,which:u8)->(String,Option<Range<usize>>,Range<usize>,bool){
        let e=self.input_editor(which);
        if self.ime.active(which){
            if let Some((text,marked,selected))=self.ime.composition.preview(e){return (text,Some(marked),selected,false);}
        }
        (e.text().into(),None,e.selection(),e.reversed())
    }
}
impl EntityInputHandler for Desktop{
    fn text_for_range(&mut self,range:Range<usize>,adjusted:&mut Option<Range<usize>>,window:&mut Window,_:&mut Context<Self>)->Option<String>{
        let (text,_,_,_)=self.input_snapshot(self.input_owner_for_render(window)?);
        let bytes=byte_range(&text,range.clone())?;*adjusted=Some(range);Some(text[bytes].to_owned())
    }
    fn selected_text_range(&mut self,_:bool,window:&mut Window,_:&mut Context<Self>)->Option<UTF16Selection>{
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
            let (state,e)=self.input_parts(which);
            if state.active(which){
                if let Some((text,marked,_))=state.composition.preview(e){
                    let _=state.composition.commit(e,&text[marked],65536,true);
                }
            }
        }
        self.ime.cancel();cx.notify();
    }
    fn replace_text_in_range(&mut self,range:Option<Range<usize>>,text:&str,window:&mut Window,cx:&mut Context<Self>){
        let Some(which)=self.input_owner_for_render(window)else{self.ime.cancel();return;};
        let (state,e)=self.input_parts(which);
        let result=if state.active(which){
            // Native callbacks may refer to the virtual marked range.
            let valid=range.is_none()||state.composition.preview(e).is_some_and(|(preview,marked,_)|utf16_range(&preview,marked)==range);
            if valid{state.composition.commit(e,text,65536,true)}else{Err("Unsupported composition replacement range.")}
        }else if let Some(range)=range{
            byte_range(e.text(),range).ok_or("Invalid native input range.").and_then(|r|e.replace_bytes(r,text,65536,true))
        }else{e.insert(text,65536,true)};
        if let Err(message)=result{self.notice=message.into();}else{self.ime.cancel();}
        cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self,range:Option<Range<usize>>,text:&str,selected:Option<Range<usize>>,window:&mut Window,cx:&mut Context<Self>){
        let Some(which)=self.input_owner_for_render(window)else{self.ime.cancel();return;};
        let (state,e)=self.input_parts(which);
        let replacement=if state.active(which){
            let valid=range.is_none()||state.composition.preview(e).is_some_and(|(preview,marked,_)|utf16_range(&preview,marked)==range);
            if valid{state.composition.replacement(e)}else{None}
        }else{state.cancel();range.or_else(||utf16_range(e.text(),e.selection()))};
        let result=replacement.ok_or("Invalid composition replacement range.").and_then(|r|{
            let end=text.encode_utf16().count();
            state.composition.update(e,r,text,selected.unwrap_or(end..end),65536,true)
        });
        match result{Ok(())=>state.owner=Some(which),Err(message)=>self.notice=message.into()}
        cx.notify();
    }
    fn bounds_for_range(&mut self,_:Range<usize>,bounds:Bounds<Pixels>,window:&mut Window,_:&mut Context<Self>)->Option<Bounds<Pixels>>{
        self.input_owner_for_render(window).map(|_|bounds)
    }
    fn character_index_for_point(&mut self,_:Point<Pixels>,_:&mut Window,_:&mut Context<Self>)->Option<usize>{None}
}

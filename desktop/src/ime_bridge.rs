//! Bounded UTF-16 bridge for future native input-method callbacks.
//! Preedit is separate from committed text; cancelling never mutates the editor.
use std::ops::Range;
use super::Editor;

fn byte_offset(text:&str,offset:usize)->Option<usize>{
    let mut units=0;
    for (byte,ch) in text.char_indices(){
        if units==offset{return Some(byte);}
        units+=ch.len_utf16();
        if units>offset{return None;}
    }
    (units==offset).then_some(text.len())
}
pub fn byte_range(text:&str,range:Range<usize>)->Option<Range<usize>>{
    if range.start>range.end{return None;}
    Some(byte_offset(text,range.start)?..byte_offset(text,range.end)?)
}
/// Read-only native queries may split UTF-16 surrogate pairs. Expand to
/// scalar boundaries and return the actual range; editing remains strict.
pub fn adjusted_read_range(text:&str,requested:Range<usize>)->Option<(Range<usize>,Range<usize>)>{
    if requested.start>requested.end{return None;}
    let mut units=0;let mut start=None;let mut end=None;
    for (byte,ch) in text.char_indices(){
        let next=units+ch.len_utf16();
        if start.is_none()&&requested.start>=units&&requested.start<next{start=Some((byte,units));}
        if end.is_none()&&requested.end>=units&&requested.end<next{
            end=Some(if requested.end==units{(byte,units)}else{(byte+ch.len_utf8(),next)});
        }
        units=next;
    }
    if requested.start==units{start=Some((text.len(),units));}
    if requested.end==units{end=Some((text.len(),units));}
    let (a,u)=start?;let (b,w)=end?;
    Some((a..b,u..w))
}
pub fn utf16_range(text:&str,range:Range<usize>)->Option<Range<usize>>{
    if range.start>range.end||!text.is_char_boundary(range.start)||!text.is_char_boundary(range.end){return None;}
    Some(text[..range.start].encode_utf16().count()..text[..range.end].encode_utf16().count())
}
#[derive(Default)]
pub struct Composition{
    pending:Option<Pending>,
}
struct Pending{
    baseline:String,
    replacement:Range<usize>,
    preedit:String,
    selection:Range<usize>,
}
impl Composition{
    pub fn update(&mut self,editor:&Editor,replacement:Range<usize>,preedit:&str,selection:Range<usize>,limit:usize,multiline:bool)->Result<(),&'static str>{
        let replacement=byte_range(editor.text(),replacement).ok_or("Invalid UTF-16 replacement range.")?;
        let selection=byte_range(preedit,selection).ok_or("Invalid UTF-16 composition selection.")?;
        // Reject rather than silently expand a native replacement into a neighboring grapheme.
        if !editor.grapheme_range(&replacement){return Err("Replacement splits a grapheme.");}
        if preedit.len()>limit||editor.len()-replacement.len()>limit-preedit.len(){return Err("Composition exceeds field size limit.");}
        if preedit.chars().any(|ch|ch.is_control()&&!(multiline&&matches!(ch,'\n'|'\t'))){return Err("Unsupported composition character.");}
        self.pending=Some(Pending{baseline:editor.text().to_owned(),replacement,preedit:preedit.into(),selection});
        Ok(())
    }
    pub fn preview(&self,editor:&Editor)->Option<(String,Range<usize>,Range<usize>)>{
        let pending=self.pending.as_ref()?;
        if pending.baseline!=editor.text(){return None;}
        let mut text=pending.baseline.clone();
        text.replace_range(pending.replacement.clone(),&pending.preedit);
        let start=pending.replacement.start;
        Some((text,start..start+pending.preedit.len(),start+pending.selection.start..start+pending.selection.end))
    }
    #[cfg(test)]
    pub fn display(&self,editor:&Editor)->Option<String>{
        let (text,marked,selected)=self.preview(editor)?;
        let mut result=String::new();
        result.push_str(&text[..marked.start]);result.push('⟦');
        result.push_str(&text[marked.start..selected.start]);
        if selected.is_empty(){result.push('│');}
        else{result.push('‹');result.push_str(&text[selected.clone()]);result.push('›');}
        result.push_str(&text[selected.end..marked.end]);result.push('⟧');
        result.push_str(&text[marked.end..]);Some(result)
    }
    pub fn cancel(&mut self){self.pending=None;}
    pub fn replacement(&self,editor:&Editor)->Option<Range<usize>>{let p=self.pending.as_ref()?;if p.baseline!=editor.text(){return None;}utf16_range(editor.text(),p.replacement.clone())}
    /// Apply a native range relative to the virtual document, but only within
    /// the current marked span. Never modify committed neighboring text.
    fn splice(&self,editor:&Editor,range:Option<Range<usize>>,input:&str,limit:usize)->Result<(String,usize),&'static str>{
        let pending=self.pending.as_ref().ok_or("No active composition.")?;
        if pending.baseline!=editor.text(){return Err("Composition no longer matches the document.");}
        let (preview,marked,_)=self.preview(editor).ok_or("No active composition.")?;
        let bytes=match range{
            Some(range)=>byte_range(&preview,range).ok_or("Invalid UTF-16 composition range.")?,
            None=>marked.clone(),
        };
        if bytes.start<marked.start||bytes.end>marked.end{return Err("Replacement outside marked text.");}
        let local=bytes.start-marked.start..bytes.end-marked.start;
        if input.len()>limit||pending.preedit.len()-local.len()>limit-input.len(){return Err("Composition exceeds field size limit.");}
        let mut next=pending.preedit.clone();
        let inserted=local.start;
        next.replace_range(local,input);
        Ok((next,inserted))
    }
    pub fn update_native(&mut self,editor:&Editor,range:Option<Range<usize>>,input:&str,selection:Option<Range<usize>>,limit:usize,multiline:bool)->Result<(),&'static str>{
        let (next,inserted)=self.splice(editor,range,input,limit)?;
        let replacement=self.replacement(editor).ok_or("Invalid composition replacement range.")?;
        let selected=selection.unwrap_or_else(||{let end=input.encode_utf16().count();end..end});
        // Selection supplied by the platform is relative to the new fragment.
        byte_range(input,selected.clone()).ok_or("Invalid UTF-16 composition selection.")?;
        let base=next[..inserted].encode_utf16().count();
        self.update(editor,replacement,&next,base+selected.start..base+selected.end,limit,multiline)
    }
    pub fn commit_native(&mut self,editor:&mut Editor,range:Option<Range<usize>>,input:&str,limit:usize,multiline:bool)->Result<(),&'static str>{
        let (next,_)=self.splice(editor,range,input,limit)?;
        self.commit(editor,&next,limit,multiline)
    }
    pub fn commit(&mut self,editor:&mut Editor,input:&str,limit:usize,multiline:bool)->Result<(),&'static str>{
        let pending=self.pending.as_ref().ok_or("No active composition.")?;
        if pending.baseline!=editor.text(){self.cancel();return Err("Composition no longer matches the document.");}
        editor.replace_bytes(pending.replacement.clone(),input,limit,multiline)?;
        self.cancel();Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn utf16_surrogate_boundaries(){
        let text="a🦀é";
        assert_eq!(byte_range(text,1..3),Some(1..5));
        assert_eq!(utf16_range(text,1..5),Some(1..3));
        assert!(byte_range(text,2..3).is_none());
        assert!(byte_range(text,3..99).is_none());
        assert!(utf16_range(text,2..5).is_none());
    }
    #[test]fn native_read_ranges_expand_surrogates_but_not_out_of_bounds(){
        let text="a🦀é";
        assert_eq!(adjusted_read_range(text,2..3),Some((1..5,1..3)));
        assert_eq!(adjusted_read_range(text,2..2),Some((1..5,1..3)));
        assert_eq!(adjusted_read_range(text,3..4),Some((5..7,3..4)));
        assert_eq!(adjusted_read_range(text,4..4),Some((7..7,4..4)));
        assert!(adjusted_read_range(text,0..5).is_none());
        assert!(adjusted_read_range(text,3..1).is_none());
        assert!(byte_range(text,2..3).is_none());
    }
    #[test]fn preedit_is_not_committed_and_undo_is_atomic(){
        let mut e=Editor::new("a🦀z".into());
        let mut c=Composition::default();
        c.update(&e,1..3,"に",1..1,32,false).unwrap();
        assert_eq!(e.text(),"a🦀z");
        c.update(&e,1..3,"日本",2..2,32,false).unwrap();
        let (preview,marked,selection)=c.preview(&e).unwrap();
        assert_eq!(preview,"a日本z");assert_eq!(&preview[marked],"日本");assert_eq!(selection,7..7);
        c.commit(&mut e,"日本",32,false).unwrap();
        assert_eq!(e.text(),"a日本z");e.undo();assert_eq!(e.text(),"a🦀z");
        assert!(c.preview(&e).is_none());
    }
    #[test]fn marked_selection_rendering_does_not_mutate_payload(){
        let e=Editor::new("a🦀z".into());
        let mut c=Composition::default();
        c.update(&e,1..3,"日本",1..1,64,false).unwrap();
        assert_eq!(c.display(&e).as_deref(),Some("a⟦日│本⟧z"));
        c.update(&e,1..3,"日本",0..1,64,false).unwrap();
        assert_eq!(c.display(&e).as_deref(),Some("a⟦‹日›本⟧z"));
        assert_eq!(e.text(),"a🦀z");
        c.cancel();assert!(c.display(&e).is_none());
    }
    #[test]fn partial_native_replacements_are_transactional(){
        let mut e=Editor::new("a🦀z".into());
        let mut c=Composition::default();
        c.update(&e,1..3,"日本語",3..3,64,false).unwrap();
        c.update_native(&e,Some(2..3),"🦀",Some(2..2),64,false).unwrap();
        let (preview,marked,selected)=c.preview(&e).unwrap();
        assert_eq!(preview,"a日🦀語z");assert_eq!(&preview[marked],"日🦀語");
        assert_eq!(utf16_range(&preview,selected),Some(4..4));
        assert!(c.update_native(&e,Some(3..4),"x",None,64,false).is_err());
        assert!(c.commit_native(&mut e,Some(0..2),"x",64,false).is_err());
        assert_eq!(e.text(),"a🦀z");
        c.commit_native(&mut e,Some(4..5),"文",64,false).unwrap();
        assert_eq!(e.text(),"a日🦀文z");e.undo();assert_eq!(e.text(),"a🦀z");
    }
    #[test]fn invalid_or_cancelled_composition_preserves_document(){
        let mut e=Editor::new("a\u{301}z".into());
        let mut c=Composition::default();
        assert!(c.update(&e,1..2,"x",0..1,32,false).is_err());
        c.update(&e,0..2,"x",0..1,32,false).unwrap();
        assert!(c.commit(&mut e,"too long",4,false).is_err());assert_eq!(e.text(),"a\u{301}z");
        c.cancel();assert!(c.commit(&mut e,"x",32,false).is_err());
        c.update(&e,0..2,"x",0..1,32,false).unwrap();
        e.insert("!",32,false).unwrap();assert!(c.preview(&e).is_none());
        assert!(c.commit(&mut e,"x",32,false).is_err());assert_eq!(e.text(),"a\u{301}z!");
    }
}

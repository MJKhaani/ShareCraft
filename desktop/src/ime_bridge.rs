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
    pub fn cancel(&mut self){self.pending=None;}
    pub fn replacement(&self,editor:&Editor)->Option<Range<usize>>{let p=self.pending.as_ref()?;if p.baseline!=editor.text(){return None;}utf16_range(editor.text(),p.replacement.clone())}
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

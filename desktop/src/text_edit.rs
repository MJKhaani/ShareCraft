//! Bounded keyboard editor for non-secret fields. Byte offsets always lie
//! on UTF-8 scalar boundaries. No clipboard polling or implicit sending.
use std::ops::Range;
#[derive(Default)]
pub struct Editor{value:String,anchor:usize,cursor:usize}
impl Editor{
    pub fn new(value:String)->Self{let n=value.len();Self{value,anchor:n,cursor:n}}
    pub fn text(&self)->&str{&self.value}
    pub fn len(&self)->usize{self.value.len()}
    pub fn is_empty(&self)->bool{self.value.is_empty()}
    pub fn clear(&mut self){*self=Self::default();}
    fn selection(&self)->Range<usize>{self.anchor.min(self.cursor)..self.anchor.max(self.cursor)}
    pub fn selected(&self)->&str{&self.value[self.selection()]}
    pub fn select_all(&mut self){self.anchor=0;self.cursor=self.value.len();}
    fn move_to(&mut self,target:usize,extend:bool){
        self.cursor=target;if !extend{self.anchor=target;}
    }
    pub fn left(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.start}
            else{self.value[..self.cursor].char_indices().last().map(|(i,_)|i).unwrap_or(0)};
        self.move_to(next,extend);
    }
    pub fn right(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.end}
            else{self.cursor+self.value[self.cursor..].chars().next().map(char::len_utf8).unwrap_or(0)};
        self.move_to(next,extend);
    }
    pub fn home(&mut self,extend:bool,document:bool){
        let next=if document{0}else{self.value[..self.cursor].rfind('\n').map(|i|i+1).unwrap_or(0)};
        self.move_to(next,extend);
    }
    pub fn end(&mut self,extend:bool,document:bool){
        let next=if document{self.value.len()}else{self.value[self.cursor..].find('\n').map(|i|self.cursor+i).unwrap_or(self.value.len())};
        self.move_to(next,extend);
    }
    pub fn delete_selection(&mut self)->bool{
        let selection=self.selection();if selection.is_empty(){return false;}
        let start=selection.start;self.value.replace_range(selection,"");self.move_to(start,false);true
    }
    pub fn backspace(&mut self){
        if self.delete_selection(){return;}self.left(true);self.delete_selection();
    }
    pub fn delete(&mut self){
        if self.delete_selection(){return;}self.right(true);self.delete_selection();
    }
    pub fn insert(&mut self,input:&str,limit:usize,multiline:bool)->Result<(),&'static str>{
        // Bound normalization allocation even if CRLF reduces the byte count.
        if input.len()>limit.saturating_mul(2){return Err("Text exceeds field size limit.");}
        let normalized=input.replace("\r\n","\n").replace('\r',"\n");
        if normalized.chars().any(|ch|ch.is_control()&&!(multiline&&matches!(ch,'\n'|'\t'))){
            return Err("Unsupported control characters in text field.");
        }
        let selection=self.selection();
        if self.value.len()-selection.len()+normalized.len()>limit{return Err("Text exceeds field size limit; previous text preserved.");}
        let next=selection.start+normalized.len();
        self.value.replace_range(selection,&normalized);self.move_to(next,false);Ok(())
    }
    // A textual caret and selection markers are a preview, not inserted data.
    pub fn display(&self,focused:bool,hint:&str)->String{
        if !focused{return if self.value.is_empty(){hint.into()}else{self.value.clone()};}
        let s=self.selection();
        if s.is_empty(){format!("{}│{}",&self.value[..self.cursor],&self.value[self.cursor..])}
        else{format!("{}⟦{}⟧{}",&self.value[..s.start],&self.value[s.clone()],&self.value[s.end..])}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn unicode_cursor_selection_and_replacement(){
        let mut e=Editor::new("aΩ🦀z".into());
        e.left(false);e.left(true);assert_eq!(e.selected(),"🦀");
        e.insert("é",16,false).unwrap();assert_eq!(e.text(),"aΩéz");
        e.backspace();assert_eq!(e.text(),"aΩz");
        e.left(false);e.delete();assert_eq!(e.text(),"az");
    }
    #[test]fn paste_limits_and_control_rejection_are_atomic(){
        let mut e=Editor::new("abc".into());e.select_all();
        assert!(e.insert("123456",5,false).is_err());assert_eq!(e.selected(),"abc");
        assert!(e.insert("a\nb",5,false).is_err());assert_eq!(e.text(),"abc");
        e.insert("a\r\nb",5,true).unwrap();assert_eq!(e.text(),"a\nb");
        e.home(false,false);assert_eq!(e.cursor,2);
        e.home(false,true);assert_eq!(e.cursor,0);
        e.end(true,true);assert_eq!(e.selected(),"a\nb");
        assert!(e.delete_selection());assert!(e.is_empty());
    }
    #[test]fn rendering_never_changes_payload(){
        let mut e=Editor::new("hello".into());e.left(false);
        assert_eq!(e.display(true,"hint"),"hell│o");
        e.select_all();assert_eq!(e.display(true,"hint"),"⟦hello⟧");
        assert_eq!(e.text(),"hello");e.clear();assert_eq!(e.display(false,"hint"),"hint");
    }
}

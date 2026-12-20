//! Bounded non-secret keyboard editing, with extended grapheme boundaries.
use std::{collections::VecDeque,ops::Range};
use unicode_segmentation::UnicodeSegmentation;
const HISTORY_LIMIT:usize=32;
#[path="ime_bridge.rs"]
pub(crate) mod ime_bridge;
#[derive(Clone,Default)]
struct Snapshot{value:String,anchor:usize,cursor:usize}
#[derive(Default)]
pub struct Editor{current:Snapshot,undo:VecDeque<Snapshot>,redo:VecDeque<Snapshot>,preferred_column:Option<usize>}
fn floor_boundary(s:&str,at:usize)->usize{
    if at>=s.len(){return s.len();}
    s.grapheme_indices(true).map(|(i,_)|i).take_while(|i|*i<=at).last().unwrap_or(0)
}
fn ceil_boundary(s:&str,at:usize)->usize{
    s.grapheme_indices(true).map(|(i,_)|i).find(|i|*i>=at).unwrap_or(s.len())
}
fn push_bounded(history:&mut VecDeque<Snapshot>,snapshot:Snapshot){
    if history.len()>=HISTORY_LIMIT{history.pop_front();}
    history.push_back(snapshot);
}
impl Editor{
    pub fn new(value:String)->Self{let n=value.len();Self{current:Snapshot{value,anchor:n,cursor:n},..Self::default()}}
    pub fn text(&self)->&str{&self.current.value}
    pub fn len(&self)->usize{self.current.value.len()}
    pub fn is_empty(&self)->bool{self.current.value.is_empty()}
    // Discard history after explicit clear or successful send.
    pub fn clear(&mut self){*self=Self::default();}
    pub(crate) fn selection(&self)->Range<usize>{self.current.anchor.min(self.current.cursor)..self.current.anchor.max(self.current.cursor)}
    pub(crate) fn reversed(&self)->bool{self.current.cursor<self.current.anchor}
    pub fn selected(&self)->&str{&self.text()[self.selection()]}
    pub fn select_all(&mut self){self.preferred_column=None;self.current.anchor=0;self.current.cursor=self.len();}
    fn checkpoint(&mut self){self.preferred_column=None;push_bounded(&mut self.undo,self.current.clone());self.redo.clear();}
    pub fn undo(&mut self){
        self.preferred_column=None;
        if let Some(previous)=self.undo.pop_back(){
            let old=std::mem::replace(&mut self.current,previous);push_bounded(&mut self.redo,old);
        }
    }
    pub fn redo(&mut self){
        self.preferred_column=None;
        if let Some(next)=self.redo.pop_back(){
            let old=std::mem::replace(&mut self.current,next);push_bounded(&mut self.undo,old);
        }
    }
    fn move_to(&mut self,target:usize,extend:bool){
        self.preferred_column=None;
        self.current.cursor=floor_boundary(self.text(),target);
        if !extend{self.current.anchor=self.current.cursor;}
    }
    // A shaped glyph may map inside an extended cluster. Snap to the
    // same safe boundaries as keyboard movement, without adding undo entries.
    pub(crate) fn pointer_select(&mut self,target:usize,extend:bool){
        self.move_to(target,extend);
    }
    fn collapse_after_edit(&mut self,at:usize){
        // An edit can join neighboring clusters, so snap to a valid boundary.
        let at=ceil_boundary(self.text(),at);
        self.current.cursor=at;self.current.anchor=at;
    }
    pub fn left(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.start}
            else{self.text().grapheme_indices(true).map(|(i,_)|i).take_while(|i|*i<self.current.cursor).last().unwrap_or(0)};
        self.move_to(next,extend);
    }
    pub fn right(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.end}
            else{self.text().grapheme_indices(true).map(|(i,_)|i).find(|i|*i>self.current.cursor).unwrap_or(self.len())};
        self.move_to(next,extend);
    }
    // Word boundaries use Unicode word segmentation, not ASCII whitespace.
    // Movement skips separators and punctuation between word segments.
    fn word_left_target(&self)->usize{
        let cursor=self.current.cursor;
        self.text().unicode_word_indices().map(|(i,_)|i).take_while(|i|*i<cursor).last().unwrap_or(0)
    }
    fn word_right_target(&self)->usize{
        let cursor=self.current.cursor;
        self.text().unicode_word_indices().map(|(i,w)|i+w.len()).find(|i|*i>cursor).unwrap_or(self.len())
    }
    pub fn word_left(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.start}else{self.word_left_target()};
        self.move_to(next,extend);
    }
    pub fn word_right(&mut self,extend:bool){
        let selection=self.selection();
        let next=if !extend&&!selection.is_empty(){selection.end}else{ceil_boundary(self.text(),self.word_right_target())};
        self.move_to(next,extend);
    }
    pub fn delete_word_left(&mut self){
        if self.delete_selection(){return;}
        let start=floor_boundary(self.text(),self.word_left_target());
        self.remove(start..self.current.cursor);
    }
    pub fn delete_word_right(&mut self){
        if self.delete_selection(){return;}
        let end=ceil_boundary(self.text(),self.word_right_target());
        self.remove(self.current.cursor..end);
    }
    pub fn home(&mut self,extend:bool,document:bool){
        let next=if document{0}else{self.text()[..self.current.cursor].rfind('\n').map(|i|i+1).unwrap_or(0)};
        self.move_to(next,extend);
    }
    pub fn end(&mut self,extend:bool,document:bool){
        let next=if document{self.len()}else{self.text()[self.current.cursor..].find('\n').map(|i|self.current.cursor+i).unwrap_or(self.len())};
        self.move_to(next,extend);
    }
    pub fn vertical(&mut self,down:bool,extend:bool){
        let text=self.text();let cursor=self.current.cursor;
        let start=text[..cursor].rfind('\n').map(|i|i+1).unwrap_or(0);
        let end=text[cursor..].find('\n').map(|i|cursor+i).unwrap_or(text.len());
        let column=self.preferred_column.unwrap_or_else(||text[start..cursor].graphemes(true).count());
        let (other_start,other_end)=if down{
            if end==text.len(){return;}
            let next=end+1;
            (next,text[next..].find('\n').map(|i|next+i).unwrap_or(text.len()))
        }else{
            if start==0{return;}
            let previous_end=start-1;
            (text[..previous_end].rfind('\n').map(|i|i+1).unwrap_or(0),previous_end)
        };
        let next=text[other_start..other_end].grapheme_indices(true).nth(column)
            .map(|(i,_)|other_start+i).unwrap_or(other_end);
        self.move_to(next,extend);
        self.preferred_column=Some(column);
    }
    fn remove(&mut self,range:Range<usize>)->bool{
        if range.is_empty(){return false;}
        self.checkpoint();let start=range.start;
        self.current.value.replace_range(range,"");self.collapse_after_edit(start);true
    }
    pub fn delete_selection(&mut self)->bool{let range=self.selection();self.remove(range)}
    pub fn backspace(&mut self){
        if self.delete_selection(){return;}
        let end=self.current.cursor;
        let start=self.text().grapheme_indices(true).map(|(i,_)|i).take_while(|i|*i<end).last().unwrap_or(0);
        self.remove(start..end);
    }
    pub fn delete(&mut self){
        if self.delete_selection(){return;}
        let start=self.current.cursor;
        let end=self.text().grapheme_indices(true).map(|(i,_)|i).find(|i|*i>start).unwrap_or(self.len());
        self.remove(start..end);
    }
    fn grapheme_range(&self,range:&Range<usize>)->bool{
        range.start<=range.end&&range.end<=self.len()&&floor_boundary(self.text(),range.start)==range.start&&floor_boundary(self.text(),range.end)==range.end
    }
    pub(crate) fn replace_bytes(&mut self,range:Range<usize>,input:&str,limit:usize,multiline:bool)->Result<(),&'static str>{
        if !self.grapheme_range(&range){return Err("Invalid grapheme replacement range.");}
        if range.is_empty()&&input.is_empty(){return Ok(());}
        let (anchor,cursor)=(self.current.anchor,self.current.cursor);
        self.current.anchor=range.start;self.current.cursor=range.end;
        let result=self.insert(input,limit,multiline);
        if result.is_err(){self.current.anchor=anchor;self.current.cursor=cursor;}
        else if let Some(previous)=self.undo.back_mut(){previous.anchor=anchor;previous.cursor=cursor;}
        result
    }
    pub fn insert(&mut self,input:&str,limit:usize,multiline:bool)->Result<(),&'static str>{
        if input.len()>limit.saturating_mul(2){return Err("Text exceeds field size limit.");}
        let normalized=input.replace("\r\n","\n").replace('\r',"\n");
        if normalized.chars().any(|ch|ch.is_control()&&!(multiline&&matches!(ch,'\n'|'\t'))){
            return Err("Unsupported control characters in text field.");
        }
        let selection=self.selection();
        if self.len()-selection.len()+normalized.len()>limit{return Err("Text exceeds field size limit; previous text preserved.");}
        if selection.is_empty()&&normalized.is_empty(){return Ok(());}
        self.checkpoint();let next=selection.start+normalized.len();
        self.current.value.replace_range(selection,&normalized);self.collapse_after_edit(next);Ok(())
    }
    pub fn display(&self,focused:bool,hint:&str)->String{
        let text=self.text();
        if !focused{return if text.is_empty(){hint.into()}else{text.into()};}
        let s=self.selection();let cursor=self.current.cursor;
        if s.is_empty(){format!("{}│{}",&text[..cursor],&text[cursor..])}
        else{format!("{}⟦{}⟧{}",&text[..s.start],&text[s.clone()],&text[s.end..])}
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
    #[test]fn extended_clusters_and_joined_insert(){
        let mut e=Editor::new("a\u{301}👩‍💻🇮🇷".into());
        e.backspace();assert_eq!(e.text(),"a\u{301}👩‍💻");
        e.backspace();assert_eq!(e.text(),"a\u{301}");
        e.left(true);assert_eq!(e.selected(),"a\u{301}");
        e.delete_selection();assert!(e.is_empty());
        e.insert("a",64,false).unwrap();e.insert("\u{301}",64,false).unwrap();
        e.backspace();assert!(e.is_empty());
        let mut e=Editor::new("👩💻".into());e.left(false);
        e.insert("\u{200d}",64,false).unwrap();assert_eq!(e.text(),"👩‍💻");
        assert_eq!(e.current.cursor,e.len());e.backspace();assert!(e.is_empty());
    }
    #[test]fn undo_redo_and_history_limit(){
        let mut e=Editor::new("abc".into());e.select_all();
        e.insert("def",16,false).unwrap();
        e.undo();assert_eq!(e.text(),"abc");assert_eq!(e.selected(),"abc");
        e.redo();assert_eq!(e.text(),"def");
        e.undo();e.insert("x",16,false).unwrap();e.redo();assert_eq!(e.text(),"x");
        for _ in 0..40{e.insert("a",100,false).unwrap();}
        assert_eq!(e.undo.len(),HISTORY_LIMIT);
        e.clear();e.undo();assert!(e.is_empty());assert!(e.redo.is_empty());
    }
    #[test]fn paste_limits_and_control_rejection_are_atomic(){
        let mut e=Editor::new("abc".into());e.select_all();
        assert!(e.insert("123456",5,false).is_err());assert_eq!(e.selected(),"abc");
        assert!(e.insert("a\nb",5,false).is_err());assert_eq!(e.text(),"abc");assert!(e.undo.is_empty());
        e.insert("a\r\nb",5,true).unwrap();assert_eq!(e.text(),"a\nb");
        e.home(false,false);assert_eq!(e.current.cursor,2);
        e.home(false,true);assert_eq!(e.current.cursor,0);
        e.end(true,true);assert_eq!(e.selected(),"a\nb");
        assert!(e.delete_selection());assert!(e.is_empty());
    }
    #[test]fn vertical_moves_by_logical_line(){
        let mut e=Editor::new("a\u{301}b\n👩‍💻c\nx".into());
        e.home(false,true);e.right(false);e.vertical(true,false);
        assert_eq!(&e.text()[e.current.cursor..],"c\nx");
        e.vertical(true,false);assert_eq!(e.current.cursor,e.len());
        e.vertical(false,false);assert_eq!(&e.text()[e.current.cursor..],"c\nx");
    }
    #[test]fn word_navigation_and_deletion_are_unicode_safe(){
        let mut e=Editor::new("café, سلام world".into());
        e.word_left(true);assert_eq!(e.selected(),"world");
        e.delete_word_left();assert_eq!(e.text(),"café, سلام ");
        e.delete_word_left();assert_eq!(e.text(),"café, ");
        e.undo();assert_eq!(e.text(),"café, سلام ");
        e.home(false,true);e.word_right(true);assert_eq!(e.selected(),"café");
        e.delete_word_right();assert_eq!(e.text(),", سلام ");
        let mut e=Editor::new("a\u{301} 👩‍💻 b".into());
        e.home(false,true);e.word_right(false);assert_eq!(&e.text()[..e.current.cursor],"a\u{301}");
        e.delete_word_right();assert_eq!(e.text(),"a\u{301}");
    }
    #[test]fn vertical_navigation_preserves_preferred_column(){
        let mut e=Editor::new("abcde\nx\n12345".into());
        e.home(false,true);for _ in 0..4{e.right(false);}
        e.vertical(true,false);assert_eq!(&e.text()[e.current.cursor..],"\n12345");
        e.vertical(true,false);assert_eq!(&e.text()[e.current.cursor..],"5");
        e.vertical(false,false);e.left(false);e.vertical(false,false);
        assert_eq!(e.current.cursor,0);
    }
    #[test]fn pointer_selection_is_grapheme_safe_and_does_not_edit(){
        let mut e=Editor::new("a\u{301}👩‍💻z".into());
        e.pointer_select(1,false);assert_eq!(e.selection(),0..0);
        e.pointer_select(4,true);assert_eq!(e.selected(),"a\u{301}");
        e.pointer_select(usize::MAX,true);assert_eq!(e.selected(),e.text());
        e.pointer_select(3,false);e.pointer_select(0,true);
        assert!(e.reversed());assert_eq!(e.selected(),"a\u{301}");
        e.undo();assert_eq!(e.text(),"a\u{301}👩‍💻z");
    }
    #[test]fn rendering_never_changes_payload(){
        let mut e=Editor::new("hello".into());e.left(false);
        assert_eq!(e.display(true,"hint"),"hell│o");
        e.select_all();assert_eq!(e.display(true,"hint"),"⟦hello⟧");
        assert_eq!(e.text(),"hello");e.clear();assert_eq!(e.display(false,"hint"),"hint");
    }
}

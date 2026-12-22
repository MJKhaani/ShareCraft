//! Bounded local selection, separate from network transfers.
use std::path::{Path,PathBuf};
const MAX_PATHS:usize=1024;
const MAX_PATH_BYTES:usize=1024*1024;
const PAGE_SIZE:usize=12;
#[derive(Default)]
pub struct Selection{last_drop:Option<(usize,usize)>,paths:Vec<PathBuf>,page:usize,recipient:Option<String>}
impl Selection{
    pub fn len(&self)->usize{self.paths.len()}
    pub fn is_empty(&self)->bool{self.paths.is_empty()}
    pub fn paths(&self)->&[PathBuf]{&self.paths}
    pub fn page_count(&self)->usize{self.len().div_ceil(PAGE_SIZE).max(1)}
    pub fn page_index(&self)->usize{self.page}
    pub fn visible(&self)->&[PathBuf]{
        let start=self.page*PAGE_SIZE;
        &self.paths[start..(start+PAGE_SIZE).min(self.len())]
    }
    pub fn next(&mut self){self.page=(self.page+1).min(self.page_count()-1);}
    pub fn previous(&mut self){self.page=self.page.saturating_sub(1);}
    pub fn recipient(&self)->Option<&str>{self.recipient.as_deref()}
    pub fn assign(&mut self,key:String){if !self.is_empty(){self.recipient=Some(key);}}
    pub fn unassign(&mut self){self.recipient=None;}
    pub fn remember_drop(&mut self,before:usize,old_page:usize){
        if before<self.len(){
            self.last_drop=Some((before,old_page));
            self.page=before/PAGE_SIZE;
        }
    }
    pub fn drop_count(&self)->usize{self.last_drop.map_or(0,|(start,_)|self.len()-start)}
    pub fn undo_drop(&mut self){
        if let Some((start,page))=self.last_drop.take(){
            self.paths.truncate(start);
            self.page=page.min(self.page_count()-1);
            if self.paths.is_empty(){self.recipient=None;}
        }
    }
    pub fn clear(&mut self){self.last_drop=None;self.paths.clear();self.page=0;self.recipient=None;}
    pub fn remove(&mut self,path:&Path){
        self.last_drop=None;
        self.paths.retain(|p|p.as_path()!=path);self.page=self.page.min(self.page_count()-1);if self.is_empty(){self.recipient=None;}
    }
    pub fn add_for(&mut self,key:&str,paths:Vec<PathBuf>)->Result<(),&'static str>{
        if !self.is_empty()&&self.recipient()!=Some(key){return Err("Staged files are unassigned or assigned elsewhere. Assign the selected device explicitly before dropping more files.");}
        self.add(paths)?;
        if !self.is_empty(){self.assign(key.to_owned());}
        Ok(())
    }
    pub fn accepts(&self,key:&str)->bool{self.recipient().is_none_or(|target|target==key)}
    pub fn add(&mut self,paths:Vec<PathBuf>)->Result<(),&'static str>{
        if paths.len()>MAX_PATHS{return Err("Maximum 1024 items per selection; selection unchanged.");}
        let mut next=self.paths.clone();
        for path in paths{
            if !path.is_absolute(){return Err("Only absolute local paths are accepted; selection unchanged.");}
            if !next.contains(&path){
                if next.len()>=MAX_PATHS{return Err("Maximum 1024 selected paths; selection unchanged.");}
                next.push(path);
            }
        }
        let bytes=next.iter().try_fold(0usize,|n,p|n.checked_add(p.as_os_str().len()).and_then(|n|n.checked_add(4)));
        if bytes.is_none_or(|n|n>MAX_PATH_BYTES){return Err("Selected path data exceeds 1 MiB; selection unchanged.");}
        if next.len()!=self.paths.len(){self.last_drop=None;}
        self.paths=next;Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn targeted_drops_cannot_retarget_existing_selection(){
        let root=std::env::current_dir().unwrap();let mut s=Selection::default();
        let one=root.join("one");let two=root.join("two");
        s.add_for("peer-a",vec![one.clone()]).unwrap();
        assert!(s.add_for("peer-b",vec![two.clone()]).is_err());
        assert_eq!(s.paths(),&[one.clone()]);assert!(!s.accepts("peer-b"));
        assert!(s.add_for("peer-a",vec![PathBuf::from("relative")]).is_err());
        assert_eq!(s.recipient(),Some("peer-a"));
        s.assign("peer-b".into());s.add_for("peer-b",vec![two]).unwrap();
        s.clear();assert!(s.recipient().is_none());
        s.add(vec![one.clone()]).unwrap();assert!(s.add_for("peer-a",vec![one.clone()]).is_err());
        s.assign("peer-a".into());s.remove(&one);assert!(s.recipient().is_none());
    }
    #[test]fn undo_only_removes_new_paths_from_last_drop(){
        let root=std::env::current_dir().unwrap();let mut s=Selection::default();
        let first=root.join("first");let last=root.join("last");
        s.add_for("peer",vec![first.clone()]).unwrap();
        s.add_for("peer",vec![first.clone(),last.clone()]).unwrap();
        s.remember_drop(1,0);
        assert_eq!(s.drop_count(),1);
        assert!(s.add_for("other",vec![last.clone()]).is_err());
        s.undo_drop();assert_eq!(s.paths(),std::slice::from_ref(&first));
        assert_eq!(s.recipient(),Some("peer"));
        s.clear();s.add_for("peer",vec![first]).unwrap();s.remember_drop(0,0);
        s.undo_drop();assert!(s.is_empty());assert_eq!(s.recipient(),None);
        s.add(vec![last.clone()]).unwrap();s.remember_drop(0,0);s.remove(&last);
        assert_eq!(s.drop_count(),0);
    }
    #[test]fn page_remove_and_clamp(){
        let root=std::env::current_dir().unwrap();let mut s=Selection::default();
        let items=(0..25).map(|i|root.join(format!("file-{i}"))).collect::<Vec<_>>();
        s.add(items.clone()).unwrap();assert_eq!(s.page_count(),3);
        s.next();assert_eq!(s.visible(),&items[12..24]);s.next();
        assert_eq!(s.visible(),&items[24..]);
        s.remove(&items[24]);assert_eq!(s.page_index(),1);
        assert_eq!(s.visible(),&items[12..24]);
        s.previous();assert_eq!(s.visible(),&items[..12]);
        s.clear();assert!(s.visible().is_empty());assert_eq!(s.page_index(),0);
    }
    #[test]fn aggregate_path_bytes_and_duplicate_batch_are_bounded(){
        let root=std::env::current_dir().unwrap();let mut s=Selection::default();
        let first=root.join("original");s.add(vec![first.clone()]).unwrap();
        assert!(s.add(vec![first.clone();MAX_PATHS+1]).is_err());
        assert!(s.add(vec![root.join("x".repeat(MAX_PATH_BYTES))]).is_err());
        assert_eq!(s.paths(),&[first]);
        let a=root.join("a".repeat(MAX_PATH_BYTES/2));
        let b=root.join("b".repeat(MAX_PATH_BYTES/2));
        s.add(vec![a.clone()]).unwrap();
        assert!(s.add(vec![b]).is_err());
        assert_eq!(s.paths().len(),2);assert_eq!(s.paths()[1],a);
    }
    #[test]fn atomic_bounds_and_dedup(){
        let root=std::env::current_dir().unwrap();let mut s=Selection::default();
        let original=root.join("name");s.add(vec![original.clone(),original.clone()]).unwrap();
        assert_eq!(s.len(),1);
        assert!(s.add(vec![root.join("other"),PathBuf::from("relative")]).is_err());
        assert_eq!(s.paths(),&[original.clone()]);
        assert!(s.add((0..1024).map(|i|root.join(format!("file-{i}"))).collect()).is_err());
        assert_eq!(s.paths(),&[original]);
    }
}

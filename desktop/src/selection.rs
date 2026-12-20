//! Bounded local selection, separate from network transfers.
use std::path::{Path,PathBuf};
const MAX_PATHS:usize=1024;
const MAX_PATH_BYTES:usize=1024*1024;
const PAGE_SIZE:usize=12;
#[derive(Default)]
pub struct Selection{paths:Vec<PathBuf>,page:usize}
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
    pub fn clear(&mut self){self.paths.clear();self.page=0;}
    pub fn remove(&mut self,path:&Path){
        self.paths.retain(|p|p.as_path()!=path);self.page=self.page.min(self.page_count()-1);
    }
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
        self.paths=next;Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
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

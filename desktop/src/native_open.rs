//! Validate native OS document-open events before staging.
use std::path::PathBuf;
pub const MAX_PATHS:usize=1024;
pub const MAX_BYTES:usize=1024*1024;
/// Transactional merge of native launch batches while setup is locked.
/// Bound native path bytes too; each source can deliver many individually valid batches.
pub fn merge_paths(existing:&[PathBuf],incoming:Vec<PathBuf>)->Result<Vec<PathBuf>,&'static str>{
    if existing.len()>MAX_PATHS||incoming.len()>MAX_PATHS{return Err("Native selection exceeds 1024 paths; previous selection preserved.");}
    let mut next=existing.to_vec();
    for path in incoming{
        if !path.is_absolute(){return Err("Native selection requires absolute local paths.");}
        if !next.contains(&path){
            if next.len()>=MAX_PATHS{return Err("Native selection exceeds 1024 paths; previous selection preserved.");}
            next.push(path);
        }
    }
    let total=next.iter().try_fold(0usize,|sum,path|sum.checked_add(path.as_os_str().len()).and_then(|n|n.checked_add(4)));
    if total.is_none_or(|n|n>MAX_BYTES){return Err("Native selection exceeds size limit; previous selection preserved.");}
    Ok(next)
}
/// Native service/Quick Action callers supply absolute arguments, not URLs or
/// shell expressions. An invalid batch is rejected as a unit.
pub fn service_paths(args:Vec<std::ffi::OsString>)->Result<Vec<PathBuf>,&'static str>{
    if args.is_empty()||args.len()>MAX_PATHS{return Err("Native service requires 1 to 1024 selected paths.");}
    merge_paths(&[],args.into_iter().map(PathBuf::from).collect())
}
pub fn file_urls(urls:Vec<String>)->Result<Vec<PathBuf>,&'static str>{
    if urls.len()>MAX_PATHS{return Err("Too many items in native file selection.");}
    let mut total=0usize;
    let mut paths=Vec::with_capacity(urls.len());
    for raw in urls{
        total=total.saturating_add(raw.len());
        if total>MAX_BYTES{return Err("Native file selection exceeds size limit.");}
        if raw.bytes().any(|b|b.is_ascii_control()){return Err("Invalid native file URL.");}
        let url=url::Url::parse(&raw).map_err(|_|"Invalid native file URL.")?;
        if url.scheme()!="file"||url.host_str().is_some_and(|h|h!="localhost")
            ||!url.username().is_empty()||url.password().is_some()||url.port().is_some()
            ||url.query().is_some()||url.fragment().is_some()||url.path().to_ascii_lowercase().contains("%00"){
            return Err("Only local filesystem URLs are supported.");
        }
        let path=url.to_file_path().map_err(|_|"Invalid native file path.")?;
        if !path.is_absolute(){return Err("Native file path must be absolute.");}
        if !paths.contains(&path){paths.push(path);}
    }
    merge_paths(&[],paths)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn reject_remote_and_invalid_requests(){
        for invalid in ["https://example.com/file","file://remote-host/share/file","file:///a%00b","file:///a?query","file:///a#fragment","not-a-url","file:///a\nb"]{
            assert!(file_urls(vec![invalid.into()]).is_err());
        }
        assert!(file_urls(vec!["file:///a".into();1025]).is_err());
        assert!(file_urls(vec![format!("file:///{}","a".repeat(MAX_BYTES))]).is_err());
    }
    #[test]fn service_selection_is_atomic_and_bounded(){
        let root=std::env::current_dir().unwrap();
        let one=root.join("space Ω & -name");
        let two=root.join("folder");
        assert_eq!(service_paths(vec![one.clone().into_os_string(),two.clone().into_os_string(),one.clone().into_os_string()]).unwrap(),vec![one.clone(),two]);
        assert!(service_paths(vec!["relative".into()]).is_err());
        assert!(service_paths(vec!["https://example.org/a".into()]).is_err());
        assert!(service_paths(vec![]).is_err());
        let full:Vec<_>=(0..MAX_PATHS).map(|i|root.join(format!("item-{i}"))).collect();
        assert!(merge_paths(&full,vec![one.clone()]).is_err());
        assert!(merge_paths(&[],vec![one.clone();MAX_PATHS+1]).is_err());
        assert_eq!(full.len(),MAX_PATHS);
        assert!(merge_paths(&[],vec![root.join("a".repeat(MAX_BYTES))]).is_err());
    }
    #[test]fn decode_and_dedup_local_paths(){
        let path=std::env::current_dir().unwrap().join("space and Ω.txt");
        let url=url::Url::from_file_path(&path).unwrap().to_string();
        assert_eq!(file_urls(vec![url.clone(),url]).unwrap(),vec![path]);
    }
}

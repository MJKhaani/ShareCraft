//! Validate native OS document-open events before staging.
use std::path::PathBuf;
const MAX_PATHS:usize=1024;
const MAX_BYTES:usize=1024*1024;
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
    Ok(paths)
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
    #[test]fn decode_and_dedup_local_paths(){
        let path=std::env::current_dir().unwrap().join("space and Ω.txt");
        let url=url::Url::from_file_path(&path).unwrap().to_string();
        assert_eq!(file_urls(vec![url.clone(),url]).unwrap(),vec![path]);
    }
}

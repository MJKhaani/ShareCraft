//! Resolve Nautilus local selection arguments without splitting or eval.
use std::{ffi::OsString,io,path::PathBuf};
pub fn resolve(uri:&str,args:Vec<OsString>)->io::Result<Vec<PathBuf>>{
    if args.is_empty()||args.len()>1024{return Err(io::Error::other("select between 1 and 1024 local items"));}
    let mut roots=crate::native_open::file_urls(vec![uri.into()]).map_err(io::Error::other)?;
    let root=roots.pop().ok_or_else(||io::Error::other("local folder required"))?;
    let mut paths=Vec::new();
    for value in args{
        if value.is_empty(){return Err(io::Error::other("empty selected path"));}
        let path=PathBuf::from(value);
        let path=if path.is_absolute(){path}else{root.join(path)};
        if !path.is_absolute(){return Err(io::Error::other("selected path must be absolute"));}
        if !paths.contains(&path){paths.push(path);}
    }
    Ok(paths)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn local_argv_and_remote_rejection(){
        let dir=std::env::current_dir().unwrap();
        let uri=url::Url::from_directory_path(&dir).unwrap().to_string();
        let names=["space file","line\nbreak","-dash","Ω"];
        let args=names.iter().map(|n|OsString::from(*n)).collect::<Vec<_>>();
        assert_eq!(resolve(&uri,args.clone()).unwrap(),names.iter().map(|n|dir.join(n)).collect::<Vec<_>>());
        assert!(resolve("smb://host/share",args).is_err());
        assert!(resolve(&uri,vec![]).is_err());
    }
}

//! Local launch arguments. No URLs, shell expansion, identity bypass or implicit send.
use std::{ffi::OsString,io,path::PathBuf};
pub const NOTIFICATION_URI:&str="sharecraft-notification://open/";
pub const PORTABLE_NOTIFICATION_URI:&str="sharecraft-portable-notification://open/";
pub enum Action{Help,Version,Open(Vec<PathBuf>)}
pub fn parse(args:impl IntoIterator<Item=OsString>,cwd:io::Result<PathBuf>)->io::Result<Action>{
    let mut args=args.into_iter().peekable();
    // Protocol input is untrusted. Only the fixed open-window URI is accepted;
    // it is an empty activation, never a path, transfer or credential operation.
    if args.peek().is_some_and(|s|s=="--notification-activate"||s=="--portable-notification-activate"){
        let expected=if args.next().is_some_and(|s|s=="--portable-notification-activate"){PORTABLE_NOTIFICATION_URI}else{NOTIFICATION_URI};
        if args.next().is_some_and(|s|s==expected)&&args.next().is_none(){return Ok(Action::Open(Vec::new()));}
        return Err(io::Error::other("invalid notification activation"));
    }
    if args.peek().is_some_and(|s|s=="--help"||s=="-h"){
        args.next();if args.next().is_none(){return Ok(Action::Help);}
        return Err(io::Error::other("help must be used alone"));
    }
    if args.peek().is_some_and(|s|s=="--version"){
        args.next();if args.next().is_none(){return Ok(Action::Version);}
        return Err(io::Error::other("version must be used alone"));
    }
    let mut paths=Vec::new();let mut positional=false;
    for arg in args{
        if !positional&&arg=="--"{positional=true;continue;}
        if !positional&&arg.to_string_lossy().starts_with('-'){return Err(io::Error::other("unknown option; use -- before paths starting with a dash"));}
        if arg.is_empty(){return Err(io::Error::other("empty launch path"));}
        let path=PathBuf::from(arg);
        let path=if path.is_absolute(){path}else{
            cwd.as_ref().map_err(|_|io::Error::other("current directory unavailable"))?.join(path)
        };
        if !path.is_absolute(){return Err(io::Error::other("launch path must resolve to an absolute local path"));}
        if !paths.contains(&path){
            if paths.len()>=1024{return Err(io::Error::other("at most 1024 distinct launch paths"));}
            paths.push(path);
        }
    }
    Ok(Action::Open(paths))
}
#[cfg(test)]
mod tests{
    use super::*;
    fn args(a:&[&str])->Vec<OsString>{a.iter().map(|s|OsString::from(*s)).collect()}
    #[test]fn help_and_version(){
        assert!(matches!(parse(args(&["--help"]),Err(io::Error::other("unused"))).unwrap(),Action::Help));
        assert!(matches!(parse(args(&["--version"]),std::env::current_dir()).unwrap(),Action::Version));
        assert!(parse(args(&["--help","file"]),std::env::current_dir()).is_err());
    }
    #[test]fn notification_activation_is_exact_and_never_stages_paths(){
        let Action::Open(paths)=parse(args(&["--notification-activate",NOTIFICATION_URI]),Err(io::Error::other("unused"))).unwrap()else{panic!("expected activation")};
        assert!(paths.is_empty());
        for invalid in ["sharecraft-notification://approve/","sharecraft-notification://open/?file=x","sharecraft-notification://open/#send","file:///secret","https://example.com/","sharecraft-notification://open/%2e%2e"]{
            assert!(parse(args(&["--notification-activate",invalid]),std::env::current_dir()).is_err());
        }
        assert!(parse(args(&["--notification-activate",NOTIFICATION_URI,"file"]),std::env::current_dir()).is_err());
        assert!(parse(args(&["--notification-activate"]),std::env::current_dir()).is_err());
        let Action::Open(paths)=parse(args(&["--portable-notification-activate",PORTABLE_NOTIFICATION_URI]),Err(io::Error::other("unused"))).unwrap()else{panic!("expected portable activation")};
        assert!(paths.is_empty());
        for pair in [("--portable-notification-activate",NOTIFICATION_URI),("--notification-activate",PORTABLE_NOTIFICATION_URI),("--portable-notification-activate","sharecraft-portable-notification://open/?file=x"),("--portable-notification-activate","sharecraft-portable-notification://open/#send")]{
            assert!(parse(args(&[pair.0,pair.1]),std::env::current_dir()).is_err());
        }
        assert!(parse(args(&["--portable-notification-activate",PORTABLE_NOTIFICATION_URI,"--","file"]),std::env::current_dir()).is_err());
    }
    #[test]fn local_paths_only_and_dedup(){
        let cwd=std::env::current_dir().unwrap();
        let Action::Open(paths)=parse(args(&["a file","a file","--","-name"]),Ok(cwd.clone())).unwrap()else{panic!("expected paths")};
        assert_eq!(paths,vec![cwd.join("a file"),cwd.join("-name")]);
        assert!(parse(args(&["--unknown"]),Ok(cwd.clone())).is_err());
        assert!(parse((0..1025).map(|n|OsString::from(format!("item-{n}"))),Ok(cwd)).is_err());
    }
}

//! First-run setup navigation and validation independent of the GUI.
use sharecraft::state::Settings;
use std::{io,path::PathBuf};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Step{Profile,Receive,Privacy,Identity}
impl Step{
    pub fn index(self)->usize{match self{Self::Profile=>1,Self::Receive=>2,Self::Privacy=>3,Self::Identity=>4}}
    pub fn label(self)->&'static str{match self{Self::Profile=>"Set up your device",Self::Receive=>"Where should files go?",Self::Privacy=>"Sharing preferences",Self::Identity=>"Protect your identity"}}
    pub fn previous(self)->Option<Self>{match self{Self::Profile=>None,Self::Receive=>Some(Self::Profile),Self::Privacy=>Some(Self::Receive),Self::Identity=>Some(Self::Privacy)}}
    pub fn next(self,settings:&Settings,name:&str)->io::Result<Self>{
        match self{
            Self::Profile=>{validate_profile(settings,name)?;Ok(Self::Receive)}
            Self::Receive=>{receive_path(settings)?;Ok(Self::Privacy)}
            Self::Privacy=>{validate_profile(settings,name)?;receive_path(settings)?;Ok(Self::Identity)}
            Self::Identity=>Ok(Self::Identity),
        }
    }
}
pub fn validate_profile(settings:&Settings,name:&str)->io::Result<()>{
    let mut draft=settings.clone();draft.device_name=name.trim().to_owned();draft.validate()
}
pub fn receive_path(settings:&Settings)->io::Result<PathBuf>{
    let path=settings.download_dir.as_ref().ok_or_else(||io::Error::other("Choose a private receive directory"))?;
    let path=std::fs::canonicalize(path)?;
    if !path.is_dir(){return Err(io::Error::other("Receive location is not a directory"));}
    Ok(path)
}
/// Probe before identity creation or config publication. No user-file modification.
pub fn writable_receive_path(settings:&Settings)->io::Result<PathBuf>{
    let path=receive_path(settings)?;
    tempfile::NamedTempFile::new_in(&path)?.close()?;
    Ok(path)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn setup_steps_gate_missing_name_and_folder(){
        let mut s=Settings::default();
        assert!(Step::Profile.next(&s," ").is_err());
        assert_eq!(Step::Profile.next(&s,"Laptop").unwrap(),Step::Receive);
        assert!(Step::Receive.next(&s,"Laptop").is_err());
        let dir=tempfile::tempdir().unwrap();s.download_dir=Some(dir.path().to_path_buf());
        assert_eq!(Step::Receive.next(&s,"Laptop").unwrap(),Step::Privacy);
        assert_eq!(Step::Privacy.next(&s,"Laptop").unwrap(),Step::Identity);
        assert_eq!(Step::Identity.previous(),Some(Step::Privacy));
        assert_eq!(writable_receive_path(&s).unwrap(),std::fs::canonicalize(dir.path()).unwrap());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),0);
    }
}

//! Opt-in, portable Windows result-notification cold activation.
//! Own only a dedicated per-user URL scheme; never modify UserChoice or HKLM.
use super::*;
pub(super) mod legacy;
use windows::{core::{PCWSTR,PWSTR},Win32::{
    System::Registry::{HKEY,HKEY_CURRENT_USER,HKEY_CLASSES_ROOT,KEY_READ,KEY_WRITE,REG_OPTION_NON_VOLATILE,
        REG_CREATED_NEW_KEY,REG_CREATE_KEY_DISPOSITION,REG_SZ,REG_VALUE_TYPE,REG_SAM_FLAGS,
        RegOpenKeyExW,RegCreateKeyExW,RegCloseKey,RegQueryInfoKeyW,RegQueryValueExW,
        RegSetValueExW,RegDeleteKeyW},
    UI::Shell::{AssocQueryStringW,ASSOCF_IS_PROTOCOL,ASSOCSTR_COMMAND,SHChangeNotify,SHCNE_ASSOCCHANGED,SHCNF_IDLIST},
}};
const SCHEME:&str="sharecraft-portable-notification";
const ROOT:&str=r"Software\Classes\sharecraft-portable-notification";
const MARKER:&str="ShareCraft managed portable notification activation v1";
const LABEL:&str="URL:ShareCraft notification";
const OWNER:&str="ShareCraftOwner";
const COMMAND_SUFFIX:&str="\" --portable-notification-activate \"%1\"";
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
fn command(exe:&Path)->io::Result<String>{
    let s=exe.to_str().ok_or_else(||invalid("notification activation requires a Unicode executable path"))?;
    if !exe.is_absolute()||s.contains('"')||s.contains('%')||s.chars().any(char::is_control)||s.len()>16000{
        return Err(invalid("unsupported notification activation executable path"));
    }
    Ok(format!("\"{s}{COMMAND_SUFFIX}"))
}
fn managed_command(value:&str)->bool{
    value.strip_prefix('"').and_then(|v|v.strip_suffix(COMMAND_SUFFIX))
        .is_some_and(|path|command(Path::new(path)).is_ok_and(|expected|expected==value))
}
struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){let _=unsafe{RegCloseKey(self.0)};}}
fn code(n:u32)->io::Result<()>{if n==0{Ok(())}else{Err(io::Error::from_raw_os_error(n as i32))}}
fn open(parent:HKEY,name:&str,access:REG_SAM_FLAGS)->io::Result<Option<Key>>{
    let name=wide(name);let mut key=HKEY::default();
    let result=unsafe{RegOpenKeyExW(parent,PCWSTR(name.as_ptr()),None,access,&mut key)}.0;
    if result==2||result==3{return Ok(None);}
    code(result)?;Ok(Some(Key(key)))
}
fn create(parent:HKEY,name:&str)->io::Result<(Key,bool)>{
    let name=wide(name);let mut key=HKEY::default();let mut disposition=REG_CREATE_KEY_DISPOSITION(0);
    let result=unsafe{RegCreateKeyExW(parent,PCWSTR(name.as_ptr()),None,PCWSTR::null(),
        REG_OPTION_NON_VOLATILE,KEY_READ|KEY_WRITE,None,&mut key,Some(&mut disposition))};
    code(result.0)?;Ok((Key(key),disposition==REG_CREATED_NEW_KEY))
}
fn counts(key:&Key)->io::Result<(u32,u32)>{
    let(mut children,mut values)=(0,0);
    code(unsafe{RegQueryInfoKeyW(key.0,None,None,None,Some(&mut children),None,None,Some(&mut values),
        None,None,None,None)}.0)?;
    Ok((children,values))
}
fn value(key:&Key,name:&str)->io::Result<Option<String>>{
    let name=wide(name);let mut kind=REG_VALUE_TYPE(0);let mut size=0u32;
    let result=unsafe{RegQueryValueExW(key.0,PCWSTR(name.as_ptr()),None,Some(&mut kind),None,Some(&mut size))}.0;
    if result==2{return Ok(None);}code(result)?;
    if kind!=REG_SZ||size<2||size>65536||size%2!=0{return Err(invalid("unexpected protocol registry value"));}
    let mut bytes=vec![0u8;size as usize];
    code(unsafe{RegQueryValueExW(key.0,PCWSTR(name.as_ptr()),None,Some(&mut kind),Some(bytes.as_mut_ptr()),Some(&mut size))}.0)?;
    if kind!=REG_SZ||size as usize!=bytes.len(){return Err(invalid("changed registry value"));}
    let mut units=bytes.chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]])).collect::<Vec<_>>();
    if units.pop()!=Some(0)||units.contains(&0){return Err(invalid("invalid protocol registry string"));}
    String::from_utf16(&units).map(Some).map_err(io::Error::other)
}
fn set(key:&Key,name:&str,value:&str)->io::Result<()>{
    let name=wide(name);
    let data=wide(value).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    code(unsafe{RegSetValueExW(key.0,PCWSTR(name.as_ptr()),None,REG_SZ,Some(&data))}.0)
}
// Verify every existing key/value in the owned subtree by name and count.
// A partially created owned entry can be repaired; unknown contents conflict.
fn owned(root:&Key)->io::Result<Option<(bool,Option<String>)>>{
    if value(root,OWNER)?.as_deref()!=Some(MARKER){return Ok(None);}
    let label=value(root,"")?;let protocol=value(root,"URL Protocol")?;
    if label.as_deref().is_some_and(|v|v!=LABEL)||protocol.as_deref().is_some_and(|v|!v.is_empty()){
        return Ok(None);
    }
    let shell=open(root.0,"shell",KEY_READ)?;
    if counts(root)?!=((shell.is_some() as u32),1+(label.is_some() as u32)+(protocol.is_some() as u32)){return Ok(None);}
    let mut complete=label.is_some()&&protocol.is_some();let mut old=None;
    if let Some(shell)=shell{
        let verb=open(shell.0,"open",KEY_READ)?;
        if counts(&shell)?!=((verb.is_some() as u32),0){return Ok(None);}
        if let Some(verb)=verb{
            let cmd=open(verb.0,"command",KEY_READ)?;
            if counts(&verb)?!=((cmd.is_some() as u32),0){return Ok(None);}
            if let Some(cmd)=cmd{
                old=value(&cmd,"")?;
                if counts(&cmd)?!=(0,(old.is_some() as u32))||old.as_deref().is_some_and(|v|!managed_command(v)){return Ok(None);}
            }
        }
    }
    complete&=old.is_some();
    Ok(Some((complete,old)))
}
fn effective(expected:&str)->bool{
    let scheme=wide(SCHEME);let verb=wide("open");let mut buffer=vec![0u16;32768];let mut len=buffer.len() as u32;
    let result=unsafe{AssocQueryStringW(ASSOCF_IS_PROTOCOL,ASSOCSTR_COMMAND,PCWSTR(scheme.as_ptr()),
        PCWSTR(verb.as_ptr()),Some(PWSTR(buffer.as_mut_ptr())),&mut len)};
    if result.0!=0||len==0||len as usize>buffer.len(){return false;}
    let Some(end)=buffer.iter().position(|&v|v==0)else{return false;};
    String::from_utf16(&buffer[..end]).is_ok_and(|command|command==expected)
}
pub(super) fn inspect(exe:&Path)->io::Result<State>{
    let expected=command(exe)?;
    let Some(root)=open(HKEY_CURRENT_USER,ROOT,KEY_READ)?else{
        return Ok(if open(HKEY_CLASSES_ROOT,SCHEME,KEY_READ)?.is_some(){State::Conflict}else{State::Disabled});
    };
    let Some((complete,old))=owned(&root)?else{return Ok(State::Conflict);};
    if !complete||old.as_deref()!=Some(expected.as_str()){return Ok(State::Repair);}
    Ok(if effective(&expected){State::Enabled}else{State::AssociationPending})
}
pub(super) fn apply(exe:&Path,change:Change)->io::Result<()>{
    let expected=command(exe)?;
    if change==Change::Enable{
        if inspect(exe)?==State::Conflict{return Err(io::Error::new(io::ErrorKind::AlreadyExists,"unmanaged URL protocol association"));}
        let (root,created)=create(HKEY_CURRENT_USER,ROOT)?;
        if created{set(&root,OWNER,MARKER)?;}
        else if owned(&root)?.is_none(){return Err(invalid("protocol association changed"));}
        set(&root,"",LABEL)?;set(&root,"URL Protocol","")?;
        let (shell,_)=create(root.0,"shell")?;let (verb,_)=create(shell.0,"open")?;
        let (cmd,_)=create(verb.0,"command")?;set(&cmd,"",&expected)?;
        unsafe{SHChangeNotify(SHCNE_ASSOCCHANGED,SHCNF_IDLIST,None,None);}
        return Ok(());
    }
    let Some(root)=open(HKEY_CURRENT_USER,ROOT,KEY_READ|KEY_WRITE)?else{return Ok(());};
    if owned(&root)?.is_none(){return Err(invalid("unmanaged URL protocol association"));}
    // Delete only known leaf keys, never recurse through other registry data.
    for leaf in [r"shell\open\command",r"shell\open","shell"]{
        let leaf=wide(leaf);let result=unsafe{RegDeleteKeyW(root.0,PCWSTR(leaf.as_ptr()))}.0;
        if result!=2&&result!=3{code(result)?;}
    }
    drop(root);
    let path=wide(ROOT);code(unsafe{RegDeleteKeyW(HKEY_CURRENT_USER,PCWSTR(path.as_ptr()))}.0)?;
    unsafe{SHChangeNotify(SHCNE_ASSOCCHANGED,SHCNF_IDLIST,None,None);}
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn protocol_command_is_exact_and_never_invokes_shell(){
        let path=Path::new(r"C:\Program Files\ShareCraft\sharecraft-desktop.exe");
        let cmd=command(path).unwrap();assert!(managed_command(&cmd));
        assert_eq!(cmd,r#""C:\Program Files\ShareCraft\sharecraft-desktop.exe" --portable-notification-activate "%1""#);
        assert!(!managed_command(&format!("{cmd} --send")));
        assert!(!managed_command(r#"cmd.exe /c something"#));
        assert!(command(Path::new(r"C:\%1\app.exe")).is_err());
        assert!(command(Path::new(r"relative.exe")).is_err());
    }
}

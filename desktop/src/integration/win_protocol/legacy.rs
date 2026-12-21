//! Portable Explorer verb. Only modify the exact per-user verb we created.
use super::*;

const VERB: &str = r"AllFilesystemObjects\shell\ShareCraft.Send";
const MARK: &str = "ShareCraft classic file sharing v1";
const TITLE: &str = "Send with ShareCraft";
const ARGS: &str = r#"" -- "%1""#;

fn invocation(exe: &Path) -> io::Result<String> {
    // Apply the same path restrictions as the notification command.
    command(exe)?;
    Ok(format!(r#""{}{ARGS}"#, exe.display()))
}

fn state(parent: HKEY, path: &str, expected: &str) -> io::Result<State> {
    let Some(root) = open(parent, path, KEY_READ)? else {
        return Ok(State::Disabled);
    };
    if value(&root, OWNER)?.as_deref() != Some(MARK) {
        return Ok(State::Conflict);
    }
    let mut count = 1;
    let mut complete = true;
    for (key, want) in [("", TITLE), ("MultiSelectModel", "Single")] {
        match value(&root, key)? {
            Some(v) if v == want => count += 1,
            Some(_) => return Ok(State::Conflict),
            None => complete = false,
        }
    }
    let child = open(root.0, "command", KEY_READ)?;
    if counts(&root)? != (child.is_some() as u32, count) {
        return Ok(State::Conflict);
    }
    let Some(child) = child else {
        return Ok(State::Repair);
    };
    let current = value(&child, "")?;
    if counts(&child)? != (0, current.is_some() as u32) {
        return Ok(State::Conflict);
    }
    let Some(current) = current else {
        return Ok(State::Repair);
    };
    if !current
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix(ARGS))
        .is_some_and(|p| invocation(Path::new(p)).is_ok_and(|v| v == current))
    {
        return Ok(State::Conflict);
    }
    Ok(if complete && current == expected {
        State::Enabled
    } else {
        State::Repair
    })
}

fn path() -> String {
    format!(r"Software\Classes\{VERB}")
}
pub(crate) fn inspect(exe: &Path) -> io::Result<State> {
    let result = state(HKEY_CURRENT_USER, &path(), &invocation(exe)?)?;
    if result == State::Disabled && open(HKEY_CLASSES_ROOT, VERB, KEY_READ)?.is_some() {
        return Ok(State::Conflict);
    }
    Ok(result)
}

fn change_at(parent: HKEY, path: &str, expected: &str, change: Change) -> io::Result<()> {
    match state(parent, path, expected)? {
        State::Conflict => return Err(invalid("unmanaged Explorer verb")),
        State::Disabled if change == Change::Disable => return Ok(()),
        _ => {}
    }
    if change == Change::Enable {
        let (root, new) = create(parent, path)?;
        if new {
            set(&root, OWNER, MARK)?
        } else if !matches!(
            state(parent, path, expected)?,
            State::Enabled | State::Repair
        ) {
            return Err(invalid("Explorer verb changed"));
        }
        set(&root, "MultiSelectModel", "Single")?;
        let (cmd, _) = create(root.0, "command")?;
        set(&cmd, "", expected)?;
        set(&root, "", TITLE)
    } else {
        let leaf = wide(&format!(r"{path}\command"));
        let result = unsafe { RegDeleteKeyW(parent, PCWSTR(leaf.as_ptr())) }.0;
        if result != 2 && result != 3 {
            code(result)?
        }
        let key = wide(path);
        code(unsafe { RegDeleteKeyW(parent, PCWSTR(key.as_ptr())) }.0)
    }
}

pub(crate) fn apply(exe: &Path, change: Change) -> io::Result<()> {
    if inspect(exe)? == State::Conflict {
        return Err(invalid("unmanaged Explorer verb"));
    }
    change_at(HKEY_CURRENT_USER, &path(), &invocation(exe)?, change)?;
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_classic_verb_lifecycle() -> io::Result<()> {
        let key = format!(r"Software\ShareCraftTest-{}", std::process::id());
        let hive = HKEY_CURRENT_USER;
        let first = invocation(Path::new(r"C:\Test Folder\app.exe"))?;
        assert_eq!(first, r#""C:\Test Folder\app.exe" -- "%1""#);
        let moved = invocation(Path::new(r"D:\Other\app.exe"))?;
        assert_eq!(state(hive, &key, &first)?, State::Disabled);
        change_at(hive, &key, &first, Change::Enable)?;
        assert_eq!(state(hive, &key, &moved)?, State::Repair);
        change_at(hive, &key, &moved, Change::Enable)?;
        assert_eq!(state(hive, &key, &moved)?, State::Enabled);
        let cmd = open(hive, &format!(r"{key}\command"), KEY_WRITE)?.unwrap();
        set(&cmd, "", "unrelated")?;
        assert!(change_at(hive, &key, &moved, Change::Disable).is_err());
        assert!(change_at(hive, &key, &moved, Change::Enable).is_err());
        set(&cmd, "", &moved)?;
        drop(cmd);
        change_at(hive, &key, &moved, Change::Disable)?;
        assert_eq!(state(hive, &key, &moved)?, State::Disabled);
        Ok(())
    }
}

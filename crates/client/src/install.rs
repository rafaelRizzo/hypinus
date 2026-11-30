//! The release `.exe` installs itself for the current user on first run, so the
//! download can be deleted. Running a newer download updates the installed copy.
//! Only builds made by the release workflow do it.

use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use crate::update::{VERSION, newer};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The Start menu shortcut is restored on every install or update, the desktop
/// one only on the first install: whoever deletes it does not want it back.
const SHORTCUTS: &str = "\
$shell = New-Object -ComObject WScript.Shell
$folders = @('Programs')
if ($env:HYPINUS_DESKTOP) { $folders += 'Desktop' }
foreach ($folder in $folders) {
    $link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath($folder)) 'Hypinus.lnk'))
    $link.TargetPath = $env:HYPINUS_EXE
    $link.Save()
}";

/// True when the installed copy was started and this process must quit.
/// Any failure keeps the app running from where it is.
pub fn hand_over() -> bool {
    let (Some(version), Ok(current), Some(local)) =
        (VERSION, env::current_exe(), env::var_os("LOCALAPPDATA"))
    else {
        return false;
    };
    let folder = Path::new(&local).join("Programs").join("Hypinus");
    let target = folder.join("Hypinus.exe");
    if current == target {
        // Left behind by an update made while the app was open.
        let _ = fs::remove_file(target.with_extension("old"));
        return false;
    }
    let stamp = folder.join("version");
    let installed = fs::read_to_string(&stamp).unwrap_or_default();
    // An old download left around must not downgrade the installed app.
    if !(target.exists() && newer(&installed, version)) {
        let first = !target.exists();
        if let Err(error) = replace(&current, &target).and_then(|()| fs::write(&stamp, version)) {
            eprintln!("instalação: {error}");
            return false;
        }
        let shortcuts = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", SHORTCUTS])
            .env("HYPINUS_EXE", &target)
            .env("HYPINUS_DESKTOP", if first { "1" } else { "" })
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if !shortcuts.is_ok_and(|status| status.success()) {
            eprintln!("instalação: atalhos não criados");
        }
    }
    Command::new(target).spawn().is_ok()
}

/// Windows refuses to overwrite a running `.exe` but lets it be renamed.
fn replace(source: &Path, target: &Path) -> io::Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let old = target.with_extension("old");
    let _ = fs::remove_file(&old);
    let existed = target.exists();
    if existed {
        fs::rename(target, &old)?;
    }
    if let Err(error) = fs::copy(source, target) {
        if existed {
            fs::rename(&old, target)?;
        }
        return Err(error);
    }
    // The copy keeps the "downloaded from the internet" mark, which would make
    // every launch from the shortcut ask again about a file already allowed.
    let _ = fs::remove_file(mark(target));
    Ok(())
}

fn mark(file: &Path) -> PathBuf {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    stream.into()
}

#[cfg(test)]
mod tests {
    use super::{fs, mark, replace};

    #[test]
    fn replaces_and_restores_on_failure() {
        let folder = std::env::temp_dir().join(format!("hypinus-install-{}", std::process::id()));
        let (source, target) = (
            folder.join("new.exe"),
            folder.join("app").join("Hypinus.exe"),
        );
        fs::create_dir_all(&folder).unwrap();
        fs::write(&source, "1").unwrap();
        replace(&source, &target).unwrap();
        fs::write(&source, "2").unwrap();
        fs::write(mark(&source), "[ZoneTransfer]\r\nZoneId=3").unwrap();
        replace(&source, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "2");
        assert!(!mark(&target).exists());
        assert!(replace(&folder.join("missing"), &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "2");
        fs::remove_dir_all(folder).unwrap();
    }
}

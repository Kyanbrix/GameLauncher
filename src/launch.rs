//! Starts games: directly on Windows, through Wine everywhere else.

use std::{fmt, io, path::Path};

#[derive(Debug)]
pub enum LaunchError {
    ExeMissing,
    #[cfg(not(windows))]
    WineMissing,
    Other(io::Error),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExeMissing => write!(f, "its .exe file is missing. Was it moved or uninstalled?"),
            #[cfg(not(windows))]
            Self::WineMissing => {
                write!(f, "Wine was not found. Install Wine to run Windows apps.")
            }
            Self::Other(error) => write!(f, "{error}"),
        }
    }
}

/// Returns once the game has been started, without waiting for it to end.
pub fn launch(exe: &Path) -> Result<(), LaunchError> {
    if !exe.is_file() {
        return Err(LaunchError::ExeMissing);
    }
    #[cfg(windows)]
    return shell_execute(exe).map_err(LaunchError::Other);
    #[cfg(not(windows))]
    return launch_with("wine", exe);
}

#[cfg(not(windows))]
fn launch_with(wine: &str, exe: &Path) -> Result<(), LaunchError> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        thread,
    };

    let mut command = Command::new(wine);
    command
        .arg(exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own process group, so that the game outlives the launcher.
        .process_group(0);
    if let Some(folder) = exe.parent() {
        // Many games look for their data files in the current folder.
        command.current_dir(folder);
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => LaunchError::WineMissing,
        _ => LaunchError::Other(error),
    })?;
    // A finished process stays around as a zombie until someone waits for it.
    thread::spawn(move || child.wait());
    Ok(())
}

/// `std::process::Command` cannot start games that ask for administrator
/// rights; the shell shows the usual Windows prompt for them.
#[cfg(windows)]
fn shell_execute(exe: &Path) -> io::Result<()> {
    use std::{ffi::OsStr, iter::once, os::windows::ffi::OsStrExt, ptr::null};

    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let wide = |text: &OsStr| -> Vec<u16> { text.encode_wide().chain(once(0)).collect() };
    let file = wide(exe.as_os_str());
    let folder = exe.parent().map(|folder| wide(folder.as_os_str()));

    // SAFETY: every pointer is null or a NUL-terminated string that outlives the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            null(),
            file.as_ptr(),
            null(),
            folder.as_ref().map_or(null(), |folder| folder.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_exe_is_reported() {
        let error = launch(Path::new("/nowhere/doom.exe")).unwrap_err();
        assert!(matches!(error, LaunchError::ExeMissing), "{error:?}");
    }

    #[cfg(not(windows))]
    mod wine {
        use std::{
            fs,
            thread::sleep,
            time::{Duration, Instant},
        };

        use tempfile::tempdir;

        use super::*;

        #[test]
        fn missing_wine_is_reported() {
            let dir = tempdir().unwrap();
            let exe = dir.path().join("doom.exe");
            fs::write(&exe, "").unwrap();
            let error = launch_with("no-such-wine", &exe).unwrap_err();
            assert!(matches!(error, LaunchError::WineMissing), "{error:?}");
            assert!(error.to_string().contains("Install Wine"), "{error}");
        }

        /// `sh` stands in for Wine: like Wine, it is given the file to run.
        #[test]
        fn the_game_runs_in_its_own_folder() {
            let dir = tempdir().unwrap();
            let folder = dir.path().canonicalize().unwrap().join("My Game");
            fs::create_dir(&folder).unwrap();
            let exe = folder.join("doom.exe");
            fs::write(&exe, "echo \"$0|$PWD\" > part && mv part result").unwrap();

            launch_with("sh", &exe).unwrap();

            let result = folder.join("result");
            let deadline = Instant::now() + Duration::from_secs(10);
            while !result.exists() && Instant::now() < deadline {
                sleep(Duration::from_millis(10));
            }
            let expected = format!("{}|{}\n", exe.display(), folder.display());
            assert_eq!(fs::read_to_string(result).unwrap(), expected);
        }
    }
}

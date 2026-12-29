//! Notices which Windows programs are running.
//!
//! It looks at the system's processes instead of only the ones the launcher
//! started. That way it also knows about apps that were already running, and
//! about those that Wine detaches from the launcher.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use eframe::egui;
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::{playtime, updates};

const INTERVAL: Duration = Duration::from_secs(2);
/// How often to try to stop a program, and how long to wait after each time.
const STOP_ATTEMPTS: usize = 10;
const STOP_PAUSE: Duration = Duration::from_millis(300);
pub const HEARTBEAT: Duration = Duration::from_secs(60);

/// The identities of all running Windows programs, and when they started.
pub type Programs = HashMap<String, u64>;

/// The programs that were running at a moment.
pub struct Observation {
    pub time: u64,
    pub programs: Programs,
}

/// Two paths to the same `.exe` have the same identity, and so do all versions of
/// an app that updates itself.
pub fn identity(exe: &Path) -> String {
    let exe = exe.canonicalize().unwrap_or_else(|_| exe.to_owned());
    let exe = updates::family(&exe).unwrap_or(exe);
    // Windows ignores case, and Wine reports paths the way they were typed.
    exe.to_string_lossy().to_lowercase()
}

/// Reports the running programs now, each time they change, and at least every
/// `HEARTBEAT` while there are any.
pub fn watch(ctx: &egui::Context) -> Receiver<Observation> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        // Without access to the processes, apps just never show as running.
        let Ok(mut system) = System::new() else {
            return;
        };
        let mut previous = Programs::new();
        let mut reported = Instant::now();
        loop {
            let time = playtime::now();
            let mut current = Programs::new();
            for (_, path, start) in programs(&mut system) {
                // An app that is open twice has been running since the first start.
                let earliest = current.entry(path).or_insert(start);
                *earliest = start.min(*earliest);
            }
            let is_due = !current.is_empty() && reported.elapsed() >= HEARTBEAT;
            if current != previous || is_due {
                previous.clone_from(&current);
                reported = Instant::now();
                let programs = current;
                if sender.send(Observation { time, programs }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            thread::sleep(INTERVAL);
        }
    });
    receiver
}

/// Forces all processes of a program to quit. The receiver gets whether they are gone.
pub fn stop(ctx: &egui::Context, identity: String) -> Receiver<bool> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        // Sending only fails when the launcher is already closing.
        let _ = sender.send(kill_all(&identity));
        ctx.request_repaint();
    });
    receiver
}

/// Looks again after each attempt, because processes take a moment to end and
/// some apps start a new one when another is gone.
fn kill_all(identity: &str) -> bool {
    let Ok(mut system) = System::new() else {
        return false;
    };
    for _ in 0..STOP_ATTEMPTS {
        let mut found = programs(&mut system);
        found.retain(|(_, path, _)| path == identity);
        if found.is_empty() {
            return true;
        }
        for (pid, ..) in found {
            if let Some(process) = system.process(pid) {
                process.kill();
            }
        }
        thread::sleep(STOP_PAUSE);
    }
    false
}

/// The running Windows programs, and when each started.
fn programs(system: &mut System) -> Vec<(Pid, String, u64)> {
    let details = ProcessRefreshKind::nothing().without_tasks();
    #[cfg(windows)]
    let details = details.with_exe(UpdateKind::OnlyIfNotSet);
    // Wine changes the command of a process while it starts up.
    #[cfg(not(windows))]
    let details = details.with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, details);
    let processes = system.processes().iter();
    processes
        .filter_map(|(pid, process)| {
            let start = match process.start_time() {
                // Unknown, for example for lack of permission.
                0 => playtime::now(),
                start => start,
            };
            Some((*pid, identity(&program(process)?), start))
        })
        .collect()
}

#[cfg(windows)]
fn program(process: &Process) -> Option<PathBuf> {
    process.exe().map(Path::to_owned)
}

/// The process itself is Wine, but its command names the Windows program.
#[cfg(not(windows))]
fn program(process: &Process) -> Option<PathBuf> {
    let wine_folder = match std::env::var_os("WINEPREFIX") {
        Some(folder) => PathBuf::from(folder),
        None => directories::BaseDirs::new()?.home_dir().join(".wine"),
    };
    program_path(process.cmd().first()?.to_str()?, &wine_folder)
}

/// Wine uses both `/games/doom.exe` and `C:\doom.exe`, whose drives are links
/// in its `dosdevices` folder.
#[cfg(not(windows))]
fn program_path(argument: &str, wine_folder: &Path) -> Option<PathBuf> {
    if !argument.to_lowercase().ends_with(".exe") {
        return None;
    }
    if argument.starts_with('/') {
        return Some(argument.into());
    }
    let (drive, path) = argument.split_once(":\\")?;
    if drive.len() != 1 || !drive.is_ascii() {
        return None;
    }
    let drive = format!("dosdevices/{}:", drive.to_lowercase());
    // Resolving the drive on its own works even if the rest has the wrong case.
    let mut resolved = wine_folder.join(drive).canonicalize().ok()?;
    resolved.extend(path.split('\\'));
    Some(resolved)
}

#[cfg(all(test, not(windows)))]
mod tests {
    use std::{
        fs,
        os::unix::fs::symlink,
        thread::sleep,
        time::{Duration, Instant},
    };

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn windows_paths_are_found_through_wines_drives() {
        let dir = tempdir().unwrap();
        let wine = dir.path().canonicalize().unwrap();
        fs::create_dir_all(wine.join("dosdevices")).unwrap();
        fs::create_dir_all(wine.join("drive_c/My Games")).unwrap();
        symlink("../drive_c", wine.join("dosdevices/c:")).unwrap();
        let exe = wine.join("drive_c/My Games/Doom.exe");
        fs::write(&exe, "").unwrap();

        let path = program_path(r"C:\My Games\Doom.exe", &wine).unwrap();
        assert_eq!(identity(&path), identity(&exe));
        // Windows programs do not care about upper and lower case.
        let path = program_path(r"c:\my games\DOOM.EXE", &wine).unwrap();
        assert_eq!(identity(&path), identity(&exe));
    }

    #[test]
    fn linux_paths_are_used_as_they_are() {
        let wine = Path::new("/home/me/.wine");
        let path = program_path("/games/doom.exe", wine);
        assert_eq!(path, Some("/games/doom.exe".into()));
    }

    #[test]
    fn other_programs_are_ignored() {
        let wine = Path::new("/home/me/.wine");
        for argument in ["", "/usr/bin/bash", "bash", "doom.exe", "é:\\x.exe", "C:"] {
            assert_eq!(program_path(argument, wine), None, "{argument}");
        }
    }

    #[test]
    #[ignore = "starts Wine's bundled Minesweeper"]
    fn notices_a_real_game_starting_and_ending() {
        for arch in ["i386-windows", "x86_64-windows"] {
            // A copy, so that no other running program has the same path.
            let dir = tempdir().unwrap();
            let exe = dir.path().join("My Game.exe");
            fs::copy(
                format!("/opt/wine-stable/lib/wine/{arch}/winemine.exe"),
                &exe,
            )
            .unwrap();
            let mut system = System::new().unwrap();
            let mut find = |should_run: bool| {
                let deadline = Instant::now() + Duration::from_secs(20);
                loop {
                    let found = programs(&mut system);
                    let ours = found.iter().find(|(_, path, _)| *path == identity(&exe));
                    if ours.is_some() == should_run {
                        return ours.map(|(pid, _, start)| (*pid, *start));
                    }
                    assert!(Instant::now() < deadline, "{arch}: running != {should_run}");
                    sleep(Duration::from_millis(200));
                }
            };
            assert_eq!(find(false), None);
            crate::launch::launch(&exe).unwrap();
            let (pid, start) = find(true).unwrap();
            assert!(playtime::now().abs_diff(start) < 20, "{start}");
            assert!(System::new_all().unwrap().process(pid).is_some());
            assert!(kill_all(&identity(&exe)));
            find(false);
        }
    }
}

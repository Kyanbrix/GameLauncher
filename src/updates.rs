//! Finds apps again after they updated themselves.
//!
//! Some apps, such as Roblox, put every version in a folder of its own:
//! `Versions\version-52ce6b53b208434f\RobloxPlayerBeta.exe`. After an update,
//! the old folder is out of date, and sooner or later it is gone.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The path without its version, or `None` if it has none. It is the same for
/// all versions of an app, even for deleted ones.
pub fn family(exe: &Path) -> Option<PathBuf> {
    let location = Location::of(exe)?;
    let versions = location.versions;
    let versions = versions.canonicalize().unwrap_or(versions.to_owned());
    let any_version = format!("{}*", location.scheme.prefix());
    Some(versions.join(any_version).join(location.exe))
}

/// The newest installed version of the same app, which can be the given one.
pub fn newest(exe: &Path) -> Option<PathBuf> {
    let location = Location::of(exe)?;
    let folders = fs::read_dir(location.versions).ok()?.flatten();
    let versions = folders.filter_map(|folder| {
        let (scheme, number) = parse(folder.file_name().to_str()?)?;
        let candidate = folder.path().join(location.exe);
        let is_other_app = scheme != location.scheme || !candidate.is_file();
        // The time of the last change is no help: old versions can still change.
        let details = folder.metadata().ok()?;
        let installed = details.created().or(details.modified());
        let installed = installed.unwrap_or(SystemTime::UNIX_EPOCH);
        // If in doubt, everything stays as it is.
        let is_given = candidate == exe;
        (!is_other_app).then_some(((number, installed, is_given), candidate))
    });
    let (_, newest) = versions.max_by(|(a, _), (b, _)| a.cmp(b))?;
    Some(newest)
}

/// How an updater names the folders of its versions. Folders that people name
/// themselves are left out, because they may want to keep several versions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scheme {
    /// Roblox: `version-52ce6b53b208434f`. These have no order.
    Hash,
    /// Squirrel, which for example Discord uses: `app-1.0.9`.
    Number,
}

impl Scheme {
    fn prefix(self) -> &'static str {
        match self {
            Self::Hash => "version-",
            Self::Number => "app-",
        }
    }
}

/// The parts of a path like `versions/app-1.0.9/exe`.
struct Location<'a> {
    versions: &'a Path,
    scheme: Scheme,
    exe: &'a Path,
}

impl<'a> Location<'a> {
    fn of(exe: &'a Path) -> Option<Self> {
        exe.ancestors().skip(1).find_map(|folder| {
            let (scheme, _) = parse(folder.file_name()?.to_str()?)?;
            Some(Self {
                versions: folder.parent()?,
                scheme,
                exe: exe.strip_prefix(folder).ok()?,
            })
        })
    }
}

/// The number is empty for versions without an order.
fn parse(folder: &str) -> Option<(Scheme, Vec<u64>)> {
    let folder = folder.to_lowercase();
    if let Some(hash) = folder.strip_prefix(Scheme::Hash.prefix()) {
        let is_hash = hash.len() >= 8 && hash.chars().all(|c| c.is_ascii_hexdigit());
        return is_hash.then_some((Scheme::Hash, Vec::new()));
    }
    let number = folder.strip_prefix(Scheme::Number.prefix())?;
    let number: Result<Vec<u64>, _> = number.split('.').map(str::parse).collect();
    Some((Scheme::Number, number.ok()?))
}

#[cfg(test)]
mod tests {
    use std::{fs, thread::sleep, time::Duration};

    use tempfile::{TempDir, tempdir};

    use super::*;

    /// Installs these versions one after another.
    fn install(versions: &[&str], exe: &str) -> (TempDir, Vec<PathBuf>) {
        let dir = tempdir().unwrap();
        let install = |version: &&str| {
            // Long enough for a different creation time.
            sleep(Duration::from_millis(30));
            let exe = dir.path().join(version).join(exe);
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(&exe, "").unwrap();
            exe
        };
        let paths = versions.iter().map(install).collect();
        (dir, paths)
    }

    const ROBLOX: [&str; 3] = [
        "version-f00000000000000f",
        "version-0123456789abcdef",
        "version-52ce6b53b208434f",
    ];

    #[test]
    fn the_latest_installation_is_the_newest() {
        let (_dir, exes) = install(&ROBLOX, "RobloxPlayerBeta.exe");
        for exe in &exes {
            assert_eq!(newest(exe).as_ref(), Some(&exes[2]));
        }
    }

    #[test]
    fn a_deleted_version_leads_to_the_newest() {
        let (_dir, exes) = install(&ROBLOX, "RobloxPlayerBeta.exe");
        fs::remove_dir_all(exes[0].parent().unwrap()).unwrap();
        assert_eq!(newest(&exes[0]).as_ref(), Some(&exes[2]));
    }

    /// Adding a file to an old version must not make it the newest.
    #[test]
    fn changes_in_an_old_folder_do_not_matter() {
        let (_dir, exes) = install(&ROBLOX, "RobloxPlayerBeta.exe");
        sleep(Duration::from_millis(30));
        fs::write(exes[0].with_file_name("log.txt"), "").unwrap();
        assert_eq!(newest(&exes[0]).as_ref(), Some(&exes[2]));
    }

    /// Roblox Studio, for example, is installed right next to the player.
    #[test]
    fn folders_without_the_same_exe_are_ignored() {
        let (dir, exes) = install(&ROBLOX[..2], "RobloxPlayerBeta.exe");
        sleep(Duration::from_millis(30));
        let studio = dir.path().join(ROBLOX[2]);
        fs::create_dir(&studio).unwrap();
        fs::write(studio.join("RobloxStudioBeta.exe"), "").unwrap();
        assert_eq!(newest(&exes[0]).as_ref(), Some(&exes[1]));
    }

    #[test]
    fn numbered_versions_are_compared_as_numbers() {
        let versions = ["app-1.0.10", "app-1.0.9", "app-0.9.200"];
        let (_dir, exes) = install(&versions, "bin/Discord.exe");
        assert_eq!(newest(&exes[1]).as_ref(), Some(&exes[0]));
        assert_eq!(newest(&exes[0]).as_ref(), Some(&exes[0]));
    }

    #[test]
    fn other_folders_are_left_alone() {
        let folders = [
            "Doom 1",
            "Doom 2",
            "version-final",
            "app-data",
            "1.0",
            "2.0",
        ];
        let (_dir, exes) = install(&folders, "game.exe");
        for exe in &exes {
            assert_eq!(newest(exe), None, "{}", exe.display());
            assert_eq!(family(exe), None, "{}", exe.display());
        }
    }

    #[test]
    fn nothing_is_found_when_the_app_was_uninstalled() {
        let exe = Path::new("/nowhere/version-52ce6b53b208434f/RobloxPlayerBeta.exe");
        assert_eq!(newest(exe), None);
    }

    #[test]
    fn all_versions_belong_to_one_family() {
        let (dir, exes) = install(&ROBLOX, "RobloxPlayerBeta.exe");
        let roblox = family(&exes[0]);
        assert!(roblox.is_some());
        assert_eq!(family(&exes[1]), roblox);
        fs::remove_dir_all(exes[1].parent().unwrap()).unwrap();
        assert_eq!(family(&exes[1]), roblox);

        assert_ne!(
            family(&exes[0].with_file_name("RobloxStudioBeta.exe")),
            roblox
        );
        let other = dir.path().join("other").join(ROBLOX[0]);
        assert_ne!(family(&other.join("RobloxPlayerBeta.exe")), roblox);
    }
}

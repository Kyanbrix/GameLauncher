//! Reads a game's name and icon out of its `.exe` file.

use std::{io::Cursor, path::Path};

use image::{ImageFormat, RgbaImage};
use pelite::{FileMap, PeFile, resources::Resources};

pub struct ExeInfo {
    pub name: String,
    pub icon: Option<RgbaImage>,
}

/// Never fails: whatever cannot be read falls back to the file name and no icon.
pub fn read(path: &Path) -> ExeInfo {
    // Mapping the file avoids loading all of it; some games are one huge `.exe`.
    let map = FileMap::open(path).ok();
    let resources = map
        .as_ref()
        .and_then(|map| PeFile::from_bytes(map).ok()?.resources().ok());

    ExeInfo {
        name: choose_name(
            resources.and_then(|r| version_string(r, "ProductName")),
            resources.and_then(|r| version_string(r, "FileDescription")),
            path,
        ),
        icon: resources.and_then(icon),
    }
}

fn choose_name(product: Option<String>, description: Option<String>, path: &Path) -> String {
    [product, description]
        .into_iter()
        .flatten()
        .map(|name| {
            name.trim_matches(|c: char| c.is_whitespace() || c == '\0')
                .to_owned()
        })
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| {
            let stem = path.file_stem().unwrap_or(path.as_os_str());
            stem.to_string_lossy().into_owned()
        })
}

fn version_string(resources: Resources<'_>, key: &str) -> Option<String> {
    let info = resources.version_info().ok()?;
    // Some programs declare a language they have no text for, so also try the
    // languages that are really there.
    let mut present: Vec<_> = info.file_info().strings.into_keys().collect();
    present.sort_by_key(|language| (language.lang_id, language.charset_id));
    info.translation()
        .iter()
        .copied()
        .chain(present)
        .find_map(|language| info.value(language, key))
}

/// The first icon group is the one Windows shows for the file.
fn icon(resources: Resources<'_>) -> Option<RgbaImage> {
    let (_, group) = resources.icons().next()?.ok()?;
    let mut ico = Vec::new();
    group.write(&mut ico).ok()?;
    // The decoder picks the best image in the group.
    let image = image::load(Cursor::new(ico), ImageFormat::Ico).ok()?;
    Some(image.into_rgba8())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    fn choose(product: Option<&str>, description: Option<&str>) -> String {
        choose_name(
            product.map(Into::into),
            description.map(Into::into),
            Path::new("/games/doom.exe"),
        )
    }

    #[test]
    fn product_name_comes_first() {
        assert_eq!(choose(Some(" Doom\0"), Some("Launcher")), "Doom");
    }

    #[test]
    fn description_replaces_a_blank_product_name() {
        assert_eq!(choose(Some("  "), Some("Doom Launcher")), "Doom Launcher");
    }

    #[test]
    fn file_name_is_the_last_resort() {
        assert_eq!(choose(None, Some("")), "doom");
    }

    #[test]
    fn files_that_are_not_programs_still_get_a_name() {
        let dir = tempdir().unwrap();
        for (file, content) in [("empty.exe", &b""[..]), ("text.exe", b"MZ but not really")] {
            let path = dir.path().join(file);
            fs::write(&path, content).unwrap();
            let info = read(&path);
            assert_eq!(info.name, file.trim_end_matches(".exe"));
            assert!(info.icon.is_none());
        }
    }

    #[test]
    fn a_missing_file_still_gets_a_name() {
        let info = read(Path::new("/nowhere/doom.exe"));
        assert_eq!(info.name, "doom");
        assert!(info.icon.is_none());
    }

    #[test]
    #[ignore = "needs Wine's bundled programs in /opt/wine-stable"]
    fn reads_real_32_and_64_bit_programs() {
        for arch in ["i386-windows", "x86_64-windows"] {
            let path = format!("/opt/wine-stable/lib/wine/{arch}/regedit.exe");
            let info = read(Path::new(&path));
            assert_eq!(info.name, "Wine", "{path}");
            let icon = info.icon.expect("regedit has an icon");
            assert!(icon.width() >= 48, "{path}: {}px", icon.width());
            assert!(icon.pixels().any(|p| p.0[3] > 0), "{path}: icon is blank");
        }
    }
}

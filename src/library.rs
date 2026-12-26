//! The saved list of games.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{files, info::Lookup};

/// A game is identified by the path of its `.exe`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub exe: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// In seconds.
    #[serde(default)]
    pub playtime: u64,
    /// The last moment that is part of the playtime, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<u64>,
    /// The name of its picture in the artwork folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<String>,
    #[serde(default, skip_serializing_if = "Lookup::is_pending")]
    pub lookup: Lookup,
}

pub struct Library {
    file: PathBuf,
    content: Content,
}

/// Everything that is saved.
#[derive(Default, Serialize, Deserialize)]
struct Content {
    sections: Vec<String>,
    games: Vec<Game>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    /// Before there were sections, the file was only a list of games.
    GamesOnly(Vec<Game>),
    Current(Content),
}

impl Library {
    /// Loads the list, along with a warning for the user if it was unreadable.
    ///
    /// An unreadable file is moved aside so that the next save cannot destroy it.
    pub fn load(file: PathBuf) -> (Self, Option<String>) {
        let content = match fs::read(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Content::default()),
            Err(error) => Err(error),
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(Saved::Current(content)) => Ok(content),
                Ok(Saved::GamesOnly(games)) => Ok(Content {
                    games,
                    ..Content::default()
                }),
                Err(error) => Err(error.into()),
            },
        };
        let (content, warning) = match content {
            Ok(content) => (content, None),
            Err(error) => {
                let backup = file.with_extension("json.bak");
                let outcome = match fs::rename(&file, &backup) {
                    Ok(()) => format!("It was kept as {}.", backup.display()),
                    Err(error) => format!("It could not be backed up: {error}."),
                };
                let warning = format!("Your saved apps could not be read ({error}). {outcome}");
                (Content::default(), Some(warning))
            }
        };
        let mut library = Self { file, content };
        library.sort();
        (library, warning)
    }

    pub fn games(&self) -> &[Game] {
        &self.content.games
    }

    /// Returns `false` if this `.exe` is already in the library.
    pub fn add(&mut self, game: Game) -> bool {
        if self.content.games.iter().any(|g| g.exe == game.exe) {
            return false;
        }
        self.content.games.push(game);
        self.sort();
        true
    }

    /// A new name is another chance for a game that was not found on IGDB.
    ///
    /// Returns `false` if the name is blank or the game is not in the library.
    pub fn rename(&mut self, exe: &Path, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let Some(game) = self.game_mut(exe) else {
            return false;
        };
        if game.name != name && game.lookup == Lookup::NotFound {
            game.lookup = Lookup::Pending;
        }
        game.name = name.to_owned();
        self.sort();
        true
    }

    /// Takes the game off the list. Its files are not touched.
    pub fn remove(&mut self, exe: &Path) {
        self.content.games.retain(|g| g.exe != exe);
    }

    pub fn sections(&self) -> &[String] {
        &self.content.sections
    }

    pub fn has_games_in(&self, section: &str) -> bool {
        let mut games = self.content.games.iter();
        games.any(|g| g.section.as_deref() == Some(section))
    }

    /// Returns `false` if the name is blank or already used.
    pub fn add_section(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || self.is_section_name_taken(name, None) {
            return false;
        }
        self.content.sections.push(name.to_owned());
        self.sort();
        true
    }

    /// Returns `false` if the new name is blank or used by another section.
    pub fn rename_section(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if new.is_empty() || self.is_section_name_taken(new, Some(old)) {
            return false;
        }
        for section in &mut self.content.sections {
            if section == old {
                *section = new.to_owned();
            }
        }
        for game in &mut self.content.games {
            if game.section.as_deref() == Some(old) {
                game.section = Some(new.to_owned());
            }
        }
        self.sort();
        true
    }

    /// Keeps the games, without a section.
    pub fn delete_section(&mut self, name: &str) {
        self.content.sections.retain(|section| section != name);
        for game in &mut self.content.games {
            if game.section.as_deref() == Some(name) {
                game.section = None;
            }
        }
    }

    pub fn move_to_section(&mut self, exe: &Path, section: Option<&str>) {
        if let Some(game) = self.game_mut(exe) {
            game.section = section.map(str::to_owned);
        }
    }

    /// Counts the time a game ran. Time that was already counted is left out, so
    /// `since` can always be the moment the game started.
    pub fn record_play(&mut self, exe: &Path, since: u64, until: u64) {
        let Some(game) = self.game_mut(exe) else {
            return;
        };
        let uncounted = since.max(game.last_played.unwrap_or(0));
        game.playtime += until.saturating_sub(uncounted);
        game.last_played = Some(until);
    }

    /// Returns `false` if that `.exe` is already in the library.
    pub fn set_exe(&mut self, old: &Path, new: &Path) -> bool {
        if self.content.games.iter().any(|g| g.exe == new) {
            return false;
        }
        let Some(game) = self.game_mut(old) else {
            return false;
        };
        game.exe = new.to_owned();
        true
    }

    /// Returns the name of the previous picture.
    pub fn set_artwork(&mut self, exe: &Path, artwork: Option<String>) -> Option<String> {
        std::mem::replace(&mut self.game_mut(exe)?.artwork, artwork)
    }

    pub fn set_lookup(&mut self, exe: &Path, lookup: Lookup) {
        if let Some(game) = self.game_mut(exe) {
            game.lookup = lookup;
        }
    }

    pub fn save(&self) -> io::Result<()> {
        files::replace(&self.file, &serde_json::to_vec_pretty(&self.content)?)
    }

    fn game_mut(&mut self, exe: &Path) -> Option<&mut Game> {
        self.content.games.iter_mut().find(|g| g.exe == exe)
    }

    fn is_section_name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let name = name.to_lowercase();
        let mut sections = self.content.sections.iter();
        sections.any(|s| Some(s.as_str()) != except && s.to_lowercase() == name)
    }

    fn sort(&mut self) {
        let content = &mut self.content;
        content.games.sort_by_cached_key(|g| g.name.to_lowercase());
        content.sections.sort_by_cached_key(|s| s.to_lowercase());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::info::GameInfo;

    fn empty_library() -> (TempDir, Library) {
        let dir = tempdir().unwrap();
        let (library, warning) = Library::load(dir.path().join("data/library.json"));
        assert_eq!(warning, None);
        (dir, library)
    }

    fn game(name: &str, exe: &str) -> Game {
        Game {
            name: name.to_owned(),
            exe: exe.into(),
            ..Game::default()
        }
    }

    fn names(library: &Library) -> Vec<&str> {
        library.games().iter().map(|g| g.name.as_str()).collect()
    }

    #[test]
    fn missing_file_loads_as_an_empty_library() {
        let (_dir, library) = empty_library();
        assert!(library.games().is_empty());
    }

    #[test]
    fn games_are_sorted_by_name_ignoring_case() {
        let (_dir, mut library) = empty_library();
        for name in ["celeste", "Braid", "Doom"] {
            assert!(library.add(game(name, &format!("/games/{name}.exe"))));
        }
        assert_eq!(names(&library), ["Braid", "celeste", "Doom"]);
    }

    #[test]
    fn the_same_exe_is_not_added_twice() {
        let (_dir, mut library) = empty_library();
        assert!(library.add(game("Doom", "/games/doom.exe")));
        assert!(!library.add(game("Doom again", "/games/doom.exe")));
        assert_eq!(names(&library), ["Doom"]);
    }

    #[test]
    fn rename_trims_the_name_and_keeps_the_list_sorted() {
        let (_dir, mut library) = empty_library();
        library.add(game("Alpha", "/a.exe"));
        library.add(game("Beta", "/b.exe"));
        assert!(library.rename(Path::new("/a.exe"), "  Zeta "));
        assert_eq!(names(&library), ["Beta", "Zeta"]);
    }

    #[test]
    fn rename_rejects_a_blank_name() {
        let (_dir, mut library) = empty_library();
        library.add(game("Alpha", "/a.exe"));
        assert!(!library.rename(Path::new("/a.exe"), "   "));
        assert_eq!(names(&library), ["Alpha"]);
    }

    #[test]
    fn remove_leaves_the_other_games_and_the_exe_alone() {
        let (dir, mut library) = empty_library();
        let exe = dir.path().join("a.exe");
        fs::write(&exe, "game").unwrap();
        library.add(Game {
            name: "Alpha".into(),
            exe: exe.clone(),
            ..Game::default()
        });
        library.add(game("Beta", "/b.exe"));
        library.remove(&exe);
        assert_eq!(names(&library), ["Beta"]);
        assert!(exe.exists());
    }

    #[test]
    fn saved_games_are_loaded_again() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "/games/doom.exe"));
        library.save().unwrap();
        library.add(game("Braid", "/games/braid.exe"));
        library.save().unwrap();

        let (reloaded, warning) = Library::load(library.file.clone());
        assert_eq!(warning, None);
        assert_eq!(reloaded.games(), library.games());
    }

    #[test]
    fn a_damaged_file_is_kept_as_a_backup() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("library.json");
        fs::write(&file, "{ not json").unwrap();

        let (library, warning) = Library::load(file.clone());

        assert!(library.games().is_empty());
        assert!(warning.unwrap().contains("library.json.bak"));
        library.save().unwrap();
        let backup = dir.path().join("library.json.bak");
        assert_eq!(fs::read_to_string(backup).unwrap(), "{ not json");
    }

    /// The section of each game, in the order of the games.
    fn sections_of_games(library: &Library) -> Vec<Option<&str>> {
        library
            .games()
            .iter()
            .map(|g| g.section.as_deref())
            .collect()
    }

    #[test]
    fn lists_saved_before_sections_existed_still_load() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("library.json");
        fs::write(&file, r#"[{"name": "Doom", "exe": "/games/doom.exe"}]"#).unwrap();
        let (mut library, warning) = Library::load(file.clone());
        assert_eq!(warning, None);
        assert_eq!(library.games(), [game("Doom", "/games/doom.exe")]);

        assert!(library.add_section("Shooters"));
        library.save().unwrap();
        let (library, warning) = Library::load(file);
        assert_eq!(warning, None);
        assert_eq!(names(&library), ["Doom"]);
        assert_eq!(library.sections(), ["Shooters"]);
    }

    #[test]
    fn sections_are_sorted_and_have_unique_names() {
        let (_dir, mut library) = empty_library();
        assert!(library.add_section(" Racing "));
        assert!(library.add_section("kids"));
        assert!(!library.add_section("racing"));
        assert!(!library.add_section("  "));
        assert_eq!(library.sections(), ["kids", "Racing"]);
    }

    #[test]
    fn games_follow_their_section() {
        let (_dir, mut library) = empty_library();
        library.add(game("Alpha", "/a.exe"));
        library.add(game("Beta", "/b.exe"));
        library.add_section("Racing");
        library.add_section("Kids");
        library.move_to_section(Path::new("/a.exe"), Some("Racing"));
        library.move_to_section(Path::new("/b.exe"), Some("Kids"));

        assert!(!library.rename_section("Racing", "kids"));
        assert!(library.rename_section("Racing", "RACING"));
        assert_eq!(sections_of_games(&library), [Some("RACING"), Some("Kids")]);

        library.delete_section("RACING");
        assert_eq!(library.sections(), ["Kids"]);
        assert_eq!(sections_of_games(&library), [None, Some("Kids")]);

        library.save().unwrap();
        let (reloaded, _) = Library::load(library.file.clone());
        assert_eq!(reloaded.games(), library.games());
        assert_eq!(reloaded.sections(), library.sections());
    }

    #[test]
    fn playtime_adds_up_over_sessions() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "/doom.exe"));
        let exe = Path::new("/doom.exe");
        library.record_play(exe, 1000, 1060);
        library.record_play(exe, 5000, 5100);
        assert_eq!(library.games()[0].playtime, 160);
        assert_eq!(library.games()[0].last_played, Some(5100));
    }

    #[test]
    fn no_moment_is_counted_twice() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "/doom.exe"));
        let exe = Path::new("/doom.exe");
        library.record_play(exe, 1000, 1060);
        library.record_play(exe, 1000, 1120);
        library.record_play(exe, 1000, 1120);
        assert_eq!(library.games()[0].playtime, 120);
        // The clock was set back.
        library.record_play(exe, 1000, 500);
        assert_eq!(library.games()[0].playtime, 120);
        library.record_play(exe, 400, 560);
        assert_eq!(library.games()[0].playtime, 180);
    }

    #[test]
    fn playtime_and_artwork_are_saved() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "/doom.exe"));
        library.record_play(Path::new("/doom.exe"), 1000, 1060);
        let old = library.set_artwork(Path::new("/doom.exe"), Some("a.jpg".into()));
        assert_eq!(old, None);
        library.save().unwrap();
        let (mut loaded, warning) = Library::load(library.file.clone());
        assert_eq!(warning, None);
        assert_eq!(loaded.games(), library.games());
        assert_eq!(loaded.games()[0].artwork.as_deref(), Some("a.jpg"));
        let old = loaded.set_artwork(Path::new("/doom.exe"), None);
        assert_eq!(old.as_deref(), Some("a.jpg"));
    }

    #[test]
    fn a_moved_game_keeps_everything_else() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "/1/doom.exe"));
        library.add(game("Braid", "/braid.exe"));
        library.record_play(Path::new("/1/doom.exe"), 1000, 1060);
        assert!(!library.set_exe(Path::new("/1/doom.exe"), Path::new("/braid.exe")));
        assert!(library.set_exe(Path::new("/1/doom.exe"), Path::new("/2/doom.exe")));
        let doom = &library.games()[1];
        assert_eq!(doom.exe, Path::new("/2/doom.exe"));
        assert_eq!((doom.name.as_str(), doom.playtime), ("Doom", 60));
    }

    fn found(name: &str) -> Lookup {
        Lookup::Found(Box::new(GameInfo {
            id: 7,
            name: name.into(),
            released: Some(-1),
            ..GameInfo::default()
        }))
    }

    #[test]
    fn information_is_saved() {
        let (dir, mut library) = empty_library();
        for (name, lookup) in [("Doom", found("DOOM")), ("Notes", Lookup::Declined)] {
            library.add(game(name, name));
            library.set_lookup(Path::new(name), lookup);
        }
        library.save().unwrap();
        let (loaded, _) = Library::load(dir.path().join("data/library.json"));
        assert_eq!(loaded.games()[0].lookup, found("DOOM"));
        assert_eq!(loaded.games()[1].lookup, Lookup::Declined);
    }

    #[test]
    fn lists_saved_before_lookups_existed_still_load() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("library.json");
        let saved = r#"{"sections": [], "games": [{"name": "Doom", "exe": "/doom.exe"}]}"#;
        fs::write(&file, saved).unwrap();
        let (library, warning) = Library::load(file);
        assert_eq!(warning, None);
        assert_eq!(library.games()[0].lookup, Lookup::Pending);
    }

    #[test]
    fn renaming_an_app_that_was_not_found_looks_it_up_again() {
        let (_dir, mut library) = empty_library();
        library.add(game("Doom", "doom"));
        let exe = Path::new("doom");
        for (lookup, name, expected) in [
            (Lookup::NotFound, "Doom", Lookup::NotFound),
            (Lookup::NotFound, "Doom 2", Lookup::Pending),
            (Lookup::Declined, "Doom 3", Lookup::Declined),
            (found("DOOM"), "Doom 4", found("DOOM")),
        ] {
            library.set_lookup(exe, lookup);
            library.rename(exe, name);
            assert_eq!(library.games()[0].lookup, expected, "{name}");
        }
    }
}

//! Fills the library with information from IGDB.

use std::{fs, io, path::Path, time::Duration};

use super::{App, Tab, load_art};
use crate::{
    exe_info,
    igdb::{self, Key, Problem, Reply, Request, picture_file},
    info::{GameInfo, Lookup},
    library::Game,
};

/// How long to wait after a lookup failed, in seconds.
const RETRY_AFTER: f64 = 300.0;

impl App {
    /// Without this, nothing is ever sent over the internet.
    pub fn go_online(&mut self) {
        self.goes_online = true;
        self.start_lookups();
    }

    /// Starts over with the saved key.
    pub(super) fn start_lookups(&mut self) {
        // This also ends the previous thread.
        self.lookups = None;
        self.retry_at = None;
        if !self.goes_online {
            return;
        }
        if let Some(key) = Key::load(&self.key_file) {
            let folder = self.game_pictures.path().to_owned();
            self.lookups = Some(igdb::start(&self.ctx, key, folder));
            self.request_missing();
        }
    }

    /// Without a key, a saved one is deleted.
    pub(super) fn save_key(&mut self, key: Option<Key>) {
        let (outcome, done) = match &key {
            Some(key) => (key.save(&self.key_file), "IGDB key saved."),
            None => (fs::remove_file(&self.key_file), "IGDB key removed."),
        };
        match outcome {
            Err(error) if key.is_some() || error.kind() != io::ErrorKind::NotFound => {
                self.report_problem(format!("The IGDB key could not be saved: {error}"));
            }
            _ => self.report(done),
        }
        self.start_lookups();
    }

    pub(super) fn request(&self, request: Request) {
        if let Some((sender, _)) = &self.lookups {
            // Sending only fails if the thread crashed. Then there are no lookups.
            let _ = sender.send(request);
        }
    }

    /// Asks for everything that is not there yet.
    pub(super) fn request_missing(&self) {
        for game in self.library.games() {
            self.look_up(game);
            if let Some(info) = game.lookup.info() {
                let mut files = info.pictures().into_iter().map(picture_file);
                if files.any(|file| !self.game_pictures.contains(&file)) {
                    self.request_pictures(&game.exe, info);
                }
            }
        }
    }

    fn look_up(&self, game: &Game) {
        if game.lookup.is_pending() {
            self.request(Request::Find {
                exe: game.exe.clone(),
                name: game.name.clone(),
            });
        }
    }

    pub(super) fn look_up_exe(&self, exe: &Path) {
        if let Some(game) = self.library.games().iter().find(|g| g.exe == exe) {
            self.look_up(game);
        }
    }

    fn request_pictures(&self, exe: &Path, info: &GameInfo) {
        self.request(Request::Pictures {
            exe: exe.to_owned(),
            info: Box::new(info.clone()),
        });
    }

    pub(super) fn receive_replies(&mut self) {
        let received = self
            .lookups
            .iter()
            .flat_map(|(_, replies)| replies.try_iter());
        for reply in received.collect::<Vec<_>>() {
            self.handle_reply(reply);
        }
        if let Some(retry_at) = self.retry_at {
            let left = retry_at - self.ctx.input(|input| input.time);
            if left > 0.0 {
                let left = Duration::from_secs_f64(left);
                self.ctx.request_repaint_after(left);
            } else {
                self.retry_at = None;
                self.request_missing();
            }
        }
    }

    pub(super) fn handle_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Found { exe, name, info } => {
                // The app may have updated itself in the meantime.
                let Some(game) = self.find_same_app(&exe) else {
                    return;
                };
                if !game.lookup.is_pending() || game.name != name {
                    return;
                }
                let exe = game.exe.clone();
                match info {
                    Some(info) => self.set_info(&exe, *info, true),
                    None => {
                        self.library.set_lookup(&exe, Lookup::NotFound);
                        self.save();
                    }
                }
            }
            Reply::Candidates { .. } => {}
            Reply::Pictures { exe } => {
                if let Some(game) = self.find_same_app(&exe) {
                    let exe = game.exe.clone();
                    let art = load_art(&self.ctx, &self.artwork, &self.game_pictures, game);
                    self.art.insert(exe, art);
                    self.load_page();
                }
            }
            Reply::Failed(problem) => {
                if matches!(self.tab, Tab::Admin) {
                    self.report_problem(problem.to_string());
                }
                if problem == Problem::Unreachable {
                    let now = self.ctx.input(|input| input.time);
                    self.retry_at = Some(now + RETRY_AFTER);
                }
            }
        }
    }

    /// Uses this information for a game, and its name too unless the user chose one.
    pub(super) fn set_info(&mut self, exe: &Path, info: GameInfo, may_rename: bool) {
        let Some(game) = self.library.games().iter().find(|g| g.exe == exe) else {
            return;
        };
        let old = game.lookup.info().cloned();
        let is_automatic = old.as_ref().is_some_and(|old| old.name == game.name)
            || exe_info::read(exe).name == game.name;
        if may_rename && is_automatic {
            self.library.rename(exe, &info.name);
        }
        self.request_pictures(exe, &info);
        self.library.set_lookup(exe, Lookup::Found(Box::new(info)));
        if self.save()
            && let Some(old) = old
        {
            self.delete_unused_pictures(&old);
        }
        self.load_page();
    }

    /// Two apps can belong to the same game, for example two versions of it.
    pub(super) fn delete_unused_pictures(&self, info: &GameInfo) {
        let games = self.library.games().iter();
        let used: Vec<_> = games
            .filter_map(|game| game.lookup.info())
            .flat_map(GameInfo::pictures)
            .collect();
        for id in info.pictures() {
            if !used.contains(&id) {
                self.game_pictures.delete(&picture_file(id));
            }
        }
    }
}

//! The launcher window.

mod artwork_field;
mod dialogs;
mod key_form;
mod lookup;
mod match_field;
mod page;
mod sidebar;
#[cfg(test)]
mod tests;
mod widgets;

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    num::NonZero,
    panic::resume_unwind,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::Duration,
};

use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, Event, Frame, Id, Image, Key, Layout, Margin,
    Panel, Popup, Rect, RichText, ScrollArea, Ui, UiBuilder, vec2,
};

use self::{
    artwork_field::ArtworkChange,
    dialogs::Dialog,
    key_form::KeyForm,
    page::{Page, PageAction},
    widgets::{MIN_TILE_WIDTH, RunState, back_button, empty_state, tile},
};
use crate::{
    art::{Art, cover_uv},
    artwork::ArtworkFolder,
    exe_info,
    igdb::{Key as IgdbKey, Problem, Reply, Request, picture_file},
    launch,
    library::{Game, Library},
    password::AdminPassword,
    password_form::{Outcome, PasswordForm},
    playtime,
    running::{self, HEARTBEAT, Observation, Programs},
    theme::{self, BUTTON_HEIGHT, CARD, INK, PROBLEM, TEXT},
    updates,
};

pub const MIN_WINDOW_SIZE: [f32; 2] = [820.0, 480.0];

/// How long to wait for a started app to show up before offering Play again.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// With less than this between two observations, the computer was awake.
const LONGEST_GAP: u64 = HEARTBEAT.as_secs() * 5 / 2;
const RECENT_GAMES: usize = 12;

const MARGIN: f32 = 36.0;
const TILE_GAP: f32 = 20.0;
/// Room around the tiles for the outline of the selected one.
const SHELF_PADDING: f32 = 8.0;

pub struct App {
    ctx: egui::Context,
    library: Library,
    artwork: ArtworkFolder,
    /// The pictures from IGDB.
    game_pictures: ArtworkFolder,
    /// Where the key to IGDB is saved.
    key_file: PathBuf,
    goes_online: bool,
    /// The connection to IGDB, if there is a key.
    lookups: Option<(Sender<Request>, Receiver<Reply>)>,
    /// When to try again after IGDB could not be reached.
    retry_at: Option<f64>,
    /// When to look for changes on IGDB, in seconds since 1970. This also counts
    /// the time the computer is asleep.
    refresh_at: Option<u64>,
    /// Why there is no new information at the moment.
    lookup_problem: Option<Problem>,
    art: HashMap<PathBuf, Art>,
    /// The scene for when there are no games.
    empty_art: Art,
    /// The first game is selected, if this one is not on the shelf.
    selected: Option<PathBuf>,
    /// Without one, the library is shown.
    page: Option<Page>,
    /// Set when the selection moved to a tile that may be out of view.
    scroll_to_selected: bool,
    /// How many tiles fit next to each other.
    columns: usize,
    status: Option<Status>,
    /// Delivers the chosen files while the file picker is open.
    picker: Option<Receiver<Vec<PathBuf>>>,
    dialog: Option<Dialog>,
    view: View,
    password: AdminPassword,
    tab: Tab,
    observations: Option<Receiver<Observation>>,
    programs: Programs,
    /// When these programs were seen.
    observed_at: Option<u64>,
    playtime_saved_at: u64,
    /// The games in the library that are running.
    running: HashSet<PathBuf>,
    /// The game that was just started, and since when the user has been waiting.
    starting: Option<(Game, Option<f64>)>,
    stopping: Option<Stopping>,
}

/// An app that is being forced to quit.
struct Stopping {
    name: String,
    identity: String,
    /// Delivers whether it worked.
    outcome: Receiver<bool>,
}

/// Which games are on the shelf.
#[derive(Clone, PartialEq, Eq)]
enum View {
    All,
    /// The latest first.
    Recent,
    Section(String),
}

impl View {
    fn section(&self) -> Option<&str> {
        match self {
            Self::Section(name) => Some(name),
            _ => None,
        }
    }
}

enum Tab {
    Games,
    /// Asks for the password, or for a new one on the first visit.
    LockedAdmin(PasswordForm),
    Admin,
}

fn load_art(
    ctx: &egui::Context,
    artwork: &ArtworkFolder,
    game_pictures: &ArtworkFolder,
    game: &Game,
) -> Art {
    let icon = exe_info::read(&game.exe).icon;
    let picture = game.artwork.as_ref().and_then(|name| artwork.load(name));
    let cover = game.lookup.info().and_then(|info| info.cover.as_ref());
    let cover = cover.and_then(|id| game_pictures.load(&picture_file(id)));
    Art::new(ctx, &game.exe, icon.as_ref(), picture, cover)
}

/// Uses all processor cores, because decoding and blurring pictures takes long.
fn load_all_art(
    ctx: &egui::Context,
    artwork: &ArtworkFolder,
    game_pictures: &ArtworkFolder,
    games: &[Game],
) -> HashMap<PathBuf, Art> {
    let threads = thread::available_parallelism().map_or(1, NonZero::get);
    let load = |game: &Game| {
        let art = load_art(ctx, artwork, game_pictures, game);
        (game.exe.clone(), art)
    };
    thread::scope(|scope| {
        let chunks = games.chunks(games.len().div_ceil(threads).max(1));
        let workers: Vec<_> = chunks
            .map(|games| scope.spawn(move || games.iter().map(load).collect::<Vec<_>>()))
            .collect();
        let loaded = workers.into_iter().flat_map(|worker| {
            let art = worker.join();
            art.unwrap_or_else(|panic| resume_unwind(panic))
        });
        loaded.collect()
    })
}

fn starting_text(game: &Game) -> String {
    format!("Starting {}…", game.name)
}

struct Status {
    text: String,
    is_problem: bool,
}

enum Action {
    Play,
    Stop,
    Edit,
    Remove,
}

impl App {
    pub fn new(ctx: &egui::Context, data_folder: &Path) -> Self {
        theme::apply(ctx);
        let (library, warning) = Library::load(data_folder.join("library.json"));
        let artwork = ArtworkFolder::new(data_folder.join("artwork"));
        let game_pictures = ArtworkFolder::new(data_folder.join("igdb"));
        let art = load_all_art(ctx, &artwork, &game_pictures, library.games());
        let mut app = Self {
            ctx: ctx.clone(),
            library,
            artwork,
            game_pictures,
            key_file: data_folder.join("igdb-key.json"),
            goes_online: false,
            lookups: None,
            retry_at: None,
            refresh_at: None,
            lookup_problem: None,
            art,
            empty_art: Art::new(ctx, Path::new(""), None, None, None),
            selected: None,
            page: None,
            scroll_to_selected: false,
            columns: 1,
            status: None,
            picker: None,
            dialog: None,
            view: View::All,
            password: AdminPassword::new(data_folder.join("admin-password")),
            tab: Tab::Games,
            observations: None,
            programs: Programs::new(),
            observed_at: None,
            playtime_saved_at: 0,
            running: HashSet::new(),
            starting: None,
            stopping: None,
        };
        if let Some(warning) = warning {
            app.report_problem(warning);
        }
        app.follow_all_updates();
        app
    }

    fn visible_games(&self) -> Vec<&Game> {
        let games = self.library.games().iter();
        match &self.view {
            View::All => games.collect(),
            View::Recent => {
                let mut games: Vec<_> = games.filter(|g| g.last_played.is_some()).collect();
                games.sort_by_key(|game| Reverse(game.last_played));
                games.truncate(RECENT_GAMES);
                games
            }
            View::Section(name) => games
                .filter(|game| game.section.as_ref() == Some(name))
                .collect(),
        }
    }

    fn selected_game(&self) -> Option<&Game> {
        let games = self.visible_games();
        let selected = games
            .iter()
            .find(|g| Some(&g.exe) == self.selected.as_ref());
        selected.or(games.first()).copied()
    }

    /// Starts to keep track of which apps are running.
    pub fn watch_running_programs(&mut self, ctx: &egui::Context) {
        self.observations = Some(running::watch(ctx));
    }

    fn receive_observations(&mut self) {
        let received = self.observations.iter().flat_map(Receiver::try_iter);
        for observation in received.collect::<Vec<_>>() {
            self.observe(observation);
        }
    }

    /// Counts the time since the previous observation as played.
    fn observe(&mut self, Observation { time, programs }: Observation) {
        self.programs = programs;
        let before = std::mem::take(&mut self.running);
        self.update_running();
        // Now that the app runs, its update is complete.
        for exe in self
            .running
            .difference(&before)
            .cloned()
            .collect::<Vec<_>>()
        {
            self.follow_update(&exe);
        }

        let previous = self.observed_at.replace(time).unwrap_or(time);
        let was_asleep = time.saturating_sub(previous) > LONGEST_GAP;
        for exe in before.union(&self.running) {
            let since = if was_asleep && before.contains(exe) {
                time
            } else {
                let start = self.programs.get(&running::identity(exe));
                start.copied().unwrap_or(previous)
            };
            self.library.record_play(exe, since, time);
        }

        let is_due = time.abs_diff(self.playtime_saved_at) >= HEARTBEAT.as_secs();
        if before != self.running || (is_due && !self.running.is_empty()) {
            self.playtime_saved_at = time;
            self.save();
        }
    }

    fn update_running(&mut self) {
        let games = self.library.games().iter();
        self.running = games
            .filter(|game| self.programs.contains_key(&running::identity(&game.exe)))
            .map(|game| game.exe.clone())
            .collect();
        if let Some((game, _)) = &self.starting
            && self.running.contains(&game.exe)
        {
            // The indicator says it from here on.
            if self
                .status
                .as_ref()
                .is_some_and(|s| s.text == starting_text(game))
            {
                self.status = None;
            }
            self.starting = None;
        }
    }

    /// Returns where the app is now, after it may have updated itself.
    fn follow_update(&mut self, exe: &Path) -> PathBuf {
        let newest = updates::newest(exe).filter(|newest| newest != exe);
        let Some(new) = newest.filter(|new| self.library.set_exe(exe, new)) else {
            return exe.to_owned();
        };
        // Everything that refers to the app by its path has to follow.
        self.art.remove(exe);
        if let Some(game) = self.library.games().iter().find(|g| g.exe == new) {
            let art = load_art(&self.ctx, &self.artwork, &self.game_pictures, game);
            self.art.insert(new.clone(), art);
        }
        if self.running.remove(exe) {
            self.running.insert(new.clone());
        }
        let selected = self.selected.as_mut();
        let page = self.page.as_mut().map(|page| &mut page.exe);
        let starting = self.starting.as_mut().map(|(game, _)| &mut game.exe);
        let edited = match &mut self.dialog {
            Some(Dialog::EditGame { exe, .. }) => Some(exe),
            Some(Dialog::RemoveGame(game)) => Some(&mut game.exe),
            _ => None,
        };
        for path in [selected, page, starting, edited].into_iter().flatten() {
            if path == exe {
                path.clone_from(&new);
            }
        }
        self.save();
        new
    }

    fn follow_all_updates(&mut self) {
        let games = self.library.games().iter();
        for exe in games.map(|game| game.exe.clone()).collect::<Vec<_>>() {
            self.follow_update(&exe);
        }
    }

    fn mark_as_starting(&mut self, game: &Game) {
        self.starting = Some((game.clone(), None));
        self.report(starting_text(game));
    }

    /// Offers Play again if a started app never shows up.
    fn expire_starting(&mut self, ctx: &egui::Context) {
        let Some((_, since)) = &mut self.starting else {
            return;
        };
        let now = ctx.input(|input| input.time);
        let waited = now - *since.get_or_insert(now);
        if waited < START_TIMEOUT.as_secs_f64() {
            let left = START_TIMEOUT.as_secs_f64() - waited;
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        } else {
            self.starting = None;
            self.status = None;
        }
    }

    fn state_of(&self, game: &Game) -> RunState {
        if self.running.contains(&game.exe) {
            RunState::Running
        } else if self
            .starting
            .as_ref()
            .is_some_and(|(g, _)| g.exe == game.exe)
        {
            RunState::Starting
        } else {
            RunState::Stopped
        }
    }

    fn report(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            is_problem: false,
        });
    }

    fn report_problem(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            is_problem: true,
        });
    }

    /// Returns whether it worked.
    fn save(&mut self) -> bool {
        let outcome = self.library.save();
        if let Err(error) = &outcome {
            self.report_problem(format!("Your apps could not be saved: {error}"));
        }
        outcome.is_ok()
    }

    /// Saves the library with a new picture for a game, or with the one it has.
    fn save_with_artwork(&mut self, ctx: &egui::Context, exe: &Path, change: &ArtworkChange) {
        let new = match change {
            ArtworkChange::Keep => {
                self.save();
                return;
            }
            ArtworkChange::Remove => None,
            ArtworkChange::Replace { picture, .. } => match self.artwork.store(exe, picture) {
                Ok(name) => Some(name),
                Err(error) => {
                    if self.save() {
                        self.report_problem(format!("The picture could not be saved: {error}"));
                    }
                    return;
                }
            },
        };
        let old = self.library.set_artwork(exe, new.clone());
        if let Some(game) = self.library.games().iter().find(|g| g.exe == exe) {
            let art = load_art(ctx, &self.artwork, &self.game_pictures, game);
            self.art.insert(exe.to_owned(), art);
        }
        // Until the library is saved, it still refers to the old picture.
        if self.save()
            && old != new
            && let Some(old) = old
        {
            self.artwork.delete(&old);
        }
    }

    /// Opens the file picker on its own thread, so the window keeps responding.
    fn open_picker(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let paths = rfd::FileDialog::new()
                .set_title("Add apps")
                // Linux file names are case-sensitive.
                .add_filter("Windows programs", &["exe", "EXE", "Exe"])
                .pick_files()
                .unwrap_or_default();
            // Sending only fails when the launcher is already closing.
            let _ = sender.send(paths);
            ctx.request_repaint();
        });
        self.picker = Some(receiver);
    }

    fn receive_picked_games(&mut self, ctx: &egui::Context) {
        let Some(picker) = &self.picker else { return };
        match picker.try_recv() {
            Ok(paths) => {
                self.picker = None;
                self.add_games(ctx, paths);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.picker = None;
                self.report_problem("The file picker could not be opened.");
            }
        }
    }

    fn select(&mut self, exe: PathBuf) {
        self.selected = Some(exe);
        self.scroll_to_selected = true;
    }

    fn add_games(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.page = None;
        if self.view == View::Recent {
            // New apps would not show up there.
            self.view = View::All;
        }
        self.follow_all_updates();
        let mut added = Vec::new();
        let mut duplicates = Vec::new();
        for exe in paths {
            if let Some(game) = self.find_same_app(&exe) {
                duplicates.push(game.name.clone());
                continue;
            }
            let info = exe_info::read(&exe);
            let art = Art::new(ctx, &exe, info.icon.as_ref(), None, None);
            self.art.insert(exe.clone(), art);
            self.select(exe.clone());
            added.push(info.name.clone());
            self.library.add(Game {
                name: info.name,
                exe: exe.clone(),
                section: self.view.section().map(str::to_owned),
                ..Game::default()
            });
            self.look_up_exe(&exe);
        }

        let added_text = match added.as_slice() {
            [] => None,
            [name] => Some(format!("Added {name}.")),
            names => Some(format!("Added {} apps.", names.len())),
        };
        let duplicate_text = match duplicates.as_slice() {
            [] => None,
            [name] if added.is_empty() => Some(format!("{name} is already in your library.")),
            [_] => Some("1 app was already in your library.".to_owned()),
            names => Some(format!(
                "{} apps were already in your library.",
                names.len()
            )),
        };
        let text: Vec<_> = added_text.into_iter().chain(duplicate_text).collect();
        if !text.is_empty() {
            self.report(text.join(" "));
        }
        if !added.is_empty() {
            self.update_running();
            self.save();
        }
    }

    fn find_same_app(&self, exe: &Path) -> Option<&Game> {
        let has_versions = updates::family(exe).is_some();
        let identity = running::identity(exe);
        let is_same = |game: &&Game| {
            game.exe == exe || (has_versions && running::identity(&game.exe) == identity)
        };
        self.library.games().iter().find(is_same)
    }

    fn play(&mut self, game: &Game) {
        let game = &Game {
            exe: self.follow_update(&game.exe),
            ..game.clone()
        };
        match self.state_of(game) {
            RunState::Running => self.report(format!("{} is already running.", game.name)),
            RunState::Starting => {}
            RunState::Stopped => match launch::launch(&game.exe) {
                Ok(()) => self.mark_as_starting(game),
                Err(error) => {
                    self.report_problem(format!("Could not start {}: {error}", game.name));
                }
            },
        }
    }

    fn stop(&mut self, game: &Game) {
        if self.stopping.is_some() || !self.running.contains(&game.exe) {
            return;
        }
        let identity = running::identity(&game.exe);
        self.stopping = Some(Stopping {
            name: game.name.clone(),
            outcome: running::stop(&self.ctx, identity.clone()),
            identity,
        });
    }

    fn receive_stopped(&mut self) {
        let Some(stopping) = &self.stopping else {
            return;
        };
        let has_stopped = match stopping.outcome.try_recv() {
            Err(TryRecvError::Empty) => return,
            outcome => outcome.unwrap_or(false),
        };
        let Some(Stopping { name, identity, .. }) = self.stopping.take() else {
            return;
        };
        if has_stopped {
            // Offers Play right away, before the next look at the processes.
            let mut programs = self.programs.clone();
            programs.remove(&identity);
            let time = playtime::now();
            self.observe(Observation { time, programs });
        } else {
            self.report_problem(format!(
                "{name} could not be stopped. It may be running as administrator."
            ));
        }
    }

    fn perform(&mut self, action: Action, game: &Game) {
        match action {
            Action::Play => self.play(game),
            Action::Stop => self.stop(game),
            Action::Edit => self.dialog = Some(Dialog::edit_game(game)),
            Action::Remove => self.dialog = Some(Dialog::RemoveGame(game.clone())),
        }
    }

    /// Every way into and out of Admin goes through here, so leaving always locks it.
    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.leave_hidden_view();
        self.status = None;
        self.dialog = None;
        // Files picked from now on are ignored.
        self.picker = None;
        self.report_lookup_problem();
    }

    /// Closes a view that is no longer listed in the side panel.
    fn leave_hidden_view(&mut self) {
        let is_listed = match &self.view {
            View::All => true,
            View::Recent => self.has_recent_games(),
            View::Section(name) => {
                !matches!(self.tab, Tab::Games) || self.library.has_games_in(name)
            }
        };
        if !is_listed {
            self.view = View::All;
        }
    }

    fn has_recent_games(&self) -> bool {
        let mut games = self.library.games().iter();
        games.any(|game| game.last_played.is_some())
    }

    /// The space stays reserved outside Admin, so that nothing jumps.
    ///
    /// Returns whether to go back to the library.
    fn header(&mut self, ui: &mut Ui) -> bool {
        let size = vec2(ui.available_width(), BUTTON_HEIGHT);
        let has_page = self.page.is_some() && !matches!(self.tab, Tab::LockedAdmin(_));
        let area = Rect::from_min_size(ui.cursor().min, size);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_size(size);
            if !matches!(self.tab, Tab::Admin) {
                return;
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            let size = vec2(104.0, BUTTON_HEIGHT);
            let add = Button::new(RichText::new("Add app").color(INK)).fill(TEXT);
            let add = ui.add_enabled(self.picker.is_none(), add.min_size(size));
            if add.clicked() {
                self.open_picker(ui.ctx());
            }
            let change = Button::new("Change password").min_size(size);
            if ui.add(change).clicked() {
                self.dialog = Some(Dialog::ChangePassword(PasswordForm::change()));
            }
            if ui.add(Button::new("IGDB key").min_size(size)).clicked() {
                let key = IgdbKey::load(&self.key_file).unwrap_or_default();
                self.dialog = Some(Dialog::IgdbKey(KeyForm::new(key)));
            }
        });
        has_page && back_button(ui, area.left_center()).clicked()
    }

    fn password_page(&mut self, ui: &mut Ui) {
        let Tab::LockedAdmin(form) = &mut self.tab else {
            return;
        };
        ui.add_space(ui.available_height() * 0.1);
        let width = 400.0;
        let outcome = ui
            .horizontal(|ui| {
                ui.add_space((ui.available_width() - width) / 2.0);
                let card = Frame::new().fill(CARD).corner_radius(14).inner_margin(28);
                let card = card.show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(width - 56.0);
                        form.show(ui, &self.password)
                    })
                    .inner
                });
                card.inner
            })
            .inner;
        if let Some(Outcome::Accepted) = outcome {
            self.open_tab(Tab::Admin);
        }
    }

    /// The art that sets the mood of the whole window.
    fn scene(&self) -> &Art {
        self.page_game()
            .or(self.selected_game())
            .and_then(|game| self.art.get(&game.exe))
            .unwrap_or(&self.empty_art)
    }

    fn load_scene_picture(&mut self) {
        let Some(game) = self.page_game().or(self.selected_game()) else {
            return;
        };
        let (exe, name) = (game.exe.clone(), game.artwork.clone());
        if let Some(art) = self.art.get_mut(&exe)
            && art.has_picture
            && art.picture.is_none()
        {
            let picture = name.and_then(|name| self.artwork.load(&name));
            art.load_picture(&self.ctx, picture.as_ref());
        }
    }

    fn paint_backdrop(&mut self, ui: &Ui) {
        self.load_scene_picture();
        let rect = ui.max_rect();
        let painter = ui.painter();
        painter.rect_filled(rect, 0, INK);
        let scene = self.scene().backdrop.id();
        for art in self.art.values_mut().chain([&mut self.empty_art]) {
            let id = Id::unique(("backdrop", art.backdrop.id()));
            let shown = art.backdrop.id() == scene;
            let opacity = ui.ctx().animate_bool_with_time(id, shown, 0.3);
            if opacity > 0.0 {
                let backdrop = art.picture.as_ref().unwrap_or(&art.backdrop);
                let mut image = Image::new(backdrop);
                if art.has_picture {
                    image = image.uv(cover_uv(backdrop.resolution_vec2(), rect.size()));
                }
                let shade = Color32::from_gray((art.brightness * 255.0) as u8);
                image.tint(shade.gamma_multiply(opacity)).paint_at(ui, rect);
            } else if !shown {
                art.picture = None;
            }
        }

        // Darker, so that everything in front stays readable. A picture has details
        // everywhere, so it needs more of that than a blur.
        let cover = if self.scene().has_picture { 0.92 } else { 0.6 };
        painter.rect_filled(rect, 0, INK.gamma_multiply(cover));
        if matches!(self.tab, Tab::LockedAdmin(_)) {
            painter.rect_filled(rect, 0, INK.gamma_multiply(0.6));
        }
    }

    fn shelf(&mut self, ui: &mut Ui) {
        let area = ui
            .available_rect_before_wrap()
            .expand2(vec2(SHELF_PADDING, 0.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
        let width = area.width() - 2.0 * SHELF_PADDING;
        let columns = (width + TILE_GAP) / (MIN_TILE_WIDTH + TILE_GAP);
        let columns = columns.floor().max(1.0);
        let tile_width = (width + TILE_GAP) / columns - TILE_GAP;
        self.columns = columns as usize;

        let selected = self.selected_game().map(|game| game.exe.clone());
        let scroll_to_selected = std::mem::take(&mut self.scroll_to_selected);
        let mut clicked = None;
        let mut played = None;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                Frame::new().inner_margin(SHELF_PADDING).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(TILE_GAP, 16.0);
                    for row in self.visible_games().chunks(self.columns) {
                        ui.horizontal(|ui| {
                            for game in row {
                                let is_selected = selected.as_ref() == Some(&game.exe);
                                let art = self.art.get(&game.exe).unwrap_or(&self.empty_art);
                                let response = tile(
                                    ui,
                                    game,
                                    art,
                                    is_selected,
                                    self.state_of(game),
                                    tile_width,
                                );
                                if is_selected && scroll_to_selected {
                                    let with_outline = response.rect.expand(SHELF_PADDING);
                                    ui.scroll_to_rect(with_outline, None);
                                }
                                if response.double_clicked() {
                                    played = Some(Game::clone(game));
                                } else if response.clicked() {
                                    clicked = Some(game.exe.clone());
                                }
                            }
                        });
                    }
                });
            });
        if let Some(exe) = clicked {
            self.select(exe.clone());
            self.open_page(exe);
        }
        // Usually, the second click already lands on the page.
        if let Some(game) = played {
            self.select(game.exe.clone());
            self.open_page(game.exe.clone());
            self.perform(Action::Play, &game);
        }
    }

    /// Arrow keys choose a game, Enter plays it and Escape closes its page.
    fn handle_keys(&mut self, ui: &Ui) {
        let is_locked = matches!(self.tab, Tab::LockedAdmin(_));
        let is_covered = self.dialog.is_some() || Popup::is_any_open(ui.ctx());
        let is_escape_pressed = ui.input(|input| input.key_pressed(Key::Escape));
        if self.page.is_some() && !is_locked && !is_covered && is_escape_pressed {
            self.close_page();
            return;
        }
        // A focused button or text field handles its own keys.
        let has_focus = ui.memory(|memory| memory.focused().is_some());
        if is_locked || self.dialog.is_some() || has_focus {
            return;
        }
        if let Some(game) = self.page_game().cloned() {
            if is_enter_pressed(ui) {
                self.perform(Action::Play, &game);
            }
            let is_pressed = |key| ui.input(|input| input.key_pressed(key));
            if let Some(page) = &mut self.page {
                if is_pressed(Key::ArrowLeft) {
                    page.show(page.shown.saturating_sub(1));
                } else if is_pressed(Key::ArrowRight) {
                    page.show(page.shown + 1);
                }
            }
            return;
        }
        let Some(game) = self.selected_game().cloned() else {
            return;
        };
        let games = self.visible_games();
        let old = games.iter().position(|g| g.exe == game.exe).unwrap_or(0);
        let last = games.len() - 1;
        let mut new = old;
        let play = is_enter_pressed(ui);
        ui.input(|input| {
            for event in &input.events {
                let Event::Key {
                    key, pressed: true, ..
                } = event
                else {
                    continue;
                };
                match key {
                    Key::ArrowLeft => new = new.saturating_sub(1),
                    Key::ArrowRight => new = (new + 1).min(last),
                    Key::ArrowUp if new >= self.columns => new -= self.columns,
                    Key::ArrowDown => new = (new + self.columns).min(last),
                    _ => {}
                }
            }
        });
        if new != old {
            let exe = games[new].exe.clone();
            self.select(exe);
        }
        if play && let Some(game) = self.selected_game().cloned() {
            self.perform(Action::Play, &game);
        }
    }
}

/// Holding Enter must not start a game again and again.
fn is_enter_pressed(ui: &Ui) -> bool {
    let is_press = |event: &Event| {
        matches!(
            event,
            Event::Key {
                key: Key::Enter,
                pressed: true,
                repeat: false,
                ..
            }
        )
    };
    ui.input(|input| input.events.iter().any(is_press))
}

impl eframe::App for App {
    /// Unlike `ui`, this also runs while the window is hidden behind a game.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive_picked_games(ctx);
        self.receive_observations();
        self.receive_stopped();
        self.receive_replies();
        self.receive_page_pictures();
        self.expire_starting(ctx);
    }

    fn on_exit(&mut self) {
        self.receive_observations();
        if !self.running.is_empty() {
            self.observe(Observation {
                time: playtime::now(),
                programs: self.programs.clone(),
            });
            self.save();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_keys(ui);
        self.paint_backdrop(ui);
        self.sidebar(ui);

        if let Some(status) = &self.status {
            let color = if status.is_problem { PROBLEM } else { TEXT };
            let frame = Frame::new()
                .fill(INK.gamma_multiply(0.85))
                .inner_margin(Margin::symmetric(MARGIN as i8, 10));
            Panel::bottom("status")
                .frame(frame)
                .show_separator_line(false)
                .show(ui, |ui| ui.label(RichText::new(&status.text).color(color)));
        }

        let frame = Frame::new().inner_margin(Margin {
            left: MARGIN as i8,
            right: MARGIN as i8,
            top: 24,
            bottom: 0,
        });
        CentralPanel::default().frame(frame).show(ui, |ui| {
            if !matches!(self.tab, Tab::LockedAdmin(_)) {
                self.paint_banner(ui, ui.max_rect().expand2(vec2(MARGIN, 24.0)));
            }
            let goes_back = self.header(ui);
            let page_game = self.page_game().cloned();
            match self.tab {
                Tab::LockedAdmin(_) => self.password_page(ui),
                _ if page_game.is_some() => {
                    ui.add_space(16.0);
                    let action = page_game.and_then(|game| self.show_page(ui, &game));
                    let back = goes_back.then_some(PageAction::Back);
                    self.handle_page_action(ui, back.or(action));
                }
                _ if self.selected_game().is_some() => {
                    ui.add_space(8.0);
                    self.shelf(ui);
                }
                Tab::Games => empty_state(
                    ui,
                    "No apps yet",
                    "Press the gear at the bottom left to add some.",
                ),
                Tab::Admin if self.view.section().is_some() => empty_state(
                    ui,
                    &format!("{} is empty", self.view.section().unwrap_or_default()),
                    "Add an app here, or edit an app to move it to this section.",
                ),
                Tab::Admin => empty_state(
                    ui,
                    "Add your first app",
                    "Choose the .exe file you use to start it.",
                ),
            }
        });

        self.show_dialog(ui.ctx());
    }
}

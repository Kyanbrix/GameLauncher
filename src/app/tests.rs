use std::time::Duration;

use eframe::egui::Vec2;
use egui_kittest::{Harness, kittest::Queryable};
use tempfile::{TempDir, tempdir};

use super::*;
use crate::{
    art::luminance,
    artwork,
    igdb::{Key, Problem, Reply, Request, picture_file},
    info::{GameInfo, Link, Lookup},
    password::AdminPassword,
    playtime, running,
};

/// The launcher with these games already saved. Their files do not exist.
fn launcher(names: &[&str]) -> (TempDir, Harness<'static, App>) {
    let dir = tempdir().unwrap();
    let (mut library, _) = Library::load(dir.path().join("library.json"));
    for name in names {
        library.add(Game {
            name: (*name).to_owned(),
            exe: format!("/nowhere/{name}.exe").into(),
            ..Game::default()
        });
    }
    library.save().unwrap();
    let harness = open(&dir);
    (dir, harness)
}

fn open(dir: &TempDir) -> Harness<'static, App> {
    let folder = dir.path().to_owned();
    Harness::builder()
        .with_size([1200.0, 720.0])
        // Fast enough for double-clicks, with time for the scene to fade.
        .with_step_dt(0.05)
        .with_max_steps(40)
        .build_eframe(move |cc| App::new(&cc.egui_ctx, &folder))
}

/// The launcher with an admin password, showing the unlocked Admin tab.
fn unlocked(names: &[&str]) -> (TempDir, Harness<'static, App>) {
    let (dir, mut harness) = launcher(names);
    set_password(&dir);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD]);
    (dir, harness)
}

const PASSWORD: &str = "open sesame";

fn set_password(dir: &TempDir) {
    saved_password(dir).create(PASSWORD).unwrap();
}

fn saved_password(dir: &TempDir) -> AdminPassword {
    AdminPassword::new(dir.path().join("admin-password"))
}

fn click(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

/// Opens the page of an app, and waits until a double-click is ruled out.
fn open_page(harness: &mut Harness<'_, App>, name: &str) {
    harness.get_by_label(&format!("Select {name}")).click();
    harness.run_steps(10);
}

/// Presses a button on the page of the selected app.
fn click_on_page(harness: &mut Harness<'_, App>, button: &str) {
    if harness.state().page.is_none() {
        let name = selected(harness);
        open_page(harness, &name);
    }
    click(harness, button);
}

fn selected(harness: &Harness<'_, App>) -> String {
    harness.state().selected_game().unwrap().name.clone()
}

/// Types into the focused field and the ones after it, then presses Enter.
fn fill_in(harness: &mut Harness<'_, App>, values: &[&str]) {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            harness.key_press(egui::Key::Tab);
            harness.run();
        }
        harness.event(egui::Event::Text((*value).into()));
        harness.run();
    }
    harness.key_press(egui::Key::Enter);
    harness.run();
}

fn is_shown(harness: &Harness<'_, App>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

#[test]
fn the_games_tab_only_lets_you_play() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    assert!(is_shown(&harness, "Play Doom"));
    assert!(!is_shown(&harness, "Edit"));
    assert!(!is_shown(&harness, "Remove"));
    assert!(!is_shown(&harness, "Add app"));
}

#[test]
fn an_empty_games_tab_points_to_the_admin_tab() {
    let (_dir, harness) = launcher(&[]);
    harness.get_by_label("Press the gear at the bottom left to add some.");
    assert!(!is_shown(&harness, "Add app"));
}

#[test]
fn the_first_visit_to_admin_creates_the_password() {
    let (dir, mut harness) = launcher(&["Doom"]);
    click(&mut harness, "Admin");
    assert!(!is_shown(&harness, "Add app"));
    fill_in(&mut harness, &[PASSWORD, PASSWORD]);
    harness.get_by_label("Add app");
    open_page(&mut harness, "Doom");
    harness.get_by_label("Edit");
    saved_password(&dir).check(PASSWORD).unwrap();
}

#[test]
fn a_mistyped_new_password_is_not_saved() {
    let (dir, mut harness) = launcher(&[]);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD, "open sesami"]);
    harness.get_by_label("The two passwords are different.");
    assert!(!is_shown(&harness, "Add app"));
    assert!(!saved_password(&dir).is_set());
}

#[test]
fn a_wrong_password_keeps_admin_locked() {
    let (dir, mut harness) = launcher(&["Doom"]);
    set_password(&dir);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &["guess"]);
    harness.get_by_label("That password is not correct.");
    assert!(!is_shown(&harness, "Add app"));
    assert!(!is_shown(&harness, "Edit"));
    // The field is ready for another try.
    fill_in(&mut harness, &[PASSWORD]);
    harness.get_by_label("Add app");
}

#[test]
fn leaving_the_admin_tab_locks_it() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    harness.get_by_label("Add app");
    click(&mut harness, "Apps");
    open_page(&mut harness, "Doom");
    assert!(!is_shown(&harness, "Edit"));
    click(&mut harness, "Admin");
    assert!(!is_shown(&harness, "Add app"));
    harness.get_by_label("Unlock");
}

#[test]
fn files_picked_after_leaving_admin_are_not_added() {
    let (dir, mut harness) = unlocked(&[]);
    let (sender, receiver) = mpsc::channel();
    harness.state_mut().picker = Some(receiver);
    click(&mut harness, "Apps");
    let _ = sender.send(vec!["/nowhere/Doom.exe".into()]);
    harness.run();
    assert!(!is_shown(&harness, "Doom"));
    assert!(saved_names(&dir).is_empty());
}

#[test]
fn the_password_can_be_changed() {
    let (dir, mut harness) = unlocked(&[]);
    click(&mut harness, "Change password");
    fill_in(&mut harness, &[PASSWORD, "new secret", "new secret"]);
    harness.get_by_label("Password changed.");
    saved_password(&dir).check("new secret").unwrap();
    harness.get_by_label("Add app");
}

fn saved_names(dir: &TempDir) -> Vec<String> {
    let (library, _) = Library::load(dir.path().join("library.json"));
    library.games().iter().map(|g| g.name.clone()).collect()
}

fn add(harness: &mut Harness<'_, App>, paths: &[&str]) {
    let ctx = harness.ctx.clone();
    let paths = paths.iter().map(PathBuf::from).collect();
    harness.state_mut().add_games(&ctx, paths);
    harness.run();
}

#[test]
fn an_empty_library_invites_you_to_add_a_game() {
    let (_dir, harness) = unlocked(&[]);
    harness.get_by_label("Add your first app");
    harness.get_by_label("Add app");
}

#[test]
fn playing_a_missing_game_explains_the_problem() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    click(&mut harness, "Play Doom");
    harness.get_by_label_contains("Could not start Doom");
}

#[test]
fn added_games_are_shown_and_saved() {
    let (dir, mut harness) = unlocked(&[]);
    add(&mut harness, &["/nowhere/Doom.exe"]);
    harness.get_by_label("Select Doom");
    harness.get_by_label("Added Doom.");
    assert_eq!(saved_names(&dir), ["Doom"]);
}

#[test]
fn adding_a_game_twice_says_so() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    add(&mut harness, &["/nowhere/Doom.exe"]);
    harness.get_by_label("Doom is already in your library.");
    add(&mut harness, &["/nowhere/Doom.exe", "/nowhere/Braid.exe"]);
    harness.get_by_label("Added Braid. 1 app was already in your library.");
    assert_eq!(saved_names(&dir), ["Braid", "Doom"]);
}

#[test]
fn every_saved_game_can_be_selected() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    // The first game is selected from the start.
    assert_eq!(selected(&harness), "Braid");
    open_page(&mut harness, "Doom");
    harness.get_by_label("Doom");
    harness.get_by_label("Play Doom");
    assert!(!is_shown(&harness, "Play Braid"));
    assert_eq!(selected(&harness), "Doom");
}

#[test]
fn double_clicking_a_game_plays_it() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    harness.get_by_label("Select Doom").click();
    harness.get_by_label("Select Doom").click();
    harness.run();
    harness.get_by_label_contains("Could not start Doom");
}

#[test]
fn clicking_an_app_opens_its_page() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    assert!(!is_shown(&harness, "Play Doom"));
    open_page(&mut harness, "Doom");
    harness.get_by_label("Play Doom");
    harness.get_by_label("No playtime yet");
    assert!(!is_shown(&harness, "Select Braid"));
}

#[test]
fn escape_and_library_go_back() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    open_page(&mut harness, "Doom");
    click(&mut harness, "Back to library");
    open_page(&mut harness, "Doom");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Select Braid");
    assert_eq!(selected(&harness), "Doom");
}

#[test]
fn escape_in_a_dialog_keeps_the_page_open() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Remove");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!is_shown(&harness, "Remove app"));
    harness.get_by_label("Play Doom");
}

#[test]
fn enter_plays_the_app_on_the_page() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    open_page(&mut harness, "Doom");
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label_contains("Could not start Doom");
}

#[test]
fn the_second_click_of_a_double_click_presses_nothing_on_the_page() {
    let names: Vec<_> = (10..40).map(|n| n.to_string()).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let (_dir, mut harness) = unlocked(&names);
    open_page(&mut harness, "10");
    let remove = harness.get_by_label("Remove").rect().center_bottom() - egui::vec2(0.0, 4.0);
    click(&mut harness, "Back to library");
    let mut tiles = names.iter().filter(|name| {
        let label = format!("Select {name}");
        harness.get_by_label(&label).rect().contains(remove)
    });
    let name = *tiles
        .next()
        .unwrap_or_else(|| panic!("no app is at {remove}"));
    // How many frames of 50 ms go by before the second click, and during it.
    for (before, during) in [(1, 1), (4, 3), (8, 4)] {
        for (pressed, frames) in [(true, 1), (false, before), (true, during), (false, 10)] {
            press(&mut harness, remove, pressed);
            harness.run_steps(frames);
        }
        assert!(!is_shown(&harness, "Remove app"), "{before} {during}");
        harness.get_by_label_contains(&format!("Could not start {name}"));
        click(&mut harness, "Back to library");
        harness.state_mut().status = None;
    }
}

/// Presses or releases the mouse button.
fn press(harness: &mut Harness<'_, App>, pos: egui::Pos2, pressed: bool) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
}

#[test]
fn cancelling_the_file_picker_keeps_the_page_open() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    open_page(&mut harness, "Doom");
    let (sender, receiver) = mpsc::channel();
    harness.state_mut().picker = Some(receiver);
    sender.send(Vec::new()).unwrap();
    harness.run();
    harness.get_by_label("Play Doom");
}

#[test]
fn a_quick_click_on_something_else_is_not_a_double_click() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    harness.get_by_label("Select Doom").click();
    harness.run_steps(2);
    harness.get_by_label("Back to library").click();
    harness.run();
    harness.get_by_label("Select Doom");
    assert!(harness.query_by_label_contains("Could not start").is_none());
}

#[test]
fn a_page_stays_open_while_unlocking_admin() {
    let (dir, mut harness) = launcher(&["Doom", "Braid"]);
    open_page(&mut harness, "Doom");
    set_password(&dir);
    click(&mut harness, "Admin");
    assert!(!is_shown(&harness, "Play Doom"));
    harness.get_by_label("Unlock");
    fill_in(&mut harness, &[PASSWORD]);
    harness.get_by_label("Play Doom");
    harness.get_by_label("Edit");
}

#[test]
fn choosing_a_section_closes_the_page() {
    let (_dir, mut harness) = with_sections();
    for row in ["Racing", "All apps", "Apps"] {
        open_page(&mut harness, "Doom");
        click(&mut harness, row);
        harness.get_by_label("Select Doom");
    }
}

#[test]
fn an_added_app_is_shown_in_the_library() {
    let (_dir, mut harness) = unlocked(&["Braid"]);
    open_page(&mut harness, "Braid");
    add(&mut harness, &["/nowhere/Doom.exe"]);
    harness.get_by_label("Select Doom");
}

#[test]
fn a_page_follows_an_updated_app() {
    let (dir, mut harness) = with_roblox();
    install(&dir, NEW);
    uninstall(&dir, OLD);
    observe_roblox(&dir, &mut harness, NEW, 10_000);
    harness.get_by_label("Roblox is running");
    observe(&mut harness, 10_060, &[]);
    harness.get_by_label("Play Roblox");
}

#[test]
fn games_can_be_chosen_and_played_with_the_keyboard() {
    let (_dir, mut harness) = launcher(&["A", "B", "C"]);
    let mut press = |key| {
        harness.key_press(key);
        harness.run();
    };
    press(egui::Key::ArrowRight);
    press(egui::Key::ArrowRight);
    press(egui::Key::ArrowRight); // Stops at the last game.
    press(egui::Key::ArrowLeft);
    press(egui::Key::Enter);
    harness.get_by_label_contains("Could not start B");
}

#[test]
fn up_and_down_move_between_rows() {
    let names: Vec<_> = (10..60).map(|n| n.to_string()).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let (_dir, mut harness) = launcher(&names);
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let below = harness.state().selected_game().unwrap().name.clone();
    let first = harness.get_by_label("Select 10").rect();
    let second = harness.get_by_label(&format!("Select {below}")).rect();
    assert_eq!(first.left(), second.left());
    assert!(second.top() >= first.bottom());
    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    assert_eq!(selected(&harness), "10");
}

/// Checks that all of these can be seen without covering each other.
fn assert_fits(harness: &Harness<'_, App>, labels: &[&str]) {
    let window = harness.ctx.content_rect();
    let rects: Vec<_> = labels
        .iter()
        .map(|label| harness.get_by_label_contains(label).rect())
        .collect();
    for (index, rect) in rects.iter().enumerate() {
        assert!(window.contains_rect(*rect), "{}: {rect}", labels[index]);
        for other in &rects[..index] {
            assert!(
                !rect.intersects(*other),
                "{}: {rect} {other}",
                labels[index]
            );
        }
    }
}

#[test]
fn everything_fits_in_the_smallest_window() {
    let (_dir, mut harness) = unlocked(&["A game with a really long name that never seems to end"]);
    harness.set_size(Vec2::from(MIN_WINDOW_SIZE));
    harness.run();
    let always = ["Apps", "Admin", "Change password", "IGDB key", "Add app"];
    let library = [&always[..], &["Select A game"]].concat();
    assert_fits(&harness, &library);
    harness.get_by_label_contains("Select A game").click();
    harness.run_steps(10);
    let page = [
        "Back to library",
        "Play A game",
        "No playtime yet",
        "Edit",
        "Remove",
    ];
    let page = [&always[..], &page].concat();
    assert_fits(&harness, &page);
}

#[test]
fn a_game_can_be_renamed() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    // The old name is selected, so typing replaces it.
    harness.event(egui::Event::Text("Doom Eternal".into()));
    harness.run();
    click(&mut harness, "Save changes");
    harness.get_by_label("Doom Eternal");
    assert_eq!(saved_names(&dir), ["Doom Eternal"]);
}

#[test]
fn a_rename_can_be_cancelled() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    harness.event(egui::Event::Text("Oops".into()));
    harness.run();
    click(&mut harness, "Cancel");
    harness.get_by_label("Doom");
    assert!(!is_shown(&harness, "Save changes"));
    assert_eq!(saved_names(&dir), ["Doom"]);
}

#[test]
fn confirming_a_rename_with_enter_does_not_start_the_game() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    fill_in(&mut harness, &["Quake"]);
    harness.get_by_label("Quake");
    assert!(harness.query_by_label_contains("Could not start").is_none());
}

#[test]
fn a_game_can_be_removed() {
    let (dir, mut harness) = unlocked(&["Doom", "Braid"]);
    open_page(&mut harness, "Doom");
    click_on_page(&mut harness, "Remove");
    assert_eq!(saved_names(&dir), ["Braid", "Doom"]);
    click(&mut harness, "Remove app");
    assert!(!is_shown(&harness, "Select Doom"));
    harness.get_by_label("Select Braid");
    assert_eq!(saved_names(&dir), ["Braid"]);
}

#[test]
fn a_removal_can_be_cancelled() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Remove");
    click(&mut harness, "Cancel");
    harness.get_by_label("Play Doom");
    assert_eq!(saved_names(&dir), ["Doom"]);
}

#[test]
fn a_newly_added_game_is_selected() {
    let (_dir, mut harness) = unlocked(&["Braid"]);
    add(&mut harness, &["/nowhere/Doom.exe"]);
    assert_eq!(selected(&harness), "Doom");
    harness.get_by_label("Select Doom");
}

#[test]
fn apps_are_at_the_top_of_the_left_panel_and_admin_at_the_bottom() {
    let (_dir, harness) = with_sections();
    let window = harness.ctx.content_rect();
    let apps = harness.get_by_label("Apps").rect();
    let section = harness.get_by_label("Racing").rect();
    let admin = harness.get_by_label("Admin").rect();
    assert!(apps.top() < 40.0, "{apps}");
    assert!(section.top() >= apps.bottom(), "{section}");
    assert!(window.bottom() - admin.bottom() < 40.0, "{admin}");
    let tile = harness.get_by_label("Select Braid").rect();
    assert!(tile.left() > apps.right().max(admin.right()));
}

#[test]
fn admin_stays_in_reach_with_many_sections() {
    let (dir, _) = with_sections();
    let (mut library, _) = Library::load(dir.path().join("library.json"));
    for number in 0..40 {
        library.add_section(&format!("Section {number}"));
    }
    library.save().unwrap();
    let mut harness = open(&dir);
    unlock(&dir, &mut harness);
    let window = harness.ctx.content_rect();
    assert!(window.contains_rect(harness.get_by_label("Admin").rect()));
}

/// Doom is in Racing, Braid has no section and Kids is empty.
fn use_sections(dir: &TempDir) {
    let (mut library, _) = Library::load(dir.path().join("library.json"));
    library.add_section("Racing");
    library.add_section("Kids");
    library.move_to_section(Path::new("/nowhere/Doom.exe"), Some("Racing"));
    library.save().unwrap();
}

fn with_sections() -> (TempDir, Harness<'static, App>) {
    let (dir, _) = launcher(&["Doom", "Braid"]);
    use_sections(&dir);
    let harness = open(&dir);
    (dir, harness)
}

fn unlock(dir: &TempDir, harness: &mut Harness<'_, App>) {
    set_password(dir);
    click(harness, "Admin");
    fill_in(harness, &[PASSWORD]);
}

fn saved_library(dir: &TempDir) -> Library {
    Library::load(dir.path().join("library.json")).0
}

fn saved_section(dir: &TempDir, name: &str) -> Option<String> {
    let library = saved_library(dir);
    let game = library.games().iter().find(|g| g.name == name);
    game.unwrap().section.clone()
}

#[test]
fn a_section_shows_only_its_games() {
    let (_dir, mut harness) = with_sections();
    click(&mut harness, "Racing");
    harness.get_by_label("Select Doom");
    assert!(!is_shown(&harness, "Select Braid"));
    click(&mut harness, "All apps");
    harness.get_by_label("Select Braid");
    harness.get_by_label("Select Doom");
}

#[test]
fn the_keyboard_works_after_clicking_a_section() {
    let (_dir, mut harness) = with_sections();
    click(&mut harness, "Racing");
    click(&mut harness, "All apps");
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label_contains("Could not start Doom");
}

#[test]
fn players_cannot_change_sections_or_see_empty_ones() {
    let (_dir, mut harness) = with_sections();
    click(&mut harness, "Racing");
    assert!(!is_shown(&harness, "Kids"));
    assert!(!is_shown(&harness, "Add section"));
    assert!(!is_shown(&harness, "Options for Racing"));
}

#[test]
fn admin_can_add_a_section() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click(&mut harness, "Add section");
    fill_in(&mut harness, &["Racing"]);
    harness.get_by_label("Racing");
    harness.get_by_label("Racing is empty");
    assert_eq!(saved_library(&dir).sections(), ["Racing"]);
}

#[test]
fn a_section_name_that_is_taken_is_refused() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Add section");
    fill_in(&mut harness, &["racing"]);
    harness.get_by_label("There is already a section with that name.");
    click(&mut harness, "Cancel");
    assert_eq!(saved_library(&dir).sections(), ["Kids", "Racing"]);
}

#[test]
fn a_game_can_be_moved_to_a_section() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Select Braid");
    click_on_page(&mut harness, "Edit");
    click(&mut harness, "Section Kids");
    click(&mut harness, "Save changes");
    assert_eq!(saved_section(&dir, "Braid").as_deref(), Some("Kids"));
    click(&mut harness, "Kids");
    harness.get_by_label("Select Braid");
    click_on_page(&mut harness, "Edit");
    click(&mut harness, "No section");
    click(&mut harness, "Save changes");
    assert_eq!(saved_section(&dir, "Braid"), None);
}

#[test]
fn games_added_inside_a_section_belong_to_it() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Kids");
    add(&mut harness, &["/nowhere/Lego.exe"]);
    harness.get_by_label("Select Lego");
    assert_eq!(saved_section(&dir, "Lego").as_deref(), Some("Kids"));
}

#[test]
fn a_section_can_be_renamed() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Racing");
    click(&mut harness, "Options for Racing");
    click(&mut harness, "Rename section");
    fill_in(&mut harness, &["Cars"]);
    harness.get_by_label("Cars");
    harness.get_by_label("Select Doom");
    assert_eq!(saved_library(&dir).sections(), ["Cars", "Kids"]);
    assert_eq!(saved_section(&dir, "Doom").as_deref(), Some("Cars"));
}

#[test]
fn deleting_a_section_keeps_its_games() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Racing");
    click(&mut harness, "Options for Racing");
    click(&mut harness, "Delete section");
    assert_eq!(saved_library(&dir).sections(), ["Kids", "Racing"]);
    click(&mut harness, "Delete section");
    assert!(!is_shown(&harness, "Racing"));
    harness.get_by_label("Select Doom");
    assert_eq!(saved_library(&dir).sections(), ["Kids"]);
    assert_eq!(saved_names(&dir), ["Braid", "Doom"]);
}

#[test]
fn leaving_admin_from_an_empty_section_shows_all_games() {
    let (dir, mut harness) = with_sections();
    unlock(&dir, &mut harness);
    click(&mut harness, "Kids");
    click(&mut harness, "Apps");
    harness.get_by_label("Select Doom");
    harness.get_by_label("Select Braid");
}

fn set_running(harness: &mut Harness<'_, App>, names: &[&str]) {
    let now = playtime::now();
    let programs: Vec<_> = names.iter().map(|name| (*name, now)).collect();
    observe(harness, now, &programs);
}

/// Pretends that these apps are running at that time, each since its own start.
fn observe(harness: &mut Harness<'_, App>, time: u64, programs: &[(&str, u64)]) {
    let identity = |name: &str| running::identity(Path::new(&format!("/nowhere/{name}.exe")));
    let programs = programs
        .iter()
        .map(|(name, start)| (identity(name), *start));
    let programs = programs.collect();
    harness.state_mut().observe(Observation { time, programs });
    // The indicator never stops moving, so do not wait for that.
    harness.run_steps(10);
}

#[test]
fn a_running_app_is_marked() {
    let (_dir, mut harness) = launcher(&["Doom", "Braid"]);
    set_running(&mut harness, &["Doom"]);
    harness.get_by_label("Select Doom (running)");
    harness.get_by_label("Select Braid");
    open_page(&mut harness, "Doom (running)");
    harness.get_by_label("Doom is running");
    assert!(!is_shown(&harness, "Play Doom"));

    set_running(&mut harness, &[]);
    harness.get_by_label("Play Doom");
    click(&mut harness, "Back to library");
    harness.get_by_label("Select Doom");
}

#[test]
fn a_running_app_is_not_started_again() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    set_running(&mut harness, &["Doom"]);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(5);
    harness.get_by_label("Doom is already running.");
}

#[test]
fn a_starting_app_becomes_a_running_one() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    let doom = harness.state().selected_game().unwrap().clone();
    harness.state_mut().mark_as_starting(&doom);
    harness.run_steps(5);
    harness.get_by_label("Doom is starting");
    harness.get_by_label("Starting Doom…");
    set_running(&mut harness, &["Doom"]);
    harness.get_by_label("Doom is running");
    assert!(!is_shown(&harness, "Starting Doom…"));
}

#[test]
fn an_app_that_never_shows_up_can_be_started_again() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    let doom = harness.state().selected_game().unwrap().clone();
    harness.state_mut().mark_as_starting(&doom);
    let steps = (START_TIMEOUT.as_secs_f32() / 0.05) as usize;
    harness.run_steps(steps - 5);
    harness.get_by_label("Doom is starting");
    harness.run_steps(15);
    harness.get_by_label("Play Doom");
}

#[test]
fn the_indicator_rests_while_you_play() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    set_running(&mut harness, &["Doom"]);
    let delay = |harness: &Harness<'_, App>| {
        harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    assert!(delay(&harness) < Duration::from_secs(1));
    harness.input_mut().focused = false;
    harness.event(egui::Event::WindowFocused(false));
    harness.run_steps(10);
    assert!(delay(&harness) >= Duration::from_secs(1));
}

/// Waits until the app was looked for among the real processes, where it is not.
fn wait_until_stopped(harness: &mut Harness<'_, App>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while harness.state().stopping.is_some() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    harness.run_steps(3);
}

#[test]
fn a_running_app_can_be_stopped() {
    let (_dir, mut harness) = launcher(&["Doom", "Quake"]);
    open_page(&mut harness, "Doom");
    assert!(!is_shown(&harness, "Stop"));
    set_running(&mut harness, &["Doom", "Quake"]);
    harness.run_steps(3);
    let running = harness.get_by_label("Doom is running").rect();
    assert!(harness.get_by_label("Stop").rect().top() >= running.bottom());

    harness.get_by_label("Stop").click();
    harness.run_steps(3);
    wait_until_stopped(&mut harness);

    assert!(is_shown(&harness, "Play Doom"));
    assert!(!is_shown(&harness, "Stop"));
    assert!(harness.state().running.contains(&exe("Quake")));
}

#[test]
fn an_app_that_cannot_be_stopped_is_explained() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    set_running(&mut harness, &["Doom"]);
    let (sender, outcome) = mpsc::channel();
    harness.state_mut().stopping = Some(Stopping {
        name: "Doom".into(),
        identity: running::identity(&exe("Doom")),
        outcome,
    });
    harness.run_steps(3);
    assert!(is_shown(&harness, "Stopping…"));

    sender.send(false).unwrap();
    harness.run_steps(3);

    let problem = "Doom could not be stopped. It may be running as administrator.";
    assert!(is_shown(&harness, problem));
    assert!(is_shown(&harness, "Stop"));
}

fn saved_game(dir: &TempDir, name: &str) -> Game {
    let library = saved_library(dir);
    let game = library.games().iter().find(|game| game.name == name);
    game.unwrap().clone()
}

#[test]
fn playtime_is_counted_while_an_app_runs() {
    let (dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    harness.get_by_label("No playtime yet");
    let end = playtime::now();
    let start = end - 90 * 60;
    for time in (start..end).step_by(60) {
        observe(&mut harness, time, &[("Doom", start)]);
    }
    harness.get_by_label("89 minutes played");
    observe(&mut harness, end, &[]);
    harness.get_by_label("90 minutes played, last played just now");
    let game = saved_game(&dir, "Doom");
    assert_eq!((game.playtime, game.last_played), (90 * 60, Some(end)));
}

#[test]
fn playtime_is_saved_while_the_app_still_runs() {
    let (dir, mut harness) = launcher(&["Doom"]);
    observe(&mut harness, 1000, &[("Doom", 1000)]);
    observe(&mut harness, 1060, &[("Doom", 1000)]);
    assert_eq!(saved_game(&dir, "Doom").playtime, 60);
}

#[test]
fn playing_goes_on_while_the_launcher_is_closed() {
    let (dir, mut harness) = launcher(&["Doom"]);
    observe(&mut harness, 1000, &[("Doom", 1000)]);
    observe(&mut harness, 1060, &[("Doom", 1000)]);
    drop(harness);
    let mut harness = open(&dir);
    observe(&mut harness, 8200, &[("Doom", 1000)]);
    assert_eq!(saved_game(&dir, "Doom").playtime, 7200);
}

#[test]
fn time_asleep_is_not_playtime() {
    let (dir, mut harness) = launcher(&["Doom"]);
    let night = 8 * 60 * 60;
    observe(&mut harness, 1000, &[("Doom", 1000)]);
    observe(&mut harness, 1060, &[("Doom", 1000)]);
    observe(&mut harness, 1060 + night, &[("Doom", 1000)]);
    observe(&mut harness, 1120 + night, &[]);
    assert_eq!(saved_game(&dir, "Doom").playtime, 120);
}

/// The launcher with Doom played after Braid, and Celeste never.
fn with_recents() -> (TempDir, Harness<'static, App>) {
    let (dir, mut harness) = launcher(&["Braid", "Celeste", "Doom"]);
    observe(&mut harness, 1000, &[("Braid", 1000)]);
    observe(&mut harness, 1060, &[("Doom", 1060)]);
    observe(&mut harness, 1120, &[]);
    (dir, harness)
}

#[test]
fn recently_played_shows_the_latest_first() {
    let (_dir, mut harness) = with_recents();
    click(&mut harness, "Recently played");
    assert!(!is_shown(&harness, "Select Celeste"));
    let doom = harness.get_by_label("Select Doom").rect();
    let braid = harness.get_by_label("Select Braid").rect();
    assert!(doom.right() < braid.left(), "{doom} {braid}");
    click(&mut harness, "All apps");
    harness.get_by_label("Select Celeste");
}

#[test]
fn recently_played_is_hidden_until_something_was_played() {
    let (_dir, harness) = launcher(&["Doom"]);
    assert!(!is_shown(&harness, "Recently played"));
}

#[test]
fn an_app_added_from_recently_played_is_shown() {
    let (_dir, mut harness) = with_recents();
    click(&mut harness, "Recently played");
    add(&mut harness, &["/games/hades.exe"]);
    harness.get_by_label("Select hades");
    assert_eq!(selected(&harness), "hades");
}

#[test]
fn recently_played_closes_when_its_last_app_is_removed() {
    let (_dir, mut harness) = unlocked(&["Braid", "Doom"]);
    observe(&mut harness, 1000, &[("Doom", 1000)]);
    observe(&mut harness, 1060, &[]);
    click(&mut harness, "Recently played");
    click_on_page(&mut harness, "Remove");
    click(&mut harness, "Remove app");
    harness.get_by_label("Select Braid");
    assert!(!is_shown(&harness, "Recently played"));
}

/// Pretends that this file was chosen in the open Edit dialog.
fn pick_picture(harness: &mut Harness<'_, App>, file: &Path) {
    pick(harness, Some(artwork::read(file)));
}

fn pick(harness: &mut Harness<'_, App>, picked: artwork_field::Picked) {
    let Some(Dialog::EditGame { artwork, .. }) = &mut harness.state_mut().dialog else {
        panic!("the Edit dialog is not open");
    };
    let (sender, receiver) = mpsc::channel();
    artwork.picker = Some(receiver);
    sender.send(picked).unwrap();
    harness.run();
}

fn picture(dir: &TempDir, color: [u8; 3]) -> PathBuf {
    let file = dir.path().join("picture.png");
    let picture = image::RgbImage::from_pixel(64, 36, image::Rgb(color));
    picture.save(&file).unwrap();
    file
}

fn stored_pictures(dir: &TempDir) -> usize {
    std::fs::read_dir(dir.path().join("artwork")).map_or(0, Iterator::count)
}

fn has_cover(harness: &Harness<'_, App>, name: &str) -> bool {
    let exe = PathBuf::from(format!("/nowhere/{name}.exe"));
    harness.state().art[&exe].cover.is_some()
}

/// The unlocked launcher, with a picture for Doom.
fn with_picture() -> (TempDir, Harness<'static, App>) {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    harness.get_by_label("No picture");
    pick_picture(&mut harness, &picture(&dir, [200, 80, 40]));
    harness.get_by_label("New picture");
    click(&mut harness, "Save changes");
    (dir, harness)
}

#[test]
fn a_picture_stays_after_the_original_is_deleted() {
    let (dir, harness) = with_picture();
    assert!(has_cover(&harness, "Doom"));
    drop(harness);
    std::fs::remove_file(dir.path().join("picture.png")).unwrap();
    assert!(has_cover(&open(&dir), "Doom"));
}

#[test]
fn a_new_picture_replaces_the_old_one() {
    let (dir, mut harness) = with_picture();
    let old = saved_game(&dir, "Doom").artwork;
    click_on_page(&mut harness, "Edit");
    harness.get_by_label("Current picture");
    pick_picture(&mut harness, &picture(&dir, [20, 80, 240]));
    click(&mut harness, "Save changes");
    assert_ne!(saved_game(&dir, "Doom").artwork, old);
    assert_eq!(stored_pictures(&dir), 1);
}

#[test]
fn saving_other_changes_or_the_same_picture_keeps_it() {
    let (dir, mut harness) = with_picture();
    click_on_page(&mut harness, "Edit");
    click(&mut harness, "Save changes");
    assert!(has_cover(&harness, "Doom"));
    click_on_page(&mut harness, "Edit");
    pick_picture(&mut harness, &picture(&dir, [200, 80, 40]));
    click(&mut harness, "Save changes");
    assert_eq!(stored_pictures(&dir), 1);
    assert!(has_cover(&open(&dir), "Doom"));
}

#[test]
fn only_the_picture_behind_the_window_is_in_memory() {
    let (_dir, mut harness) = with_picture();
    let is_loaded = |harness: &Harness<'_, App>| {
        let art = &harness.state().art[&exe("Doom")];
        assert!(art.has_picture);
        art.picture.is_some()
    };
    assert!(is_loaded(&harness));
    add(&mut harness, &["/nowhere/Quake.exe"]);
    harness.run_steps(20);
    assert!(!is_loaded(&harness));
    open_page(&mut harness, "Doom");
    assert!(is_loaded(&harness));
}

#[test]
fn a_picture_can_be_removed() {
    let (dir, mut harness) = with_picture();
    click_on_page(&mut harness, "Edit");
    click(&mut harness, "Remove picture");
    harness.get_by_label("No picture");
    click(&mut harness, "Save changes");
    assert!(!has_cover(&harness, "Doom"));
    assert_eq!(saved_game(&dir, "Doom").artwork, None);
    assert_eq!(stored_pictures(&dir), 0);
}

#[test]
fn removing_an_app_also_removes_its_picture() {
    let (dir, mut harness) = with_picture();
    click_on_page(&mut harness, "Remove");
    click(&mut harness, "Remove app");
    assert_eq!(stored_pictures(&dir), 0);
}

#[test]
fn cancelling_keeps_the_picture_as_it_was() {
    let (dir, mut harness) = with_picture();
    let old = saved_game(&dir, "Doom").artwork;
    click_on_page(&mut harness, "Edit");
    click(&mut harness, "Remove picture");
    click(&mut harness, "Cancel");
    assert!(has_cover(&harness, "Doom"));
    assert_eq!(saved_game(&dir, "Doom").artwork, old);
}

#[test]
fn a_file_that_is_no_picture_is_explained() {
    let (dir, mut harness) = with_picture();
    let file = dir.path().join("notes.png");
    std::fs::write(&file, "not a picture").unwrap();
    click_on_page(&mut harness, "Edit");
    pick_picture(&mut harness, &file);
    harness.get_by_label("That picture could not be opened. Try a PNG, JPEG or WebP file.");
    harness.get_by_label("Current picture");
    // Closing the file picker without choosing one changes nothing.
    pick(&mut harness, None);
    harness.get_by_label("Current picture");
}

#[test]
fn a_missing_picture_does_not_stop_the_launcher() {
    let (dir, harness) = with_picture();
    drop(harness);
    std::fs::remove_dir_all(dir.path().join("artwork")).unwrap();
    let harness = open(&dir);
    assert!(!has_cover(&harness, "Doom"));
    harness.get_by_label("Select Doom");
}

#[test]
fn the_edit_dialog_fits_in_the_smallest_window() {
    let (dir, _) = launcher(&["Doom"]);
    let mut library = saved_library(&dir);
    for number in 0..30 {
        library.add_section(&format!("Section {number}"));
    }
    library.save().unwrap();
    let mut harness = open(&dir);
    unlock(&dir, &mut harness);
    harness.set_size(Vec2::from(MIN_WINDOW_SIZE));
    harness.run();
    let requests = listen(&mut harness);
    click_on_page(&mut harness, "Edit");
    let window = harness.ctx.content_rect();
    let games = (0..20).map(|n| doom(n, 1990 + n as i64)).collect();
    harness.get_by_label("Search").scroll_to_me();
    harness.run();
    search(&mut harness, &requests, games);
    for label in ["Edit app", "Save changes", "Cancel"] {
        let rect = harness.get_by_label(label).rect();
        assert!(window.shrink(16.0).contains_rect(rect), "{label}: {rect}");
    }
}

const OLD: &str = "version-f00000000000000f";
const NEW: &str = "version-0123456789abcdef";

fn roblox(dir: &TempDir, version: &str) -> PathBuf {
    let folder = dir.path().join("Versions").join(version);
    folder.join("RobloxPlayerBeta.exe")
}

/// Pretends that Roblox installs this version.
fn install(dir: &TempDir, version: &str) -> PathBuf {
    // Long enough for a different creation time.
    thread::sleep(Duration::from_millis(30));
    let exe = roblox(dir, version);
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, "").unwrap();
    exe
}

fn uninstall(dir: &TempDir, version: &str) {
    std::fs::remove_dir_all(roblox(dir, version).parent().unwrap()).unwrap();
}

/// The launcher with the old version of Roblox, played for an hour, and Doom.
fn with_roblox() -> (TempDir, Harness<'static, App>) {
    let (dir, _) = launcher(&["Doom"]);
    let exe = install(&dir, OLD);
    let mut library = saved_library(&dir);
    library.add(Game {
        name: "Roblox".into(),
        exe: exe.clone(),
        ..Game::default()
    });
    library.record_play(&exe, 1000, 4600);
    library.save().unwrap();
    let mut harness = open(&dir);
    open_page(&mut harness, "Roblox");
    (dir, harness)
}

/// Pretends that this version of Roblox is running.
fn observe_roblox(dir: &TempDir, harness: &mut Harness<'_, App>, version: &str, time: u64) {
    let programs = [(running::identity(&roblox(dir, version)), time)].into();
    harness.state_mut().observe(Observation { time, programs });
    harness.run_steps(10);
}

#[test]
fn an_updated_app_is_found_when_the_launcher_opens() {
    let (dir, harness) = with_roblox();
    drop(harness);
    let new = install(&dir, NEW);
    uninstall(&dir, OLD);
    let harness = open(&dir);
    harness.get_by_label("Select Roblox");
    let game = saved_game(&dir, "Roblox");
    assert_eq!((game.exe, game.playtime), (new.clone(), 3600));
    assert!(harness.state().art.contains_key(&new));
}

/// Roblox updates itself after it was started, and then starts the new version.
#[test]
fn an_app_that_updates_while_starting_is_followed() {
    let (dir, mut harness) = with_roblox();
    observe_roblox(&dir, &mut harness, OLD, 10_000);
    harness.get_by_label("Roblox is running");
    observe(&mut harness, 10_010, &[]);
    let new = install(&dir, NEW);
    uninstall(&dir, OLD);
    observe_roblox(&dir, &mut harness, NEW, 10_020);
    // It is still the selected app.
    harness.get_by_label("Roblox is running");
    observe(&mut harness, 10_080, &[]);
    harness.get_by_label("Play Roblox");
    let game = saved_game(&dir, "Roblox");
    assert_eq!((game.exe, game.playtime), (new, 3600 + 10 + 60));
}

#[test]
fn an_updated_app_keeps_its_picture() {
    let (dir, mut harness) = with_roblox();
    set_password(&dir);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD]);
    click_on_page(&mut harness, "Edit");
    pick_picture(&mut harness, &picture(&dir, [200, 80, 40]));
    click(&mut harness, "Save changes");
    let new = install(&dir, NEW);
    observe_roblox(&dir, &mut harness, NEW, 10_000);
    assert!(harness.state().art[&new].cover.is_some());
    assert_eq!(stored_pictures(&dir), 1);
}

#[test]
fn an_update_during_editing_does_not_lose_the_changes() {
    let (dir, mut harness) = with_roblox();
    set_password(&dir);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD]);
    click_on_page(&mut harness, "Edit");
    let new = install(&dir, NEW);
    observe_roblox(&dir, &mut harness, NEW, 10_000);
    harness.event(egui::Event::Text("Blocks".into()));
    harness.run_steps(5);
    harness.get_by_label("Save changes").click();
    harness.run_steps(5);
    assert_eq!(saved_game(&dir, "Blocks").exe, new);
}

#[test]
fn another_version_of_an_app_is_not_added_twice() {
    let (dir, mut harness) = with_roblox();
    let new = install(&dir, NEW);
    for exe in [new, roblox(&dir, OLD)] {
        add(&mut harness, &[exe.to_str().unwrap()]);
        harness.get_by_label("Roblox is already in your library.");
        assert_eq!(saved_names(&dir), ["Doom", "Roblox"]);
    }
}

/// From before the launcher could follow updates.
#[test]
fn two_saved_versions_of_an_app_are_both_kept() {
    let (dir, _) = with_roblox();
    let mut library = saved_library(&dir);
    library.add(Game {
        name: "Roblox new".into(),
        exe: install(&dir, NEW),
        ..Game::default()
    });
    library.save().unwrap();
    open(&dir);
    assert_eq!(saved_names(&dir), ["Doom", "Roblox", "Roblox new"]);
}

#[cfg(not(windows))]
#[test]
#[ignore = "starts Wine's bundled Minesweeper"]
fn play_starts_the_updated_app() {
    let (dir, mut harness) = with_roblox();
    let new = install(&dir, NEW);
    std::fs::copy(
        "/opt/wine-stable/lib/wine/x86_64-windows/winemine.exe",
        &new,
    )
    .unwrap();
    uninstall(&dir, OLD);
    let ctx = harness.ctx.clone();
    harness.state_mut().watch_running_programs(&ctx);
    harness.get_by_label("Play Roblox").click();
    let start = std::time::Instant::now();
    while !is_shown(&harness, "Roblox is running") && start.elapsed().as_secs() < 20 {
        thread::sleep(Duration::from_millis(100));
        harness.step();
    }
    let is_running = is_shown(&harness, "Roblox is running");
    // Wine writes the path in its own way, but this test's folder is in it.
    let folder = dir.path().file_name().unwrap();
    let mut stop = std::process::Command::new("pkill");
    stop.arg("-f").arg(folder).status().unwrap();
    assert!(is_running);
    assert_eq!(saved_game(&dir, "Roblox").exe, new);
}

fn exe(name: &str) -> PathBuf {
    format!("/nowhere/{name}.exe").into()
}

fn info(name: &str) -> GameInfo {
    GameInfo {
        id: 1,
        name: name.into(),
        cover: Some("co1".into()),
        gallery: vec!["sc1".into()],
        ..GameInfo::default()
    }
}

fn reply(harness: &mut Harness<'_, App>, reply: Reply) {
    harness.state_mut().handle_reply(reply);
    harness.run();
}

/// Pretends that IGDB knows this about an app.
fn found(harness: &mut Harness<'_, App>, exe: PathBuf, name: &str, info: Option<GameInfo>) {
    let name = name.to_owned();
    let info = info.map(Box::new);
    reply(harness, Reply::Found { exe, name, info });
}

/// Pretends that this picture was downloaded for an app.
fn downloaded(harness: &mut Harness<'_, App>, exe: PathBuf, id: &str, color: [u8; 3]) {
    let picture = image::RgbImage::from_pixel(100, 140, image::Rgb(color));
    let mut content = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut content, image::ImageFormat::Png)
        .unwrap();
    let folder = &harness.state().game_pictures;
    folder
        .store_as(&picture_file(id), content.get_ref())
        .unwrap();
    reply(harness, Reply::Pictures { exe });
}

/// Receives what the launcher asks of IGDB.
fn listen(harness: &mut Harness<'_, App>) -> Receiver<Request> {
    let (sender, requests) = mpsc::channel();
    let (_, replies) = mpsc::channel();
    harness.state_mut().lookups = Some((sender, replies));
    requests
}

fn finds(requests: &Receiver<Request>) -> Vec<String> {
    let names = requests.try_iter().filter_map(|request| match request {
        Request::Find { name, .. } => Some(name),
        _ => None,
    });
    names.collect()
}

#[test]
fn information_is_filled_in_after_adding() {
    let (dir, mut harness) = unlocked(&[]);
    let requests = listen(&mut harness);
    add(&mut harness, &["/nowhere/Doom.exe"]);
    assert_eq!(finds(&requests), ["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("DOOM")));
    assert_eq!(saved_game(&dir, "DOOM").lookup.info(), Some(&info("DOOM")));
    let request = requests.try_recv().unwrap();
    assert!(
        matches!(&request, Request::Pictures { exe: path, info: wanted }
            if *path == exe("Doom") && **wanted == info("DOOM")),
        "{request:?}"
    );
    downloaded(&mut harness, exe("Doom"), "co1", [200, 80, 40]);
    assert!(harness.state().art[&exe("Doom")].cover.is_some());
}

#[test]
fn an_app_igdb_does_not_know_is_not_looked_up_again() {
    let (dir, mut harness) = unlocked(&["Notes"]);
    found(&mut harness, exe("Notes"), "Notes", None);
    assert_eq!(saved_game(&dir, "Notes").lookup, Lookup::NotFound);
    let requests = listen(&mut harness);
    harness.state().request_missing();
    assert!(finds(&requests).is_empty());
    // Until it gets another name.
    click_on_page(&mut harness, "Edit");
    fill_in(&mut harness, &["Doom"]);
    assert_eq!(finds(&requests), ["Doom"]);
}

#[test]
fn a_name_from_the_exe_is_replaced_but_not_a_chosen_one() {
    let (dir, mut harness) = unlocked(&["Doom", "Quake"]);
    click_on_page(&mut harness, "Edit");
    fill_in(&mut harness, &["My game"]);
    found(&mut harness, exe("Doom"), "My game", Some(info("DOOM")));
    found(&mut harness, exe("Quake"), "Quake", Some(info("QUAKE")));
    assert_eq!(saved_names(&dir), ["My game", "QUAKE"]);
}

#[test]
fn an_answer_for_an_old_name_is_ignored() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    fill_in(&mut harness, &["Quake"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("DOOM")));
    assert!(saved_game(&dir, "Quake").lookup.is_pending());
}

#[test]
fn an_answer_that_comes_after_a_decision_is_ignored() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    let library = &mut harness.state_mut().library;
    library.set_lookup(&exe("Doom"), Lookup::Declined);
    library.save().unwrap();
    found(&mut harness, exe("Doom"), "Doom", Some(info("DOOM")));
    assert_eq!(saved_game(&dir, "Doom").lookup, Lookup::Declined);
}

#[test]
fn an_app_that_updates_during_a_lookup_keeps_its_information() {
    let (dir, mut harness) = with_roblox();
    let new = install(&dir, NEW);
    observe_roblox(&dir, &mut harness, NEW, 10_000);
    harness.state_mut().handle_reply(Reply::Found {
        exe: roblox(&dir, OLD),
        name: "Roblox".into(),
        info: Some(Box::new(info("Roblox"))),
    });
    let game = saved_game(&dir, "Roblox");
    assert_eq!((game.exe, game.lookup.info()), (new, Some(&info("Roblox"))));
}

#[test]
fn a_chosen_picture_stays_after_a_match() {
    let (_dir, mut harness) = with_picture();
    let accent = harness.state().art[&exe("Doom")].accent;
    found(&mut harness, exe("Doom"), "Doom", Some(info("Doom")));
    downloaded(&mut harness, exe("Doom"), "co1", [40, 80, 220]);
    let art = &harness.state().art[&exe("Doom")];
    assert!(art.has_picture);
    assert_eq!(art.accent, accent);
}

#[test]
fn a_game_cover_is_not_shown_as_a_chosen_picture() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("Doom")));
    downloaded(&mut harness, exe("Doom"), "co1", [40, 80, 220]);
    click_on_page(&mut harness, "Edit");
    harness.get_by_label("No picture");
    drop(harness);
    // It is still there after a restart.
    assert!(has_cover(&open(&dir), "Doom"));
}

#[test]
fn a_missing_picture_is_requested_again() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("Doom")));
    downloaded(&mut harness, exe("Doom"), "co1", [40, 80, 220]);
    let requests = listen(&mut harness);
    harness.state().request_missing();
    assert!(matches!(requests.try_recv(), Ok(Request::Pictures { .. })));
    downloaded(&mut harness, exe("Doom"), "sc1", [40, 80, 220]);
    harness.state().request_missing();
    assert!(requests.try_recv().is_err());
}

#[test]
fn connection_problems_are_only_shown_in_admin() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    reply(&mut harness, Reply::Failed(Problem::KeyRefused));
    harness.get_by_label("IGDB did not accept the key. Check it under IGDB key.");
    click(&mut harness, "Apps");
    reply(&mut harness, Reply::Failed(Problem::Unreachable));
    assert!(harness.query_by_label_contains("IGDB").is_none());
}

#[test]
fn admin_shows_a_problem_that_came_up_before() {
    let (dir, mut harness) = launcher(&["Doom"]);
    let _requests = listen(&mut harness);
    open_page(&mut harness, "Doom");
    harness.get_by_label("Looking for information…");
    reply(&mut harness, Reply::Failed(Problem::KeyRefused));
    assert!(!is_shown(&harness, "Looking for information…"));
    let problem = "IGDB did not accept the key. Check it under IGDB key.";
    assert!(!is_shown(&harness, problem));
    unlock(&dir, &mut harness);
    harness.get_by_label(problem);

    // It is over as soon as something works.
    found(&mut harness, exe("Doom"), "Doom", None);
    click(&mut harness, "Apps");
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD]);
    assert!(!is_shown(&harness, problem));
}

#[test]
fn one_confusing_answer_is_not_shown_as_a_problem() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    reply(&mut harness, Reply::Failed(Problem::Confusing));
    assert!(harness.query_by_label_contains("IGDB's").is_none());
    assert!(harness.state().retry_at.is_some());
}

#[test]
fn lookups_are_tried_again_later() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    let requests = listen(&mut harness);
    reply(&mut harness, Reply::Failed(Problem::Unreachable));
    assert!(finds(&requests).is_empty());
    harness.state_mut().retry_at = Some(0.0);
    harness.run();
    assert_eq!(finds(&requests), ["Doom"]);
    harness.run_steps(5);
    assert!(finds(&requests).is_empty());
}

/// Pretends that IGDB now has another cover for the game.
fn with_new_cover() -> GameInfo {
    GameInfo {
        cover: Some("co2".into()),
        summary: "The new season has begun.".into(),
        ..info("DOOM")
    }
}

fn is_there(harness: &Harness<'_, App>, id: &str) -> bool {
    harness.state().game_pictures.contains(&picture_file(id))
}

#[test]
fn a_new_cover_on_igdb_replaces_the_old_one() {
    let (dir, mut harness) = launcher(&["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("DOOM")));
    downloaded(&mut harness, exe("Doom"), "co1", [200, 40, 40]);
    let old_accent = harness.state().art[&exe("Doom")].accent;
    downloaded(&mut harness, exe("Doom"), "co2", [40, 40, 200]);
    reply(&mut harness, Reply::Refreshed(Box::new(with_new_cover())));
    let saved = saved_game(&dir, "DOOM");
    assert_eq!(saved.lookup.info(), Some(&with_new_cover()));
    assert_ne!(harness.state().art[&exe("Doom")].accent, old_accent);
    assert!(!is_there(&harness, "co1") && is_there(&harness, "co2"));
}

#[test]
fn the_old_cover_stays_until_the_new_one_is_there() {
    let (dir, mut harness) = launcher(&["Doom"]);
    let old = info("DOOM");
    found(&mut harness, exe("Doom"), "Doom", Some(old.clone()));
    downloaded(&mut harness, exe("Doom"), "co1", [200, 40, 40]);
    let without_cover = GameInfo {
        cover: None,
        ..with_new_cover()
    };
    for info in [with_new_cover(), without_cover] {
        reply(&mut harness, Reply::Refreshed(Box::new(info)));
        let saved = saved_game(&dir, "DOOM");
        assert_eq!(saved.lookup.info(), Some(&old));
        assert!(is_there(&harness, "co1"));
    }
}

#[test]
fn a_chosen_name_stays_when_information_is_refreshed() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(info("DOOM")));
    downloaded(&mut harness, exe("Doom"), "co2", [40, 40, 200]);
    click_on_page(&mut harness, "Edit");
    // This is also the name in the .exe.
    fill_in(&mut harness, &["Doom"]);
    reply(&mut harness, Reply::Refreshed(Box::new(with_new_cover())));
    let saved = saved_game(&dir, "Doom");
    assert_eq!(saved.lookup.info(), Some(&with_new_cover()));
}

#[test]
fn pictures_for_a_game_that_is_gone_are_deleted() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    downloaded(&mut harness, exe("Doom"), "co2", [40, 40, 200]);
    reply(&mut harness, Reply::Refreshed(Box::new(with_new_cover())));
    assert!(!is_there(&harness, "co2"));
}

#[test]
fn information_is_refreshed_every_day() {
    let (_dir, mut harness) = launcher(&["Doom", "Doom Demo", "Quake", "Notes"]);
    let mut quake = info("Quake");
    quake.id = 2;
    for (name, info) in [
        ("Doom", info("DOOM")),
        ("Doom Demo", info("DOOM")),
        ("Quake", quake),
    ] {
        found(&mut harness, exe(name), name, Some(info));
    }
    let requests = listen(&mut harness);
    harness.state_mut().refresh_at = Some(0);
    harness.run_steps(5);
    let refreshed: Vec<_> = requests
        .try_iter()
        .filter_map(|request| match request {
            Request::Refresh(ids) => Some(ids),
            _ => None,
        })
        .collect();
    assert_eq!(refreshed, [[1, 2]]);
    let next = harness.state().refresh_at.unwrap() - playtime::now();
    assert!((86_000..=86_400).contains(&next), "{next}");
}

#[test]
fn removing_an_app_spares_pictures_others_use() {
    let (_dir, mut harness) = unlocked(&["Doom", "Quake"]);
    let mut quake = info("Quake");
    quake.cover = Some("co2".into());
    for (name, info) in [("Doom", info("Doom")), ("Quake", quake)] {
        let cover = info.cover.clone().unwrap();
        found(&mut harness, exe(name), name, Some(info));
        downloaded(&mut harness, exe(name), &cover, [40, 80, 220]);
        downloaded(&mut harness, exe(name), "sc1", [40, 80, 220]);
    }
    let is_kept = |harness: &Harness<'_, App>| {
        ["co1.jpg", "co2.jpg", "sc1.jpg"].map(|file| harness.state().game_pictures.contains(file))
    };
    click_on_page(&mut harness, "Remove");
    click(&mut harness, "Remove app");
    assert_eq!(is_kept(&harness), [false, true, true]);
    click_on_page(&mut harness, "Remove");
    click(&mut harness, "Remove app");
    assert_eq!(is_kept(&harness), [false; 3]);
}

#[test]
fn pictures_that_arrive_before_a_removal_is_confirmed_are_deleted() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Remove");
    found(&mut harness, exe("Doom"), "Doom", Some(info("Doom")));
    downloaded(&mut harness, exe("Doom"), "co1", [40, 80, 220]);
    click(&mut harness, "Remove app");
    assert!(!harness.state().game_pictures.contains("co1.jpg"));
}

#[test]
fn the_key_can_be_saved_and_removed() {
    let (dir, mut harness) = unlocked(&[]);
    let saved = || Key::load(&dir.path().join("igdb-key.json"));
    click(&mut harness, "IGDB key");
    fill_in(&mut harness, &[" my-id ", "my-secret"]);
    harness.get_by_label("IGDB key saved.");
    let key = saved().unwrap();
    assert_eq!(
        (key.client_id.as_str(), key.client_secret.as_str()),
        ("my-id", "my-secret")
    );

    click(&mut harness, "IGDB key");
    let Some(Dialog::IgdbKey(form)) = &mut harness.state_mut().dialog else {
        panic!("the dialog is not open");
    };
    assert!(form.key == key);
    form.key = Key::default();
    harness.run();
    click(&mut harness, "Save key");
    harness.get_by_label("IGDB key removed.");
    assert!(saved().is_none());
}

#[test]
fn half_a_key_cannot_be_saved() {
    let (dir, mut harness) = unlocked(&[]);
    click(&mut harness, "IGDB key");
    fill_in(&mut harness, &["my-id"]);
    click(&mut harness, "Save key");
    harness.get_by_label("Save key");
    assert!(!dir.path().join("igdb-key.json").exists());
}

fn full_info(pictures: usize) -> GameInfo {
    let list = |values: &[&str]| values.iter().map(|value| (*value).into()).collect();
    GameInfo {
        id: 11,
        name: "Roblox".into(),
        summary: "Create your own games.".into(),
        genres: list(&["Adventure", "Simulator"]),
        publishers: list(&["Seller"]),
        developers: list(&["Maker"]),
        released: Some(1_157_068_800),
        platforms: list(&["PC", "Xbox One"]),
        links: vec![Link {
            name: "Official Website".into(),
            url: "https://example.com".into(),
        }],
        url: "https://www.igdb.com/games/roblox".into(),
        cover: Some("co1".into()),
        banner: Some("ar1".into()),
        gallery: (1..=pictures).map(|n| format!("sc{n}")).collect(),
    }
}

/// The page of an app that IGDB knows everything about.
fn with_information(info: GameInfo) -> (TempDir, Harness<'static, App>) {
    let (dir, mut harness) = launcher(&["Roblox"]);
    for (number, id) in info.pictures().into_iter().enumerate() {
        let color = [20 * number as u8, 80, 120];
        downloaded(&mut harness, exe("Roblox"), id, color);
    }
    found(&mut harness, exe("Roblox"), "Roblox", Some(info));
    open_page(&mut harness, "Roblox");
    load_pictures(&mut harness);
    (dir, harness)
}

/// Waits for the thread that reads the pictures of the page.
fn load_pictures(harness: &mut Harness<'_, App>) {
    let start = std::time::Instant::now();
    while harness.state().page.as_ref().unwrap().is_loading() {
        assert!(start.elapsed().as_secs() < 10, "the pictures did not load");
        thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    harness.run();
}

#[test]
fn a_page_shows_the_information() {
    let (_dir, harness) = with_information(full_info(2));
    for text in [
        "Create your own games.",
        "Details",
        "Genres",
        "Publisher",
        "Seller",
        "Developer",
        "Maker",
        "Release Date",
        "September 1, 2006",
        "Platforms",
        "PC, Xbox One",
        "Links",
        "Official Website",
        "Game metadata by",
        "IGDB",
    ] {
        assert!(is_shown(&harness, text), "{text}");
    }
    // Under the name, and in the details.
    let genres = harness.query_all_by_label("Adventure, Simulator");
    assert_eq!(genres.count(), 2);
}

#[test]
fn missing_information_leaves_no_empty_rows() {
    let info = GameInfo {
        id: 1,
        name: "Roblox".into(),
        ..GameInfo::default()
    };
    let (_dir, harness) = with_information(info);
    harness.get_by_label("IGDB");
    for row in [
        "Genres",
        "Publisher",
        "Developer",
        "Release Date",
        "Platforms",
        "Links",
    ] {
        assert!(!is_shown(&harness, row), "{row}");
    }
    assert!(harness.query_by_label_contains("Picture").is_none());
}

#[test]
fn an_app_without_a_match_shows_only_play() {
    let (_dir, mut harness) = launcher(&["Notes"]);
    found(&mut harness, exe("Notes"), "Notes", None);
    let _requests = listen(&mut harness);
    open_page(&mut harness, "Notes");
    harness.get_by_label("Play Notes");
    assert!(!is_shown(&harness, "Details"));
    assert!(!is_shown(&harness, "Looking for information…"));
}

#[test]
fn a_page_says_when_information_is_on_its_way() {
    let (_dir, mut harness) = launcher(&["Doom"]);
    open_page(&mut harness, "Doom");
    assert!(!is_shown(&harness, "Looking for information…"));
    let _requests = listen(&mut harness);
    harness.run();
    harness.get_by_label("Looking for information…");
    found(&mut harness, exe("Doom"), "Doom", Some(full_info(0)));
    assert!(!is_shown(&harness, "Looking for information…"));
    harness.get_by_label("Details");
}

fn shown_picture(harness: &Harness<'_, App>) -> usize {
    harness.state().page.as_ref().unwrap().shown
}

#[test]
fn screenshots_can_be_chosen_with_mouse_and_arrows() {
    let (_dir, mut harness) = with_information(full_info(3));
    assert_eq!(shown_picture(&harness), 0);
    click(&mut harness, "Picture 3 of 3");
    assert_eq!(shown_picture(&harness), 2);
    for (key, shown) in [
        (egui::Key::ArrowRight, 2), // Stops at the last one.
        (egui::Key::ArrowLeft, 1),
        (egui::Key::ArrowLeft, 0),
        (egui::Key::ArrowLeft, 0),
        (egui::Key::ArrowRight, 1),
    ] {
        harness.key_press(key);
        harness.run();
        assert_eq!(shown_picture(&harness), shown);
    }
}

#[test]
fn pictures_that_arrive_later_appear_on_the_open_page() {
    let (_dir, mut harness) = launcher(&["Roblox"]);
    open_page(&mut harness, "Roblox");
    found(&mut harness, exe("Roblox"), "Roblox", Some(full_info(2)));
    assert!(harness.query_by_label_contains("Picture").is_none());
    downloaded(&mut harness, exe("Roblox"), "sc2", [40, 80, 120]);
    load_pictures(&mut harness);
    harness.get_by_label("Picture 1 of 1");
    downloaded(&mut harness, exe("Roblox"), "sc1", [40, 80, 120]);
    load_pictures(&mut harness);
    harness.get_by_label("Picture 2 of 2");
}

#[test]
fn a_damaged_picture_is_left_out() {
    let (dir, mut harness) = with_information(full_info(2));
    std::fs::write(dir.path().join("igdb/sc1.jpg"), "damaged").unwrap();
    click(&mut harness, "Back to library");
    open_page(&mut harness, "Roblox");
    load_pictures(&mut harness);
    harness.get_by_label("Picture 1 of 1");
}

#[test]
fn play_is_on_the_right_of_the_screenshot() {
    let (_dir, harness) = with_information(full_info(2));
    let play = harness.get_by_label("Play Roblox").rect();
    let picture = harness.get_by_label("Screenshot").rect();
    let details = harness.get_by_label("Details").rect();
    assert!(play.left() > picture.right(), "{play} {picture}");
    assert!((play.top() - picture.top()).abs() < 1.0, "{play} {picture}");
    assert!(details.top() > play.bottom(), "{details}");
    let ratio = picture.width() / picture.height();
    assert!((ratio - 16.0 / 9.0).abs() < 0.01, "{picture}");
}

#[test]
fn a_long_page_works_in_the_smallest_window() {
    let mut info = full_info(10);
    info.summary = "A long story. ".repeat(150);
    info.platforms = (0..25).map(|n| format!("Platform {n}")).collect();
    info.publishers = vec!["Unpronounceable".repeat(8)];
    let (dir, mut harness) = with_information(info);
    set_password(&dir);
    click(&mut harness, "Admin");
    fill_in(&mut harness, &[PASSWORD]);
    harness.set_size(Vec2::from(MIN_WINDOW_SIZE));
    harness.run();
    let page = [
        "Back to library",
        "Play Roblox",
        "No playtime yet",
        "Edit",
        "Remove",
    ];
    assert_fits(&harness, &page);
    let window = harness.ctx.content_rect();
    let publisher = "Unpronounceable".repeat(8);
    for text in [
        "A long story.",
        "Platform 24",
        &publisher,
        "Game metadata by",
    ] {
        let rect = harness.get_by_label_contains(text).rect();
        assert!(
            rect.left() >= 208.0 && rect.right() <= window.right(),
            "{rect}"
        );
    }
}

fn doom(id: u64, year: i64) -> GameInfo {
    GameInfo {
        id,
        name: "DOOM".into(),
        released: Some((year - 1970) * 31_557_600 + 86_400),
        gallery: vec![format!("sc{id}")],
        ..GameInfo::default()
    }
}

/// The open Edit dialog of an app that was matched with the wrong Doom.
fn with_wrong_match() -> (TempDir, Harness<'static, App>, Receiver<Request>) {
    let (dir, mut harness) = unlocked(&["Doom"]);
    found(&mut harness, exe("Doom"), "Doom", Some(doom(1, 1993)));
    downloaded(&mut harness, exe("Doom"), "sc1", [40, 80, 120]);
    let requests = listen(&mut harness);
    click_on_page(&mut harness, "Edit");
    (dir, harness, requests)
}

fn search(harness: &mut Harness<'_, App>, requests: &Receiver<Request>, games: Vec<GameInfo>) {
    click(harness, "Search");
    let Ok(Request::Search(text)) = requests.try_recv() else {
        panic!("nothing was searched for");
    };
    let games = Ok(games);
    reply(harness, Reply::Candidates { text, games });
}

#[test]
fn another_game_can_be_picked() {
    let (dir, mut harness, requests) = with_wrong_match();
    harness.get_by_label("DOOM (1993)");
    search(&mut harness, &requests, vec![doom(1, 1993), doom(2, 2016)]);
    click(&mut harness, "DOOM (2016)");
    click(&mut harness, "Save changes");
    assert_eq!(saved_game(&dir, "DOOM").lookup.info(), Some(&doom(2, 2016)));
    assert!(matches!(
        requests.try_recv(),
        Ok(Request::Pictures { info, .. }) if info.id == 2
    ));
    assert!(!harness.state().game_pictures.contains("sc1.jpg"));
}

#[test]
fn no_match_can_be_chosen_and_stays() {
    let (dir, mut harness, requests) = with_wrong_match();
    click(&mut harness, "No match");
    click(&mut harness, "Save changes");
    assert!(!is_shown(&harness, "Details"));
    assert!(!harness.state().game_pictures.contains("sc1.jpg"));
    click(&mut harness, "Edit");
    fill_in(&mut harness, &["Doom again"]);
    harness.state().request_missing();
    assert!(requests.try_recv().is_err());
    drop(harness);
    let harness = open(&dir);
    assert_eq!(
        harness.state().selected_game().unwrap().lookup,
        Lookup::Declined
    );
}

#[test]
fn a_name_edited_in_the_same_dialog_wins() {
    let (dir, mut harness, requests) = with_wrong_match();
    harness.event(egui::Event::Text("My Doom".into()));
    harness.run();
    search(&mut harness, &requests, vec![doom(2, 2016)]);
    click(&mut harness, "DOOM (2016)");
    click(&mut harness, "Save changes");
    assert_eq!(saved_game(&dir, "My Doom").lookup.info().unwrap().id, 2);
}

#[test]
fn a_name_that_arrives_during_editing_is_kept() {
    let (dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    found(&mut harness, exe("Doom"), "Doom", Some(doom(2, 2016)));
    click(&mut harness, "Save changes");
    assert_eq!(saved_names(&dir), ["DOOM"]);
}

#[test]
fn a_choice_is_forgotten_when_it_is_no_longer_listed() {
    let (dir, mut harness, requests) = with_wrong_match();
    search(&mut harness, &requests, vec![doom(2, 2016)]);
    click(&mut harness, "DOOM (2016)");
    search(&mut harness, &requests, vec![doom(3, 2020)]);
    click(&mut harness, "Save changes");
    assert_eq!(saved_game(&dir, "DOOM").lookup.info(), Some(&doom(1, 1993)));
}

#[test]
fn enter_in_the_search_does_not_save() {
    let (dir, mut harness, requests) = with_wrong_match();
    harness.get_by_label("Search IGDB").focus();
    harness.run();
    fill_in(&mut harness, &[" Eternal"]);
    harness.get_by_label("Save changes");
    let request = requests.try_recv();
    assert!(
        matches!(&request, Ok(Request::Search(text)) if text.contains("Eternal")),
        "{request:?}"
    );
    assert_eq!(saved_names(&dir), ["DOOM"]);
}

#[test]
fn late_search_results_are_ignored() {
    let (_dir, mut harness, requests) = with_wrong_match();
    search(&mut harness, &requests, vec![doom(2, 2016)]);
    let text = "Another search".to_owned();
    let games = Ok(vec![doom(3, 2020)]);
    reply(&mut harness, Reply::Candidates { text, games });
    harness.get_by_label("DOOM (2016)");
    assert!(!is_shown(&harness, "DOOM (2020)"));
}

#[test]
fn a_search_without_results_says_so() {
    let (_dir, mut harness, requests) = with_wrong_match();
    search(&mut harness, &requests, Vec::new());
    harness.get_by_label("Nothing found. Try another name.");
    click(&mut harness, "Search");
    harness.get_by_label("Searching…");
    let text = "DOOM".to_owned();
    let games = Err(Problem::KeyRefused);
    reply(&mut harness, Reply::Candidates { text, games });
    harness.get_by_label("IGDB did not accept the key. Check it under IGDB key.");
}

#[test]
fn searching_needs_a_key() {
    let (_dir, mut harness) = unlocked(&["Doom"]);
    click_on_page(&mut harness, "Edit");
    harness.get_by_label("Enter an IGDB key first.");
    assert!(!is_shown(&harness, "Search"));
}

#[test]
fn cancelling_keeps_the_match() {
    let (dir, mut harness, _requests) = with_wrong_match();
    click(&mut harness, "No match");
    click(&mut harness, "Cancel");
    assert_eq!(saved_game(&dir, "DOOM").lookup.info(), Some(&doom(1, 1993)));
}

/// How well text can be read on a background.
fn contrast(text: Color32, background: f32) -> f32 {
    (luminance(text) + 0.05) / (background + 0.05)
}

fn pixel_luminance(window: &image::RgbaImage, x: u32, y: u32) -> f32 {
    let [red, green, blue, _] = window.get_pixel(x, y).0;
    luminance(Color32::from_rgb(red, green, blue))
}

/// Even with the worst possible picture.
#[test]
#[ignore = "needs a graphics card"]
fn text_is_readable_on_a_white_picture() {
    let names = ["Aa", "Bb", "Cc", "Dd", "Ee", "Ff"];
    let (dir, mut harness) = unlocked(&names);
    click_on_page(&mut harness, "Edit");
    pick_picture(&mut harness, &picture(&dir, [255; 3]));
    click(&mut harness, "Save changes");
    // The text is light, so the darkest pixel belongs to the background.
    let check = |harness: &mut Harness<'_, App>, texts: &[(&str, Rect, Color32)]| {
        harness.run_steps(20);
        let window = harness.render().unwrap();
        for (label, area, color) in texts {
            let area = area.shrink(4.0);
            let background = (area.top() as u32..area.bottom() as u32)
                .flat_map(|y| (area.left() as u32..area.right() as u32).map(move |x| (x, y)))
                .map(|(x, y)| pixel_luminance(&window, x, y))
                .fold(1.0, f32::min);
            let contrast = contrast(*color, background);
            assert!(contrast >= 4.5, "{label}: {contrast}");
        }
    };
    let text = |harness: &Harness<'_, App>, label: &'static str, color| {
        (label, harness.get_by_label(label).rect(), color)
    };
    let page = [
        text(&harness, "Remove", TEXT),
        text(&harness, "Change password", TEXT),
        text(&harness, "No playtime yet", TEXT.gamma_multiply(0.85)),
    ];
    check(&mut harness, &page);

    click(&mut harness, "Back to library");
    let mut name = harness.get_by_label("Select Ff").rect();
    name.min.y = name.max.y - 18.0;
    check(&mut harness, &[("app name", name, theme::MUTED)]);
}

#[test]
#[ignore = "needs a graphics card"]
fn text_is_readable_on_a_white_banner() {
    let (dir, mut harness) = launcher(&["Roblox"]);
    for id in ["co1", "ar1", "sc1"] {
        downloaded(&mut harness, exe("Roblox"), id, [255; 3]);
    }
    found(&mut harness, exe("Roblox"), "Roblox", Some(full_info(1)));
    unlock(&dir, &mut harness);
    open_page(&mut harness, "Roblox");
    load_pictures(&mut harness);
    harness.run_steps(20);
    let window = harness.render().unwrap();
    let genres = harness
        .query_all_by_label("Adventure, Simulator")
        .next()
        .unwrap()
        .rect();
    let light = TEXT.gamma_multiply(0.85);
    for (label, area, color) in [
        ("back", harness.get_by_label("Back to library").rect(), TEXT),
        ("name", harness.get_by_label("Roblox").rect(), TEXT),
        ("genres", genres, light),
        (
            "playtime",
            harness.get_by_label("No playtime yet").rect(),
            light,
        ),
        (
            "summary",
            harness.get_by_label("Create your own games.").rect(),
            TEXT,
        ),
    ] {
        // Right next to the text, there is nothing but the background.
        let x = area.left() as u32 - 3;
        let background = (area.top() as u32..area.bottom() as u32)
            .map(|y| pixel_luminance(&window, x, y))
            .fold(0.0, f32::max);
        let contrast = contrast(color, background);
        assert!(contrast >= 4.5, "{label}: {contrast}");
    }
}

/// Draws the window to `target/preview.png`, for looking at the design.
#[test]
#[ignore = "writes a preview image; needs Wine's bundled programs"]
fn preview() {
    let (_dir, mut harness) = unlocked(&["Homemade", "A game with a really long name in it"]);
    let programs = ["regedit", "wordpad", "winemine", "notepad", "iexplore"];
    let paths = programs.map(|p| format!("/opt/wine-stable/lib/wine/x86_64-windows/{p}.exe"));
    add(&mut harness, &paths.each_ref().map(String::as_str));
    let output = concat!(env!("CARGO_MANIFEST_DIR"), "/target/preview.png");
    harness.render().unwrap().save(output).unwrap();
}

/// Draws a page to `target/preview-page.png` and, in the smallest window, to
/// `target/preview-small-page.png`.
#[test]
#[ignore = "writes preview images; needs a graphics card"]
fn preview_page() {
    let mut info = full_info(9);
    info.summary = "Roblox is a massively multiplayer online platform marketed toward creators \
        and players of all ages. It allows users to create their own virtual games using a \
        variety of objects, which they and others can enter and socialize in."
        .into();
    info.platforms = ["PC (Microsoft Windows)", "Xbox One", "Android", "iOS"]
        .map(String::from)
        .into();
    let links = [
        "Official Website",
        "Facebook",
        "Twitter",
        "YouTube",
        "Reddit",
    ];
    info.links = links
        .map(|name| Link {
            name: name.into(),
            url: "https://example.com".into(),
        })
        .into();
    let (dir, mut harness) = launcher(&["Roblox"]);
    std::fs::create_dir(dir.path().join("igdb")).unwrap();
    for (number, id) in info.pictures().into_iter().enumerate() {
        let (width, height) = if number == 0 { (264, 374) } else { (640, 360) };
        let picture = image::RgbImage::from_fn(width, height, |x, y| {
            let wave = ((x + y * number as u32) / 20 % 2 * 70) as u8;
            image::Rgb([wave + 90, (x * 200 / width) as u8, (y * 200 / height) as u8])
        });
        picture
            .save(dir.path().join("igdb").join(picture_file(id)))
            .unwrap();
    }
    found(&mut harness, exe("Roblox"), "Roblox", Some(info));
    reply(&mut harness, Reply::Pictures { exe: exe("Roblox") });
    unlock(&dir, &mut harness);
    open_page(&mut harness, "Roblox");
    load_pictures(&mut harness);
    for (name, size) in [
        ("preview-page", [1200.0, 720.0]),
        ("preview-small-page", MIN_WINDOW_SIZE),
    ] {
        harness.set_size(Vec2::from(size));
        harness.run_steps(20);
        let output = format!("{}/target/{name}.png", env!("CARGO_MANIFEST_DIR"));
        harness.render().unwrap().save(output).unwrap();
    }
    harness.set_size(Vec2::from([1200.0, 720.0]));
    let requests = listen(&mut harness);
    harness.run();
    click(&mut harness, "Edit");
    let mut games = vec![doom(1, 1993), doom(2, 2016)];
    games[1].platforms = vec!["PC (Microsoft Windows)".into(), "Xbox One".into()];
    search(&mut harness, &requests, games);
    let output = concat!(env!("CARGO_MANIFEST_DIR"), "/target/preview-edit.png");
    harness.render().unwrap().save(output).unwrap();
}

//! The part of the Edit dialog where the game on IGDB is chosen.

use eframe::egui::{Button, Key, Margin, RichText, Role, TextEdit, Ui, WidgetInfo, vec2};

use super::dialogs::choice_button;
use crate::{
    igdb::Problem,
    info::{GameInfo, Lookup},
    theme::{BUTTON_HEIGHT, MUTED, PROBLEM},
};

pub struct MatchField {
    pub change: MatchChange,
    text: String,
    search: Search,
}

/// What saving the dialog does to the match.
#[derive(Default)]
pub enum MatchChange {
    #[default]
    Keep,
    Decline,
    Use(Box<GameInfo>),
}

enum Search {
    NotStarted,
    /// Waits for the results for this text.
    Running(String),
    Done(Result<Vec<GameInfo>, Problem>),
}

impl MatchField {
    pub fn new(name: &str) -> Self {
        Self {
            change: MatchChange::Keep,
            text: name.to_owned(),
            search: Search::NotStarted,
        }
    }

    pub fn receive(&mut self, text: &str, games: Result<Vec<GameInfo>, Problem>) {
        if matches!(&self.search, Search::Running(expected) if expected == text) {
            self.search = Search::Done(games);
        }
    }

    /// Returns what to search for, when the user wants that.
    pub fn show(&mut self, ui: &mut Ui, current: &Lookup, has_key: bool) -> Option<String> {
        ui.label("Information from IGDB");
        let started = if has_key {
            self.search_field(ui)
        } else {
            let hint = "Enter an IGDB key first.";
            ui.label(RichText::new(hint).color(MUTED));
            false
        };
        ui.add_space(2.0);
        let current_info = current.info();
        if let Some(info) = current_info {
            let is_chosen = matches!(self.change, MatchChange::Keep);
            if game_choice(ui, info, is_chosen) {
                self.change = MatchChange::Keep;
            }
        }
        match &self.search {
            Search::NotStarted => {}
            Search::Running(_) => {
                ui.label(RichText::new("Searching…").color(MUTED));
            }
            Search::Done(Err(problem)) => {
                ui.label(RichText::new(problem.to_string()).color(PROBLEM));
            }
            Search::Done(Ok(games)) if games.is_empty() => {
                let hint = "Nothing found. Try another name.";
                ui.label(RichText::new(hint).color(MUTED));
            }
            Search::Done(Ok(games)) => {
                for game in games {
                    // The current one is already at the top.
                    if current_info.is_some_and(|current| current.id == game.id) {
                        continue;
                    }
                    let is_chosen =
                        matches!(&self.change, MatchChange::Use(chosen) if chosen.id == game.id);
                    if game_choice(ui, game, is_chosen) {
                        self.change = MatchChange::Use(Box::new(game.clone()));
                    }
                }
            }
        }
        let is_declined = match self.change {
            MatchChange::Keep => matches!(current, Lookup::NotFound | Lookup::Declined),
            MatchChange::Decline => true,
            MatchChange::Use(_) => false,
        };
        if choice_button(ui, "No match", "No match", is_declined).clicked() {
            self.change = MatchChange::Decline;
        }

        if !started {
            return None;
        }
        if matches!(self.change, MatchChange::Use(_)) {
            // It is no longer listed.
            self.change = MatchChange::Keep;
        }
        let text = self.text.trim().to_owned();
        self.search = Search::Running(text.clone());
        Some(text)
    }

    fn search_field(&mut self, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            let button_width = 84.0;
            let width = ui.available_width() - button_width - ui.spacing().item_spacing.x;
            let field = TextEdit::singleline(&mut self.text)
                .desired_width(width - 16.0)
                .margin(Margin::symmetric(8, 6));
            let field = ui.add(field);
            field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Search IGDB"));
            let submitted = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let button = Button::new("Search").min_size(vec2(button_width, BUTTON_HEIGHT - 4.0));
            let is_filled = !self.text.trim().is_empty();
            let clicked = ui.add_enabled(is_filled, button).clicked();
            clicked || (submitted && is_filled)
        })
        .inner
    }
}

/// Returns whether it was chosen.
fn game_choice(ui: &mut Ui, game: &GameInfo, is_chosen: bool) -> bool {
    let title = game.title_with_year();
    let label = match game.platforms.as_slice() {
        [] => title,
        platforms => format!("{title}, {}", platforms.join(", ")),
    };
    choice_button(ui, &label, &label, is_chosen).clicked()
}

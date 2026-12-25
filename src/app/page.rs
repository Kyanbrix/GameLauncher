//! The page of a single app.

use std::path::PathBuf;

use eframe::egui::{
    Align, Button, FontId, Label, Layout, PointerButton, RichText, ScrollArea, Sense, Ui,
    UiBuilder, Vec2, vec2,
};

use super::{
    Action, App, Tab,
    widgets::{PLAY_BUTTON_HEIGHT, cover, play_button},
};
use crate::{
    library::Game,
    playtime,
    theme::{BUTTON_HEIGHT, TEXT, title_font},
};

const COVER_SIZE: Vec2 = vec2(100.0, 140.0);
/// The column with the Play button.
const SIDE_WIDTH: f32 = 300.0;
const COLUMN_GAP: f32 = 24.0;
/// With less room, the columns are put below each other.
const TWO_COLUMNS_WIDTH: f32 = 760.0;

/// The app whose page is open.
pub struct Page {
    pub exe: PathBuf,
    opened_at: f64,
}

pub enum PageAction {
    Back,
    Perform(Action),
}

impl App {
    pub(super) fn open_page(&mut self, exe: PathBuf) {
        let opened_at = self.ctx.input(|input| input.time);
        self.page = Some(Page { exe, opened_at });
    }

    pub(super) fn page_game(&self) -> Option<&Game> {
        let page = self.page.as_ref()?;
        self.library.games().iter().find(|g| g.exe == page.exe)
    }

    /// Follows a click on the page, unless it is the second one of a double-click
    /// that began in the library. That plays the app, wherever it lands.
    pub(super) fn handle_page_action(&mut self, ui: &Ui, action: Option<PageAction>) {
        let Some(page) = &self.page else { return };
        let options = ui.ctx().options(|options| options.input_options);
        let longest = options.max_double_click_delay;
        let (time, is_double) = ui.input(|input| {
            let is_double = input.pointer.button_double_clicked(PointerButton::Primary);
            (input.time, is_double)
        });
        let action = if time - page.opened_at < longest {
            is_double.then_some(PageAction::Perform(Action::Play))
        } else {
            action
        };
        match action {
            None => {}
            Some(PageAction::Back) => self.close_page(),
            Some(PageAction::Perform(action)) => {
                if let Some(game) = self.page_game().cloned() {
                    self.perform(action, &game);
                }
            }
        }
    }

    pub(super) fn close_page(&mut self) {
        if let Some(page) = self.page.take() {
            self.select(page.exe);
        }
    }

    pub(super) fn show_page(&self, ui: &mut Ui, game: &Game) -> Option<PageAction> {
        let mut action = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.page_title(ui, game);
            ui.add_space(COLUMN_GAP);
            if ui.available_width() < TWO_COLUMNS_WIDTH {
                action = self.controls(ui, game);
                return;
            }
            let area = ui.available_rect_before_wrap();
            let mut side = area;
            side.min.x = side.max.x - SIDE_WIDTH;
            let mut side = ui.new_child(UiBuilder::new().max_rect(side));
            action = self.controls(&mut side, game);
            // The page ends where the longer column does.
            ui.advance_cursor_after_rect(side.min_rect());
        });
        action
    }

    fn page_title(&self, ui: &mut Ui, game: &Game) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let (area, _) = ui.allocate_exact_size(COVER_SIZE, Sense::hover());
            let art = self.art.get(&game.exe).unwrap_or(&self.empty_art);
            cover(ui, area, game, art, 0.0);

            let size = vec2(ui.available_width(), COVER_SIZE.y);
            let layout = Layout::bottom_up(Align::Min);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.add_space(6.0);
                let name = RichText::new(&game.name).font(title_font(46.0)).color(TEXT);
                ui.add(Label::new(name).truncate().selectable(false));
            });
        });
    }

    fn controls(&self, ui: &mut Ui, game: &Game) -> Option<PageAction> {
        let mut action = None;
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        let state = self.state_of(game);
        let width = ui.available_width();
        let size = vec2(width, PLAY_BUTTON_HEIGHT);
        if play_button(ui, &game.name, self.scene().accent, state, size).clicked() {
            action = Some(Action::Play);
        }
        let is_running = self.running.contains(&game.exe);
        let playtime = playtime::describe(game, is_running, playtime::now());
        let playtime = RichText::new(playtime)
            .font(FontId::proportional(16.0))
            .color(TEXT.gamma_multiply(0.85));
        ui.add(Label::new(playtime).selectable(false));
        if matches!(self.tab, Tab::Admin) {
            ui.horizontal(|ui| {
                let size = vec2((width - 8.0) / 2.0, BUTTON_HEIGHT);
                if ui.add(Button::new("Edit").min_size(size)).clicked() {
                    action = Some(Action::Edit);
                }
                if ui.add(Button::new("Remove").min_size(size)).clicked() {
                    action = Some(Action::Remove);
                }
            });
        }
        action.map(PageAction::Perform)
    }
}

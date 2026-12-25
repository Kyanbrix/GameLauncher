//! The dialogs of the Admin tab.

use std::path::PathBuf;

use eframe::egui::{
    self, Button, Color32, Frame, Id, Key, Margin, Modal, ModalResponse, Response, RichText, Role,
    ScrollArea, TextEdit, Ui, WidgetInfo,
    text::{CCursor, CCursorRange},
    vec2,
};

use super::{
    App, View,
    artwork_field::ArtworkField,
    key_form::KeyForm,
    match_field::{MatchChange, MatchField},
};
use crate::{
    igdb::Request,
    library::Game,
    password_form::{Outcome, PasswordForm},
    theme::{BUTTON_HEIGHT, INK, MUTED, PROBLEM, TEXT, title_font},
};

pub enum Dialog {
    EditGame {
        exe: PathBuf,
        /// The name when the dialog was opened.
        old_name: String,
        name: NameField,
        section: Option<String>,
        artwork: ArtworkField,
        game_match: MatchField,
    },
    RemoveGame(Game),
    EditSection {
        /// The section to rename, or `None` to add one.
        old_name: Option<String>,
        name: NameField,
        name_is_taken: bool,
    },
    DeleteSection(String),
    ChangePassword(PasswordForm),
    IgdbKey(KeyForm),
}

pub struct NameField {
    text: String,
    just_opened: bool,
}

/// What the user chose in a dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Confirm,
    Cancel,
}

impl Dialog {
    pub fn edit_game(game: &Game) -> Self {
        Self::EditGame {
            exe: game.exe.clone(),
            old_name: game.name.clone(),
            name: NameField::new(&game.name),
            section: game.section.clone(),
            artwork: ArtworkField::default(),
            game_match: MatchField::new(&game.name),
        }
    }

    pub fn add_section() -> Self {
        Self::EditSection {
            old_name: None,
            name: NameField::new(""),
            name_is_taken: false,
        }
    }

    pub fn rename_section(name: &str) -> Self {
        Self::EditSection {
            old_name: Some(name.to_owned()),
            name: NameField::new(name),
            name_is_taken: false,
        }
    }
}

impl App {
    pub(super) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let stays_open = match &mut dialog {
            Dialog::EditGame {
                exe,
                old_name,
                name,
                section,
                artwork,
                game_match,
            } => {
                let art = self.art.get(exe).unwrap_or(&self.empty_art);
                let sections = self.library.sections();
                let game = self.library.games().iter().find(|g| g.exe == *exe);
                let lookup = game.map(|game| game.lookup.clone()).unwrap_or_default();
                let has_key = self.lookups.is_some();
                let mut search = None;
                let choice = edit_game(ctx, name, |ui| {
                    artwork.show(ui, art);
                    ui.add_space(8.0);
                    search = game_match.show(ui, &lookup, has_key);
                    ui.add_space(8.0);
                    section_field(ui, section, sections);
                });
                if let Some(text) = search {
                    self.request(Request::Search(text));
                }
                if choice == Some(Choice::Confirm) {
                    // IGDB may have changed the name in the meantime.
                    let is_renamed = *old_name != name.text.trim();
                    if is_renamed {
                        self.library.rename(exe, &name.text);
                    }
                    self.library.move_to_section(exe, section.as_deref());
                    self.save_with_artwork(ctx, exe, &artwork.change);
                    match std::mem::take(&mut game_match.change) {
                        MatchChange::Keep if is_renamed => self.look_up_exe(exe),
                        MatchChange::Keep => {}
                        MatchChange::Decline => self.decline_match(exe),
                        MatchChange::Use(info) => self.set_info(exe, *info, !is_renamed),
                    }
                }
                choice.is_none()
            }
            Dialog::RemoveGame(game) => {
                let title = format!("Remove {}?", game.name);
                let hint =
                    "The app itself stays on your PC. Its playtime and picture are deleted here.";
                let choice = confirm(ctx, &title, hint, "Remove app");
                if choice == Some(Choice::Confirm) {
                    // Its information can have arrived after the dialog was opened.
                    let info = self.library.games().iter().find(|g| g.exe == game.exe);
                    let info = info.and_then(|game| game.lookup.info()).cloned();
                    self.library.remove(&game.exe);
                    self.art.remove(&game.exe);
                    self.page = None;
                    self.leave_hidden_view();
                    self.report(format!("Removed {}.", game.name));
                    if self.save() {
                        if let Some(picture) = &game.artwork {
                            self.artwork.delete(picture);
                        }
                        if let Some(info) = &info {
                            self.delete_unused_pictures(info);
                        }
                    }
                }
                choice.is_none()
            }
            Dialog::EditSection {
                old_name,
                name,
                name_is_taken,
            } => match edit_section(ctx, old_name.is_some(), name, *name_is_taken) {
                Some(Choice::Confirm) => {
                    let saved = match old_name {
                        Some(old_name) => self.library.rename_section(old_name, &name.text),
                        None => self.library.add_section(&name.text),
                    };
                    if saved {
                        self.view = View::Section(name.text.trim().to_owned());
                        self.save();
                    }
                    *name_is_taken = !saved;
                    name.just_opened = true;
                    !saved
                }
                Some(Choice::Cancel) => false,
                None => true,
            },
            Dialog::DeleteSection(section) => {
                let title = format!("Delete {section}?");
                let hint = "Its apps stay in the launcher, without a section.";
                let choice = confirm(ctx, &title, hint, "Delete section");
                if choice == Some(Choice::Confirm) {
                    self.library.delete_section(section);
                    self.view = View::All;
                    self.save();
                }
                choice.is_none()
            }
            Dialog::ChangePassword(form) => {
                let modal = modal(ctx, |ui| form.show(ui, &self.password));
                if let Some(Outcome::Accepted) = modal.inner {
                    self.report("Password changed.");
                }
                modal.inner.is_none() && !modal.should_close()
            }
            Dialog::IgdbKey(form) => {
                let modal = modal(ctx, |ui| form.show(ui));
                let choice = choice(&modal);
                if choice == Some(Choice::Confirm) {
                    self.save_key(form.result());
                }
                choice.is_none()
            }
        };
        if stays_open {
            self.dialog = Some(dialog);
        }
    }
}

fn edit_game(
    ctx: &egui::Context,
    name: &mut NameField,
    other_fields: impl FnOnce(&mut Ui),
) -> Option<Choice> {
    let modal = modal(ctx, |ui| {
        title(ui, "Edit app");
        ui.add_space(8.0);
        // With many sections, the buttons still have to fit in the window.
        let height = ui.ctx().content_rect().height() - 220.0;
        let fields = ScrollArea::vertical().max_height(height).show(ui, |ui| {
            let submitted = name.show(ui);
            ui.add_space(8.0);
            other_fields(ui);
            submitted
        });
        let submitted = fields.inner;
        buttons(ui, "Save changes", TEXT, name.is_filled(), submitted)
    });
    choice(&modal)
}

fn section_field(ui: &mut Ui, section: &mut Option<String>, sections: &[String]) {
    ui.label("Section");
    if sections.is_empty() {
        let hint = "Use Add section on the left to create one.";
        ui.label(RichText::new(hint).color(MUTED));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if choice_button(ui, "None", "No section", section.is_none()).clicked() {
            *section = None;
        }
        for name in sections {
            let chosen = section.as_ref() == Some(name);
            let label = format!("Section {name}");
            if choice_button(ui, name, &label, chosen).clicked() {
                *section = Some(name.clone());
            }
        }
    });
}

fn edit_section(
    ctx: &egui::Context,
    exists: bool,
    name: &mut NameField,
    name_is_taken: bool,
) -> Option<Choice> {
    let modal = modal(ctx, |ui| {
        let (heading, action) = if exists {
            ("Rename section", "Save name")
        } else {
            ("New section", "Create section")
        };
        title(ui, heading);
        ui.add_space(8.0);
        let submitted = name.show(ui);
        if name_is_taken {
            ui.add_space(4.0);
            let problem = "There is already a section with that name.";
            ui.label(RichText::new(problem).color(PROBLEM));
        }
        buttons(ui, action, TEXT, name.is_filled(), submitted)
    });
    choice(&modal)
}

fn confirm(ctx: &egui::Context, heading: &str, hint: &str, action: &str) -> Option<Choice> {
    let modal = modal(ctx, |ui| {
        title(ui, heading);
        ui.label(RichText::new(hint).color(MUTED));
        buttons(ui, action, PROBLEM, true, false)
    });
    choice(&modal)
}

fn modal<R>(ctx: &egui::Context, content: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
    let frame = Frame::popup(&ctx.global_style()).inner_margin(24);
    Modal::new(Id::unique("dialog"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(320.0);
            content(ui)
        })
}

/// Clicking next to a dialog or pressing Escape also cancels it.
fn choice(modal: &ModalResponse<Option<Choice>>) -> Option<Choice> {
    modal
        .inner
        .or_else(|| modal.should_close().then_some(Choice::Cancel))
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(title_font(26.0)));
}

pub fn buttons(
    ui: &mut Ui,
    action: &str,
    color: Color32,
    enabled: bool,
    submitted: bool,
) -> Option<Choice> {
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        let size = vec2(96.0, BUTTON_HEIGHT);
        let button = Button::new(RichText::new(action).color(INK)).fill(color);
        let confirmed = ui.add_enabled(enabled, button.min_size(size)).clicked();
        let cancelled = ui.add(Button::new("Cancel").min_size(size)).clicked();
        if confirmed || (enabled && submitted) {
            Some(Choice::Confirm)
        } else {
            cancelled.then_some(Choice::Cancel)
        }
    })
    .inner
}

pub fn choice_button(ui: &mut Ui, text: &str, label: &str, chosen: bool) -> Response {
    let mut button = Button::new(RichText::new(text).color(if chosen { INK } else { TEXT }));
    if chosen {
        button = button.fill(TEXT);
    }
    let response = ui.add(button.truncate());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, label));
    response
}

impl NameField {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            just_opened: true,
        }
    }

    fn is_filled(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Returns whether Enter was pressed in the field.
    fn show(&mut self, ui: &mut Ui) -> bool {
        let label = ui.label("Name");
        let mut field = TextEdit::singleline(&mut self.text)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6))
            .show(ui);
        Response::clone(&field.response).labelled_by(label.id);
        if std::mem::take(&mut self.just_opened) {
            // Selects the old name, so that typing replaces it.
            field.response.request_focus();
            let end = CCursor::new(self.text.chars().count());
            let everything = CCursorRange::two(CCursor::default(), end);
            field.state.cursor.set_char_range(Some(everything));
            field.state.store(ui.ctx(), field.response.id);
            ui.ctx().request_repaint();
        }
        field.response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
    }
}

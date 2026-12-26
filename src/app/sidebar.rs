//! The panel on the left: the sections of the library, and the way into Admin.

use eframe::egui::{CentralPanel, Frame, Margin, Panel, Popup, ScrollArea, Ui, vec2};

use super::{
    App, Tab, View,
    dialogs::Dialog,
    widgets::{Icon, NavigationRow, dots_button, settings_button},
};
use crate::{password_form::PasswordForm, theme::INK};

const WIDTH: f32 = 208.0;

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        let frame = Frame::new()
            .fill(INK.gamma_multiply(0.6))
            .inner_margin(Margin::symmetric(16, 24));
        Panel::left("navigation")
            .exact_size(WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                // Placed first, so that a long list of sections cannot push it out.
                Panel::bottom("admin")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::new().inner_margin(Margin {
                        top: 12,
                        ..Margin::ZERO
                    }))
                    .show(ui, |ui| self.admin_button(ui));
                CentralPanel::no_frame().show(ui, |ui| {
                    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                        self.navigation(ui);
                    });
                });
            });
    }

    fn admin_button(&mut self, ui: &mut Ui) {
        let on_apps = matches!(self.tab, Tab::Games);
        let accent = self.scene().accent;
        if settings_button(ui, !on_apps, accent).clicked() && on_apps {
            self.open_tab(Tab::LockedAdmin(PasswordForm::enter(&self.password)));
        }
    }

    /// In Admin, the same list of sections can also be edited.
    fn navigation(&mut self, ui: &mut Ui) {
        let on_apps = matches!(self.tab, Tab::Games);
        let accent = self.scene().accent;
        let apps = NavigationRow::tab("Apps", Icon::Apps, on_apps, accent).show(ui);
        match self.tab {
            Tab::Games => self.section_list(ui, false),
            Tab::LockedAdmin(_) => {}
            Tab::Admin => {
                self.section_list(ui, true);
                if NavigationRow::add("Add section").show(ui).clicked() {
                    self.dialog = Some(Dialog::add_section());
                }
            }
        }
        if apps.clicked() {
            self.page = None;
            if !on_apps {
                self.open_tab(Tab::Games);
            }
        }
    }

    fn show_view(&mut self, view: View) {
        self.view = view;
        self.page = None;
    }

    /// Players do not see empty sections: there is nothing in them to play.
    fn section_list(&mut self, ui: &mut Ui, editable: bool) {
        let sections: Vec<_> = self
            .library
            .sections()
            .iter()
            .filter(|section| editable || self.library.has_games_in(section))
            .cloned()
            .collect();
        let has_recent_games = self.has_recent_games();
        if sections.is_empty() && !has_recent_games {
            return;
        }
        let all = NavigationRow::section("All apps", self.view == View::All, false);
        if all.show(ui).clicked() {
            self.show_view(View::All);
        }
        if has_recent_games {
            let is_open = self.view == View::Recent;
            let recent = NavigationRow::section("Recently played", is_open, false);
            if recent.show(ui).clicked() {
                self.show_view(View::Recent);
            }
        }
        for section in sections {
            let is_open = self.view.section() == Some(&section);
            let has_options = editable && is_open;
            let row = NavigationRow::section(&section, is_open, has_options).show(ui);
            if row.clicked() {
                self.show_view(View::Section(section.clone()));
            }
            if !has_options {
                continue;
            }
            let options = dots_button(ui, row.rect, &format!("Options for {section}"));
            Popup::menu(&options).show(|ui| {
                if ui.button("Rename section").clicked() {
                    self.dialog = Some(Dialog::rename_section(&section));
                }
                if ui.button("Delete section").clicked() {
                    self.dialog = Some(Dialog::DeleteSection(section.clone()));
                }
            });
        }
    }
}

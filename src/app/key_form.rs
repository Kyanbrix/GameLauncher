//! The form for the key to IGDB.

use eframe::egui::{Key as KeyboardKey, Margin, Response, RichText, TextEdit, Ui};

use super::dialogs::{Choice, buttons, title};
use crate::{
    igdb::Key,
    theme::{MUTED, TEXT},
};

pub struct KeyForm {
    pub key: Key,
    just_opened: bool,
}

impl KeyForm {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            just_opened: true,
        }
    }

    /// The key without spaces that were copied along, or `None` to have no key.
    pub fn result(&self) -> Option<Key> {
        let key = Key {
            client_id: self.key.client_id.trim().to_owned(),
            client_secret: self.key.client_secret.trim().to_owned(),
        };
        (key != Key::default()).then_some(key)
    }

    fn is_complete(&self) -> bool {
        self.result()
            .is_none_or(|key| !key.client_id.is_empty() && !key.client_secret.is_empty())
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<Choice> {
        title(ui, "Information from IGDB");
        let hint = "Free with a Twitch account. Create an application at dev.twitch.tv and \
                    copy both values.";
        ui.label(RichText::new(hint).color(MUTED));
        ui.hyperlink_to("Open dev.twitch.tv", "https://dev.twitch.tv/console/apps");

        let id = text_field(ui, "Client ID", &mut self.key.client_id, false);
        if std::mem::take(&mut self.just_opened) {
            id.request_focus();
            ui.ctx().request_repaint();
        }
        let secret = text_field(ui, "Client Secret", &mut self.key.client_secret, true);
        let submitted = [id, secret].iter().any(Response::lost_focus)
            && ui.input(|input| input.key_pressed(KeyboardKey::Enter));
        buttons(ui, "Save key", TEXT, self.is_complete(), submitted)
    }
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String, is_secret: bool) -> Response {
    ui.add_space(8.0);
    let label = ui.label(label);
    let field = TextEdit::singleline(value)
        .password(is_secret)
        .desired_width(f32::INFINITY)
        .margin(Margin::symmetric(8, 6));
    ui.add(field).labelled_by(label.id)
}

//! The form for creating, entering and changing the admin password.

use eframe::egui::{Button, Key, Margin, Response, RichText, TextEdit, Ui, vec2};

use crate::{
    password::AdminPassword,
    theme::{BUTTON_HEIGHT, INK, MUTED, PROBLEM, TEXT, title_font},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Create,
    Unlock,
    Change,
}

pub struct PasswordForm {
    purpose: Purpose,
    current: String,
    new: String,
    repeated: String,
    problem: Option<String>,
    focus_first_field: bool,
}

pub enum Outcome {
    Accepted,
    Cancelled,
}

impl PasswordForm {
    /// Asks for the password, or for a new one if none has been set yet.
    pub fn enter(password: &AdminPassword) -> Self {
        Self::new(if password.is_set() {
            Purpose::Unlock
        } else {
            Purpose::Create
        })
    }

    pub fn change() -> Self {
        Self::new(Purpose::Change)
    }

    fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            current: String::new(),
            new: String::new(),
            repeated: String::new(),
            problem: None,
            focus_first_field: true,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, password: &AdminPassword) -> Option<Outcome> {
        let (title, explanation, action) = match self.purpose {
            Purpose::Create => (
                "Create an admin password",
                "You will need it to add, rename or remove apps.",
                "Create password",
            ),
            Purpose::Unlock => (
                "Admin is locked",
                "Enter the password to add, rename or remove apps.",
                "Unlock",
            ),
            Purpose::Change => ("Change the admin password", "", "Save password"),
        };
        ui.label(RichText::new(title).font(title_font(26.0)).color(TEXT));
        if !explanation.is_empty() {
            ui.label(RichText::new(explanation).color(MUTED));
        }

        let mut fields = Vec::new();
        match self.purpose {
            Purpose::Create => {}
            Purpose::Unlock => fields.push(("Password", &mut self.current)),
            Purpose::Change => fields.push(("Current password", &mut self.current)),
        }
        if self.purpose != Purpose::Unlock {
            fields.push(("New password", &mut self.new));
            fields.push(("Repeat new password", &mut self.repeated));
        }
        let mut submit = false;
        for (label, value) in fields {
            let field = password_field(ui, label, value);
            if std::mem::take(&mut self.focus_first_field) {
                field.request_focus();
                // Without this, the highlight only appears once the mouse moves.
                ui.ctx().request_repaint();
            }
            submit |= field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        }

        if let Some(problem) = &self.problem {
            ui.add_space(8.0);
            ui.label(RichText::new(problem).color(PROBLEM));
        }

        ui.add_space(12.0);
        let mut cancelled = false;
        ui.horizontal(|ui| {
            let size = vec2(96.0, BUTTON_HEIGHT);
            let button = Button::new(RichText::new(action).color(INK)).fill(TEXT);
            submit |= ui.add(button.min_size(size)).clicked();
            if self.purpose == Purpose::Change {
                cancelled = ui.add(Button::new("Cancel").min_size(size)).clicked();
            }
        });

        if cancelled {
            return Some(Outcome::Cancelled);
        }
        if !submit {
            return None;
        }
        match self.submit(password) {
            Ok(()) => Some(Outcome::Accepted),
            Err(problem) => {
                *self = Self::new(self.purpose);
                self.problem = Some(problem);
                None
            }
        }
    }

    fn submit(&self, password: &AdminPassword) -> Result<(), String> {
        if self.new != self.repeated {
            return Err("The two passwords are different.".to_owned());
        }
        match self.purpose {
            Purpose::Create => password.create(&self.new),
            Purpose::Unlock => password.check(&self.current),
            Purpose::Change => password.change(&self.current, &self.new),
        }
        .map_err(|error| error.to_string())
    }
}

fn password_field(ui: &mut Ui, label: &str, value: &mut String) -> Response {
    ui.add_space(8.0);
    let label = ui.label(RichText::new(label).color(TEXT));
    let field = TextEdit::singleline(value)
        .password(true)
        .desired_width(f32::INFINITY)
        .margin(Margin::symmetric(8, 6));
    ui.add(field).labelled_by(label.id)
}

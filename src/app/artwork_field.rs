//! The part of the Edit dialog where a picture is chosen.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use eframe::egui::{
    self, Align, Align2, Button, ColorImage, FontId, Image, Layout, RichText, Role, Sense,
    TextureHandle, TextureOptions, Ui, WidgetInfo, vec2,
};
use image::{ImageResult, RgbImage};

use crate::{
    art::{Art, cover_uv},
    artwork,
    theme::{INK, MUTED, PROBLEM},
};

/// The opened picture, or `None` if the user chose nothing.
pub type Picked = Option<ImageResult<RgbImage>>;

#[derive(Default)]
pub struct ArtworkField {
    pub change: ArtworkChange,
    /// Delivers the picture while the file picker is open.
    pub picker: Option<Receiver<Picked>>,
    problem: Option<&'static str>,
}

/// What saving the dialog does to the picture.
#[derive(Default)]
pub enum ArtworkChange {
    #[default]
    Keep,
    Remove,
    Replace {
        picture: RgbImage,
        preview: TextureHandle,
    },
}

impl ArtworkField {
    pub fn show(&mut self, ui: &mut Ui, art: &Art) {
        self.receive(ui.ctx());
        ui.label("Picture");
        let (texture, label) = match &self.change {
            ArtworkChange::Replace { preview, .. } => (Some(preview.clone()), "New picture"),
            ArtworkChange::Keep if art.has_picture => {
                let picture = art.picture.as_ref().unwrap_or(&art.backdrop);
                (Some(picture.clone()), "Current picture")
            }
            _ => (None, "No picture"),
        };
        let has_picture = texture.is_some();
        ui.horizontal(|ui| {
            let (area, thumbnail) = ui.allocate_exact_size(vec2(136.0, 80.0), Sense::hover());
            thumbnail.widget_info(|| WidgetInfo::labeled(Role::Image, true, label));
            if let Some(texture) = &texture {
                Image::new(texture)
                    .uv(cover_uv(texture.resolution_vec2(), area.size()))
                    .corner_radius(8)
                    .paint_at(ui, area);
            } else {
                let painter = ui.painter();
                painter.rect_filled(area, 8, INK);
                let font = FontId::proportional(14.0);
                painter.text(area.center(), Align2::CENTER_CENTER, label, font, MUTED);
            }
            let layout = Layout::top_down_justified(Align::Center);
            ui.allocate_ui_with_layout(vec2(136.0, area.height()), layout, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let size = vec2(0.0, 36.0);
                let choose = Button::new("Choose picture").min_size(size);
                if ui.add_enabled(self.picker.is_none(), choose).clicked() {
                    self.open_picker(ui.ctx());
                }
                let remove = Button::new("Remove picture").min_size(size);
                if has_picture && ui.add(remove).clicked() {
                    self.change = ArtworkChange::Remove;
                    self.problem = None;
                }
            });
        });
        if let Some(problem) = self.problem {
            ui.label(RichText::new(problem).color(PROBLEM));
        } else if !has_picture {
            let hint = "It fills the window and the app's tile.";
            ui.label(RichText::new(hint).color(MUTED));
        }
    }

    /// Opening a large picture takes a moment, so that also happens on the thread.
    fn open_picker(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let endings = ["png", "jpg", "jpeg", "webp", "PNG", "JPG", "JPEG", "WEBP"];
            let file = rfd::FileDialog::new()
                .set_title("Choose picture")
                .add_filter("Pictures", &endings)
                .pick_file();
            // Sending only fails when the dialog was closed in the meantime.
            let _ = sender.send(file.map(|file| artwork::read(&file)));
            ctx.request_repaint();
        });
        self.picker = Some(receiver);
        self.problem = None;
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let Some(picker) = &self.picker else { return };
        match picker.try_recv() {
            Ok(Some(Ok(picture))) => {
                let size = [picture.width() as usize, picture.height() as usize];
                let image = ColorImage::from_rgb(size, picture.as_raw());
                let preview = ctx.load_texture("new picture", image, TextureOptions::LINEAR);
                self.change = ArtworkChange::Replace { picture, preview };
                self.problem = None;
            }
            Ok(Some(Err(_))) => {
                let problem = "That picture could not be opened. Try a PNG, JPEG or WebP file.";
                self.problem = Some(problem);
            }
            Ok(None) => {}
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.problem = Some("The file picker could not be opened.");
            }
        }
        self.picker = None;
    }
}

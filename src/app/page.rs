//! The page of a single app.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use eframe::egui::{
    self, Align, Button, Color32, ColorImage, CursorIcon, FontId, Frame, Image, Label, Layout,
    Link, Mesh, Pos2, Rect, RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use image::{DynamicImage, RgbaImage};

use super::{
    Action, App, Tab,
    widgets::{PLAY_BUTTON_HEIGHT, RunState, cover, play_button},
};
use crate::{
    art::{cover_uv, shrink},
    artwork::ArtworkFolder,
    igdb::picture_file,
    info::{GameInfo, Lookup},
    library::Game,
    playtime, running,
    theme::{BUTTON_HEIGHT, INK, MUTED, TEXT, title_font},
};

const COVER_SIZE: Vec2 = vec2(100.0, 140.0);
/// The column with the Play button.
const SIDE_WIDTH: f32 = 300.0;
const COLUMN_GAP: f32 = 24.0;
/// With less room, the columns are put below each other.
const TWO_COLUMNS_WIDTH: f32 = 760.0;
const THUMBNAIL_SIZE: Vec2 = vec2(106.0, 60.0);
/// How far down the banner reaches from the top of the window.
const BANNER_HEIGHT: f32 = 260.0;
const SCROLL_BAR_SPACE: f32 = 24.0;
/// The labels in the details.
const LABEL_WIDTH: f32 = 122.0;

/// The app whose page is open.
pub struct Page {
    pub exe: PathBuf,
    opened_at: f64,
    /// Where and when the last click of the series that opened the page ended.
    opening_click: Option<(Pos2, f64)>,
    /// Whether the mouse button was last pressed as part of that series.
    repeats_opening_click: bool,
    /// The IDs of its pictures, as far as they have been downloaded.
    banner: Option<String>,
    gallery: Vec<String>,
    /// The picture in the gallery that is shown large.
    pub shown: usize,
    scroll_to_shown: bool,
    /// How far the page is scrolled down.
    offset: f32,
    /// `None` for those that turned out to be damaged.
    pictures: HashMap<String, Option<Picture>>,
    loaded: (Sender<Loaded>, Receiver<Loaded>),
}

struct Picture {
    large: TextureHandle,
    small: TextureHandle,
}

/// A picture that was read, large and small.
struct Loaded {
    id: String,
    images: Option<[ColorImage; 2]>,
}

pub enum PageAction {
    Back,
    Perform(Action),
    Show(usize),
    Open(String),
}

impl Page {
    fn new(exe: PathBuf, opened_at: f64) -> Self {
        Self {
            exe,
            opened_at,
            opening_click: None,
            repeats_opening_click: false,
            banner: None,
            gallery: Vec::new(),
            shown: 0,
            scroll_to_shown: false,
            offset: 0.0,
            pictures: HashMap::new(),
            loaded: mpsc::channel(),
        }
    }

    pub fn show(&mut self, index: usize) {
        self.shown = index;
        self.scroll_to_shown = true;
        self.keep_shown_in_range();
    }

    fn keep_shown_in_range(&mut self) {
        let last = self.gallery.len().saturating_sub(1);
        self.shown = self.shown.min(last);
    }

    fn picture(&self, id: &str) -> Option<&Picture> {
        self.pictures.get(id)?.as_ref()
    }

    fn missing(&self) -> Vec<String> {
        let all = self.banner.iter().chain(&self.gallery);
        all.filter(|id| !self.pictures.contains_key(*id))
            .cloned()
            .collect()
    }

    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        !self.missing().is_empty()
    }

    /// Reads the pictures on a thread, because that takes a moment.
    fn load(&mut self, ctx: &egui::Context, info: &GameInfo, folder: &ArtworkFolder) {
        let is_there = |id: &&String| folder.contains(&picture_file(id));
        self.banner = info.banner.iter().find(is_there).cloned();
        self.gallery = info.gallery.iter().filter(is_there).cloned().collect();
        self.keep_shown_in_range();

        let missing = self.missing();
        let folder = ArtworkFolder::new(folder.path().to_owned());
        let sender = self.loaded.0.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            for id in missing {
                let picture = folder.load(&picture_file(&id));
                let images = picture.map(|picture| {
                    let large = DynamicImage::from(picture).into_rgba8();
                    let small = shrink(&large, 2 * THUMBNAIL_SIZE.x as u32);
                    [color_image(&large), color_image(&small)]
                });
                // Nobody waits for them once the page is closed.
                if sender.send(Loaded { id, images }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        for Loaded { id, images } in self.loaded.1.try_iter().collect::<Vec<_>>() {
            let picture = images.map(|[large, small]| Picture {
                large: ctx.load_texture(format!("large {id}"), large, TextureOptions::LINEAR),
                small: ctx.load_texture(format!("small {id}"), small, TextureOptions::LINEAR),
            });
            if picture.is_none() {
                self.gallery.retain(|other| *other != id);
                self.keep_shown_in_range();
            }
            self.pictures.insert(id, picture);
        }
    }
}

fn color_image(image: &RgbaImage) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

impl App {
    pub(super) fn open_page(&mut self, exe: PathBuf) {
        let (now, pos, is_down) = self.ctx.input(|input| {
            let pointer = &input.pointer;
            (input.time, pointer.interact_pos(), pointer.primary_down())
        });
        let mut page = Page::new(exe, now);
        page.opening_click = pos.map(|pos| (pos, now));
        page.repeats_opening_click = is_down;
        self.page = Some(page);
        self.load_page();
    }

    /// Brings the open page up to date with what is known about its app.
    pub(super) fn load_page(&mut self) {
        let info = self.page_game().and_then(|game| game.lookup.info());
        let info = info.cloned().unwrap_or_default();
        if let Some(page) = &mut self.page {
            page.load(&self.ctx, &info, &self.game_pictures);
        }
    }

    pub(super) fn receive_page_pictures(&mut self) {
        if let Some(page) = &mut self.page {
            page.receive(&self.ctx);
        }
    }

    pub(super) fn page_game(&self) -> Option<&Game> {
        let page = self.page.as_ref()?;
        self.library.games().iter().find(|g| g.exe == page.exe)
    }

    /// Follows a click on the page, unless it is the second one of a double-click
    /// that began in the library. That plays the app, wherever it lands.
    pub(super) fn handle_page_action(&mut self, ui: &Ui, action: Option<PageAction>) {
        let Some(page) = &mut self.page else { return };
        let options = ui.ctx().options(|options| options.input_options);
        let (now, pos, is_pressed, is_clicked) = ui.input(|input| {
            let pointer = &input.pointer;
            let pos = pointer.interact_pos().unwrap_or_default();
            let is_clicked = pointer.primary_clicked();
            (input.time, pos, pointer.primary_pressed(), is_clicked)
        });
        if is_pressed {
            // What counts is when the button goes down, because some hold it for long.
            page.repeats_opening_click = page.opening_click.is_some_and(|(last, time)| {
                now - time < options.max_double_click_delay
                    && last.distance(pos) < options.max_click_dist
            });
        }
        let action = if is_clicked && page.repeats_opening_click {
            page.opening_click = Some((pos, now));
            Some(PageAction::Perform(Action::Play))
        } else {
            action
        };
        match action {
            None => {}
            Some(PageAction::Back) => self.close_page(),
            Some(PageAction::Show(index)) => page.show(index),
            Some(PageAction::Open(url)) => self.ctx.open_url(egui::OpenUrl::new_tab(url)),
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

    /// Fades out behind the name of the app.
    pub(super) fn paint_banner(&self, ui: &Ui, window: Rect) {
        let Some(page) = &self.page else { return };
        let banner = page.banner.as_ref().and_then(|id| page.picture(id));
        let Some(Picture { large: banner, .. }) = banner else {
            return;
        };
        let size = vec2(window.width(), BANNER_HEIGHT);
        let rect = Rect::from_min_size(window.min - vec2(0.0, page.offset), size);
        let uv = cover_uv(banner.resolution_vec2(), size);
        // Dark enough for text on white pictures.
        let (top, bottom) = (Color32::from_gray(110), Color32::TRANSPARENT);
        let mut mesh = Mesh::with_texture(banner.id());
        for (pos, uv, color) in [
            (rect.left_top(), uv.left_top(), top),
            (rect.right_top(), uv.right_top(), top),
            (rect.left_bottom(), uv.left_bottom(), bottom),
            (rect.right_bottom(), uv.right_bottom(), bottom),
        ] {
            let vertex = egui::epaint::Vertex { pos, uv, color };
            mesh.vertices.push(vertex);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(Shape::mesh(mesh));
    }

    pub(super) fn show_page(&mut self, ui: &mut Ui, game: &Game) -> Option<PageAction> {
        // Every page starts at the top, even when it was scrolled before.
        let opened_at = self.page.as_ref().map(|page| page.opened_at.to_bits());
        let area = ScrollArea::vertical().id_salt(opened_at);
        let width = ui.available_width();
        // The scroll bar is in the margin of the window.
        let mut outside = ui.available_rect_before_wrap();
        outside.max.x += SCROLL_BAR_SPACE;
        let mut outside = ui.new_child(UiBuilder::new().max_rect(outside));
        let page = area.auto_shrink(false).show(&mut outside, |ui| {
            ui.set_max_width(width);
            self.page_title(ui, game);
            ui.add_space(COLUMN_GAP);
            let [controls, story, details] = if ui.available_width() < TWO_COLUMNS_WIDTH {
                let controls = self.controls(ui, game);
                ui.add_space(16.0);
                let story = self.story(ui, game);
                ui.add_space(COLUMN_GAP);
                [controls, story, details(ui, game)]
            } else {
                let area = ui.available_rect_before_wrap();
                let (mut left, mut right) = (area, area);
                right.min.x = area.max.x - SIDE_WIDTH;
                left.max.x = right.min.x - COLUMN_GAP;
                let mut left = ui.new_child(UiBuilder::new().max_rect(left));
                let story = self.story(&mut left, game);
                let mut right = ui.new_child(UiBuilder::new().max_rect(right));
                let controls = self.controls(&mut right, game);
                right.add_space(12.0);
                let details = details(&mut right, game);
                // The page ends where the longer column does.
                let columns = left.min_rect().union(right.min_rect());
                ui.advance_cursor_after_rect(columns);
                [controls, story, details]
            };
            ui.add_space(COLUMN_GAP);
            controls.or(story).or(details)
        });
        if let Some(open) = &mut self.page {
            open.offset = page.state.clamped_offset().y;
            open.scroll_to_shown = false;
        }
        page.inner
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
                ui.spacing_mut().item_spacing.y = 2.0;
                let genres = game.lookup.info().map(|info| info.genres.join(", "));
                if let Some(genres) = genres.filter(|genres| !genres.is_empty()) {
                    let genres = RichText::new(genres).size(16.0);
                    let genres = genres.color(TEXT.gamma_multiply(0.85));
                    ui.add(Label::new(genres).truncate().selectable(false));
                }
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
        let is_running = state == RunState::Running;
        if is_running {
            let identity = running::identity(&game.exe);
            let stopping = self.stopping.as_ref();
            let text = if stopping.is_some_and(|s| s.identity == identity) {
                "Stopping…"
            } else {
                "Stop"
            };
            let size = vec2(width, BUTTON_HEIGHT);
            let stop = ui.add_enabled_ui(stopping.is_none(), |ui| {
                ui.add_sized(size, Button::new(text))
            });
            if stop.inner.clicked() {
                action = Some(Action::Stop);
            }
        }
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

    /// The pictures and the description.
    fn story(&self, ui: &mut Ui, game: &Game) -> Option<PageAction> {
        let info = match &game.lookup {
            Lookup::Found(info) => info,
            Lookup::Pending if self.lookups.is_some() && self.lookup_problem.is_none() => {
                ui.label(RichText::new("Looking for information…").color(MUTED));
                return None;
            }
            _ => return None,
        };
        let page = self.page.as_ref()?;
        ui.spacing_mut().item_spacing.y = 12.0;
        let mut action = None;
        if let Some(id) = page.gallery.get(page.shown) {
            let width = ui.available_width();
            let size = vec2(width, width * 9.0 / 16.0);
            let (area, screenshot) = ui.allocate_exact_size(size, Sense::hover());
            screenshot.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Screenshot"));
            match page.picture(id) {
                Some(picture) => paint_picture(ui, area, &picture.large, 14),
                None => {
                    ui.painter().rect_filled(area, 14, INK);
                }
            }
            action = thumbnails(ui, page);
        }
        if !info.summary.is_empty() {
            let summary = RichText::new(&info.summary).size(17.0);
            ui.add(Label::new(summary).wrap());
        }
        action
    }
}

fn paint_picture(ui: &Ui, area: Rect, picture: &TextureHandle, corner_radius: u8) {
    Image::new(picture)
        .uv(cover_uv(picture.resolution_vec2(), area.size()))
        .corner_radius(corner_radius)
        .paint_at(ui, area);
}

/// A strip with all pictures, to choose the one that is shown large.
fn thumbnails(ui: &mut Ui, page: &Page) -> Option<PageAction> {
    let mut action = None;
    ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (index, id) in page.gallery.iter().enumerate() {
                let (area, thumbnail) = ui.allocate_exact_size(THUMBNAIL_SIZE, Sense::click());
                let thumbnail = thumbnail.on_hover_cursor(CursorIcon::PointingHand);
                let is_shown = index == page.shown;
                let label = format!("Picture {} of {}", index + 1, page.gallery.len());
                thumbnail
                    .widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, &label));
                match page.picture(id) {
                    Some(picture) => paint_picture(ui, area, &picture.small, 8),
                    None => {
                        ui.painter().rect_filled(area, 8, INK);
                    }
                }
                if is_shown || thumbnail.has_focus() {
                    let stroke = Stroke::new(2.5, TEXT);
                    let painter = ui.painter();
                    painter.rect_stroke(area, 8, stroke, StrokeKind::Inside);
                } else if !thumbnail.hovered() {
                    let shade = INK.gamma_multiply(0.35);
                    ui.painter().rect_filled(area, 8, shade);
                }
                if is_shown && page.scroll_to_shown {
                    ui.scroll_to_rect(area, None);
                }
                if thumbnail.clicked() {
                    action = Some(PageAction::Show(index));
                }
            }
        });
        // The scroll bar must not cover the pictures.
        ui.add_space(8.0);
    });
    action
}

/// A card with everything that fits in a line or two.
fn details(ui: &mut Ui, game: &Game) -> Option<PageAction> {
    let info = game.lookup.info()?;
    let mut opened = None;
    ui.label(RichText::new("Details").color(TEXT.gamma_multiply(0.85)));
    ui.add_space(2.0);
    let card = Frame::new()
        .fill(INK.gamma_multiply(0.75))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(24)))
        .corner_radius(14)
        .inner_margin(14);
    card.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        for (label, value) in [
            ("Genres", info.genres.join(", ")),
            ("Publisher", info.publishers.join(", ")),
            ("Developer", info.developers.join(", ")),
            ("Release Date", info.release_date().unwrap_or_default()),
            ("Platforms", info.platforms.join(", ")),
        ] {
            if !value.is_empty() {
                row(ui, label, |ui| {
                    ui.add(Label::new(value).wrap());
                });
                separator(ui);
            }
        }
        if !info.links.is_empty() {
            row(ui, "Links", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for link in &info.links {
                        if link_to(ui, &link.name, &link.url) {
                            opened = Some(link.url.clone());
                        }
                    }
                });
            });
            separator(ui);
        }
        row(ui, "Game metadata by", |ui| {
            let url = match info.url.as_str() {
                "" => "https://www.igdb.com",
                url => url,
            };
            if link_to(ui, "IGDB", url) {
                opened = Some(url.to_owned());
            }
        });
    });
    opened.map(PageAction::Open)
}

fn row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        let start = ui.cursor().left();
        ui.label(RichText::new(label).color(MUTED));
        ui.add_space(start + LABEL_WIDTH - ui.cursor().left());
        ui.vertical(value);
    });
}

fn separator(ui: &mut Ui) {
    let size = vec2(ui.available_width(), 11.0);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let y = area.center().y;
    let line = [pos2(area.left(), y), pos2(area.right(), y)];
    let stroke = Stroke::new(1.0, Color32::from_white_alpha(20));
    ui.painter().line_segment(line, stroke);
}

/// Returns whether it was clicked. The address shows on hover.
fn link_to(ui: &mut Ui, name: &str, url: &str) -> bool {
    ui.add(Link::new(name)).on_hover_text(url).clicked()
}

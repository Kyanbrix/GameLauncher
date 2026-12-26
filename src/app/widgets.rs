//! The custom-drawn parts of the window.

use std::{f32::consts::TAU, time::Duration};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Image, Painter, Pos2, Rect, Response, RichText, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::{
    art::{Art, cover_uv},
    library::Game,
    theme::{INK, MUTED, RUNNING, TEXT, title_font},
};

/// Tiles are wider if that fills the row.
pub const MIN_TILE_WIDTH: f32 = 140.0;
/// The height of a cover, compared to its width.
const COVER_RATIO: f32 = 1.4;
pub const PLAY_BUTTON_HEIGHT: f32 = 50.0;
/// Smooth enough for a small ring, at half the work of a full frame rate.
const BEACON_FRAME: Duration = Duration::from_millis(33);

/// A clickable line in the side panel.
pub struct NavigationRow<'a> {
    text: &'a str,
    font: egui::FontId,
    height: f32,
    indent: f32,
    selected: bool,
    /// Marks an open tab with a bar in this color.
    bar: Option<Color32>,
    icon: Option<Icon>,
    is_action: bool,
    /// Space on the right that the text must leave free.
    reserved: f32,
}

impl<'a> NavigationRow<'a> {
    pub fn tab(text: &'a str, icon: Icon, selected: bool, accent: Color32) -> Self {
        Self {
            text,
            font: title_font(27.0),
            height: 44.0,
            indent: 46.0,
            selected,
            bar: selected.then_some(accent),
            icon: Some(icon),
            is_action: false,
            reserved: 0.0,
        }
    }

    pub fn section(text: &'a str, selected: bool, has_options: bool) -> Self {
        Self {
            text,
            font: egui::FontId::proportional(16.0),
            height: 36.0,
            indent: 46.0,
            selected,
            bar: None,
            icon: None,
            is_action: false,
            reserved: if has_options { 32.0 } else { 0.0 },
        }
    }

    /// Like a section, with a plus sign in front.
    pub fn add(text: &'a str) -> Self {
        Self {
            indent: 46.0,
            is_action: true,
            ..Self::section(text, false, false)
        }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(ui.available_width(), self.height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            if self.is_action {
                WidgetInfo::labeled(Role::Button, true, self.text)
            } else {
                WidgetInfo::selected(Role::Tab, true, self.selected, self.text)
            }
        });

        let painter = ui.painter();
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let is_open_section = self.selected && self.bar.is_none();
        let opacity = if is_open_section { 34.0 } else { hover * 16.0 };
        painter.rect_filled(rect, 8, Color32::from_white_alpha(opacity as u8));
        if let Some(color) = self.bar {
            let size = vec2(4.0, 24.0);
            let bar = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), size);
            painter.rect_filled(bar, 2, color);
        }
        let color = if self.selected || response.hovered() {
            TEXT
        } else {
            MUTED
        };
        if let Some(icon) = self.icon {
            icon.paint(painter, pos2(rect.left() + 25.0, rect.center().y), color);
        }
        if self.is_action {
            let center = pos2(rect.left() + 25.0, rect.center().y);
            let stroke = Stroke::new(2.0, color);
            for arm in [vec2(5.0, 0.0), vec2(0.0, 5.0)] {
                painter.line_segment([center - arm, center + arm], stroke);
            }
        }

        let mut job = LayoutJob::simple_singleline(self.text.to_owned(), self.font, color);
        let width = rect.width() - self.indent - self.reserved - 8.0;
        job.wrap = TextWrapping::truncate_at_width(width);
        let text = painter.layout_job(job);
        let position = pos2(
            rect.left() + self.indent,
            rect.center().y - text.size().y / 2.0,
        );
        painter.galley(position, text, color);
        if response.has_focus() {
            painter.rect_stroke(rect, 8, Stroke::new(2.0, TEXT), StrokeKind::Inside);
        }
        response
    }
}

/// Drawn by hand, to match in size and weight.
#[derive(Clone, Copy)]
pub enum Icon {
    Apps,
    Settings,
}

impl Icon {
    fn paint(self, painter: &Painter, center: Pos2, color: Color32) {
        match self {
            Self::Apps => {
                for (x, y) in [(-5.5, -5.5), (5.5, -5.5), (-5.5, 5.5), (5.5, 5.5)] {
                    let square = Rect::from_center_size(center + vec2(x, y), Vec2::splat(8.0));
                    painter.rect_filled(square, 2, color);
                }
            }
            Self::Settings => {
                painter.circle_stroke(center, 5.5, Stroke::new(4.0, color));
                for tooth in 0..8 {
                    let direction = Vec2::angled(TAU * tooth as f32 / 8.0);
                    let tooth = [center + direction * 6.5, center + direction * 10.5];
                    painter.line_segment(tooth, Stroke::new(4.0, color));
                }
            }
        }
    }
}

/// The way into Admin. Its name shows on hover.
pub fn settings_button(ui: &mut Ui, selected: bool, accent: Color32) -> Response {
    let (rect, button) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
    let button = button.on_hover_cursor(CursorIcon::PointingHand);
    button.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, "Admin"));
    let hover = ui.ctx().animate_bool(button.id, button.hovered());
    let opacity = if selected { 34.0 } else { hover * 24.0 };
    let painter = ui.painter();
    painter.rect_filled(rect, 10, Color32::from_white_alpha(opacity as u8));
    let color = if selected {
        accent
    } else {
        MUTED.lerp_to_gamma(TEXT, hover)
    };
    Icon::Settings.paint(painter, rect.center(), color);
    if button.has_focus() {
        painter.rect_stroke(rect, 10, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    }
    button.on_hover_text("Admin")
}

/// Three dots at the right end of a row.
pub fn dots_button(ui: &mut Ui, row: Rect, label: &str) -> Response {
    let center = pos2(row.right() - 20.0, row.center().y);
    let rect = Rect::from_center_size(center, Vec2::splat(28.0));
    let button = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if button.hovered() || button.has_focus() {
        let highlight = Color32::from_white_alpha(40);
        ui.painter().rect_filled(rect, 6, highlight);
    }
    // Drawn by hand, because the built-in font has no "⋯".
    for x in [-6.0, 0.0, 6.0] {
        ui.painter()
            .circle_filled(center + vec2(x, 0.0), 1.75, TEXT);
    }
    button
}

/// Leads from a page back to the library.
pub fn back_button(ui: &Ui, left_center: Pos2) -> Response {
    let text = LayoutJob::simple_singleline("Library".to_owned(), title_font(24.0), TEXT);
    let text = ui.painter().layout_job(text);
    let size = vec2(text.size().x + 40.0, 36.0);
    // The highlight reaches beyond the edge, so that the arrow lines up with it.
    let rect = Rect::from_min_size(left_center - vec2(8.0, size.y / 2.0), size);
    let button = ui.interact(rect, ui.scope_id().with("back"), Sense::click());
    let button = button.on_hover_cursor(CursorIcon::PointingHand);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Back to library"));
    let hover = ui.ctx().animate_bool(button.id, button.hovered());
    let painter = ui.painter();
    painter.rect_filled(rect, 8, Color32::from_white_alpha((hover * 24.0) as u8));
    let tip = pos2(left_center.x + 2.0, left_center.y);
    let stroke = Stroke::new(2.5, TEXT);
    for end in [vec2(7.0, -7.0), vec2(7.0, 7.0)] {
        painter.line_segment([tip, tip + end], stroke);
    }
    let position = pos2(tip.x + 18.0, left_center.y - text.size().y / 2.0);
    painter.galley(position, text, TEXT);
    if button.has_focus() {
        painter.rect_stroke(rect, 8, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    }
    button
}

pub fn empty_state(ui: &mut Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.5 - 60.0).max(0.0));
        ui.label(RichText::new(title).font(title_font(44.0)));
        ui.add_space(4.0);
        ui.label(RichText::new(hint).color(MUTED));
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Stopped,
    Starting,
    Running,
}

/// Turns into an indicator while the app is starting or running.
pub fn play_button(
    ui: &mut Ui,
    game: &str,
    accent: Color32,
    state: RunState,
    size: Vec2,
) -> Response {
    let (text, label) = match state {
        RunState::Stopped => ("Play", format!("Play {game}")),
        RunState::Starting => ("Starting", format!("{game} is starting")),
        RunState::Running => ("Running", format!("{game} is running")),
    };
    let is_button = state == RunState::Stopped;
    let sense = if is_button {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, button) = ui.allocate_exact_size(size, sense);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, is_button, &label));

    let hover = ui
        .ctx()
        .animate_bool(button.id, button.hovered() && is_button);
    let (fill, color) = match state {
        RunState::Stopped => (accent.lerp_to_gamma(Color32::WHITE, hover * 0.45), INK),
        RunState::Starting => (INK.gamma_multiply(0.7), accent),
        RunState::Running => (INK.gamma_multiply(0.7), RUNNING),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 10, fill);
    if !is_button {
        let stroke = Stroke::new(1.5, color.gamma_multiply(0.55));
        painter.rect_stroke(rect, 10, stroke, StrokeKind::Inside);
    }

    let text = painter.layout_no_wrap(text.to_owned(), title_font(25.0), color);
    let mark = vec2(13.0, 16.0);
    let left = rect.center().x - (mark.x + 12.0 + text.size().x) / 2.0;
    let middle = rect.center().y;
    if is_button {
        let corners = vec![
            pos2(left, middle - mark.y / 2.0),
            pos2(left + mark.x, middle),
            pos2(left, middle + mark.y / 2.0),
        ];
        painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
    } else {
        beacon(ui, pos2(left + mark.x / 2.0, middle), color);
    }
    let text_position = pos2(left + mark.x + 12.0, middle - text.size().y / 2.0);
    painter.galley(text_position, text, color);
    if button.has_focus() {
        outline(painter, rect, 10, TEXT);
    }
    button
}

/// A dot that sends out a ring again and again, like a radar.
fn beacon(ui: &Ui, center: Pos2, color: Color32) {
    let painter = ui.painter();
    painter.circle_filled(center, 4.5, color);
    let (time, is_focused) = ui.input(|input| (input.time, input.focused));
    if is_focused {
        let progress = (time / 1.6).fract() as f32;
        let stroke = Stroke::new(2.0, color.gamma_multiply(1.0 - progress));
        painter.circle_stroke(center, 4.5 + progress * 7.0, stroke);
        ui.ctx().request_repaint_after(BEACON_FRAME);
    } else {
        // Stands still in the background, to leave the graphics card to the game.
        let stroke = Stroke::new(1.5, color.gamma_multiply(0.5));
        painter.circle_stroke(center, 8.0, stroke);
    }
}

/// Leaves a gap around the shape, so that it shows up on any color.
fn outline(painter: &Painter, rect: Rect, corner_radius: u8, color: Color32) {
    let stroke = Stroke::new(3.0, color);
    let radius = corner_radius + 3;
    painter.rect_stroke(rect.expand(3.0), radius, stroke, StrokeKind::Outside);
}

/// Its picture, or else its icon or first letter on a colorful background.
pub fn cover(ui: &Ui, area: Rect, game: &Game, art: &Art, hover: f32) {
    let scale = area.width() / MIN_TILE_WIDTH;
    let background = match &art.cover {
        Some(cover) => Image::new(cover).uv(cover_uv(cover.resolution_vec2(), area.size())),
        // The colorful part of the backdrop.
        None => {
            let colorful = Rect::from_min_max(pos2(0.449, 0.0), pos2(0.896, 1.0));
            Image::new(&art.backdrop).uv(colorful)
        }
    };
    background.corner_radius(14.0 * scale).paint_at(ui, area);
    let painter = ui.painter();
    let shine = if art.cover.is_some() { 0.0 } else { 14.0 } + hover * 22.0;
    let shine = Color32::from_white_alpha(shine as u8);
    painter.rect_filled(area, 14.0 * scale, shine);

    if art.cover.is_some() {
        // The picture says it all.
    } else if let Some(icon) = &art.icon {
        let size = (76.0 * scale).min(icon.resolution * 1.5) * (1.0 + hover * 0.08);
        let area = Rect::from_center_size(area.center(), Vec2::splat(size));
        Image::new(&icon.small).paint_at(ui, area);
    } else {
        let letter = game.name.chars().next().unwrap_or('?').to_uppercase();
        let center = area.center();
        painter.text(
            center,
            Align2::CENTER_CENTER,
            letter,
            title_font(72.0 * scale),
            art.accent,
        );
    }
}

pub fn tile(
    ui: &mut Ui,
    game: &Game,
    art: &Art,
    selected: bool,
    state: RunState,
    width: f32,
) -> Response {
    let size = vec2(width, width * COVER_RATIO);
    let (cell, response) = ui.allocate_exact_size(size + vec2(0.0, 28.0), Sense::click());
    let name = match state {
        RunState::Stopped => format!("Select {}", game.name),
        RunState::Starting => format!("Select {} (starting)", game.name),
        RunState::Running => format!("Select {} (running)", game.name),
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
    if !ui.is_rect_visible(cell) {
        return response;
    }
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let area = Rect::from_min_size(cell.min, size);
    cover(ui, area, game, art, hover);
    let painter = ui.painter();

    if state != RunState::Stopped {
        let center = area.right_top() + vec2(-18.0, 18.0);
        painter.circle_filled(center, 13.0, INK.gamma_multiply(0.85));
        let color = if state == RunState::Running {
            RUNNING
        } else {
            art.accent
        };
        beacon(ui, center, color);
    }

    if selected {
        outline(painter, area, 14, art.accent);
    } else if response.has_focus() {
        outline(painter, area, 14, TEXT);
    }

    let color = if selected || response.hovered() {
        TEXT
    } else {
        MUTED
    };
    let font = egui::FontId::proportional(14.0);
    let mut job = LayoutJob::simple_singleline(game.name.clone(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    let name = painter.layout_job(job);
    let shortened = name.elided;
    painter.galley(area.left_bottom() + vec2(0.0, 10.0), name, color);
    if shortened {
        response.on_hover_text(&game.name)
    } else {
        response
    }
}

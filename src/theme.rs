//! Colors, typefaces and shared shapes.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Mesh, Painter, Rect, Shape, vec2,
};

pub const INK: Color32 = Color32::from_rgb(0x12, 0x16, 0x22);
pub const CARD: Color32 = Color32::from_rgb(0x20, 0x27, 0x38);
pub const TEXT: Color32 = Color32::from_rgb(0xf1, 0xf4, 0xfa);
pub const MUTED: Color32 = Color32::from_rgb(0xb4, 0xbd, 0xcf);
pub const RUNNING: Color32 = Color32::from_rgb(0x5c, 0xe6, 0x91);
pub const PROBLEM: Color32 = Color32::from_rgb(0xff, 0xa9, 0x9b);

pub const BUTTON_HEIGHT: f32 = 36.0;

/// The condensed face used for names, tabs and headings.
pub fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = vec2(14.0, 6.0);
        for font in style.text_styles.values_mut() {
            font.size = font.size.max(15.0);
        }
        let visuals = &mut style.visuals;
        visuals.window_fill = CARD;
        visuals.panel_fill = INK;
        visuals.override_text_color = Some(TEXT);
        visuals.text_edit_bg_color = Some(INK);
        let widgets = &mut visuals.widgets;
        // Translucent, so that buttons pick up the colors of the scene behind them.
        for (state, opacity) in [
            (&mut widgets.inactive, 28),
            (&mut widgets.hovered, 52),
            (&mut widgets.active, 72),
            (&mut widgets.open, 52),
        ] {
            state.weak_bg_fill = Color32::from_white_alpha(opacity);
            state.corner_radius = 8.into();
        }
    });
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let body = include_bytes!("../assets/fonts/Barlow-Medium.ttf");
    let title = include_bytes!("../assets/fonts/BarlowCondensed-SemiBold.ttf");
    for (name, bytes) in [("body", &body[..]), ("title", &title[..])] {
        let data = Arc::new(FontData::from_static(bytes));
        fonts.font_data.insert(name.to_owned(), data);
    }
    // The built-in fonts stay behind ours for characters that ours lack.
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "body".to_owned());
    let mut title_family = proportional.clone();
    title_family.insert(0, "title".to_owned());
    fonts
        .families
        .insert(FontFamily::Name("title".into()), title_family);
    fonts
}

/// Fills a rectangle by blending between two edge colors.
pub fn gradient(painter: &Painter, rect: Rect, from: Color32, to: Color32, sideways: bool) {
    let mut mesh = Mesh::default();
    let (top_right, bottom_left) = if sideways { (to, from) } else { (from, to) };
    mesh.colored_vertex(rect.left_top(), from);
    mesh.colored_vertex(rect.right_top(), top_right);
    mesh.colored_vertex(rect.left_bottom(), bottom_left);
    mesh.colored_vertex(rect.right_bottom(), to);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

//! Turns a game's icon into everything drawn for it: colors, tile and backdrop.
//!
//! An `.exe` has no cover art, so its icon has to carry the whole scene, unless a
//! picture was chosen for it or IGDB has a cover.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

use eframe::egui::{
    self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Vec2, ecolor::Hsva, pos2, vec2,
};
use image::{
    DynamicImage, RgbImage, Rgba, RgbaImage,
    imageops::{self, FilterType},
};

/// The backdrop is only a blur, so a small image stretched large is enough.
const BACKDROP_SIZE: [u32; 2] = [192, 120];
/// Twice the size of a tile, for sharp screens.
const COVER_SIZE: [u32; 2] = [320, 448];
/// Where to cut a picture that has another shape: in the middle, but rather below
/// than above, because faces and titles tend to be in the upper half.
const CROP: Vec2 = vec2(0.5, 0.35);

pub struct Art {
    pub icon: Option<IconArt>,
    /// A blur, or the cover of a chosen picture.
    pub backdrop: TextureHandle,
    /// All of the chosen picture. It takes up a lot of memory, so it is only here
    /// while it is behind the window.
    pub picture: Option<TextureHandle>,
    /// The chosen picture or the cover from IGDB, cut to fit a tile.
    pub cover: Option<TextureHandle>,
    /// Whether a picture was chosen. Then the backdrop shows all of it.
    pub has_picture: bool,
    /// How much of the backdrop's brightness to show, so that text stays readable.
    pub brightness: f32,
    /// A light version of the game's color, for things with dark text on them.
    pub accent: Color32,
}

pub struct IconArt {
    /// Shrunk with care: the graphics card alone would make a rough job of it.
    pub small: TextureHandle,
    /// The width of the original, in pixels.
    pub resolution: f32,
}

impl Art {
    pub fn new(
        ctx: &egui::Context,
        exe: &Path,
        icon: Option<&RgbaImage>,
        picture: Option<RgbImage>,
        game_cover: Option<RgbImage>,
    ) -> Self {
        let picture = picture.map(|picture| DynamicImage::from(picture).into_rgba8());
        let game_cover = game_cover.map(|cover| DynamicImage::from(cover).into_rgba8());
        let cover = picture.as_ref().or(game_cover.as_ref()).map(cover);
        let brightness = match (&picture, &cover) {
            (Some(_), Some(cover)) => comfortable_brightness(cover),
            // A blur is dark enough.
            _ => 1.0,
        };
        let color = match cover.as_ref().or(icon) {
            Some(image) => typical_color(image).unwrap_or(Color32::from_rgb(0x70, 0x7c, 0x96)),
            None => path_color(exe),
        };
        let load = |kind: &str, image: &RgbaImage| {
            let size = [image.width() as usize, image.height() as usize];
            let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            let name = format!("{kind} {}", exe.display());
            ctx.load_texture(name, image, TextureOptions::LINEAR)
        };
        let cover_texture = cover.as_ref().map(|cover| load("cover", cover));
        Self {
            icon: icon.map(|icon| IconArt {
                small: load("small icon", &shrink(icon, 128)),
                resolution: icon.width().max(icon.height()) as f32,
            }),
            backdrop: match &cover_texture {
                Some(cover) if picture.is_some() => cover.clone(),
                _ => load("backdrop", &backdrop(cover.as_ref().or(icon), color)),
            },
            picture: None,
            has_picture: picture.is_some(),
            cover: cover_texture,
            brightness,
            accent: accent(color),
        }
    }

    /// If the picture cannot be read anymore, its cover takes its place.
    pub fn load_picture(&mut self, ctx: &egui::Context, picture: Option<&RgbImage>) {
        self.picture = Some(match picture {
            Some(picture) => {
                let size = [picture.width() as usize, picture.height() as usize];
                let image = ColorImage::from_rgb(size, picture.as_raw());
                ctx.load_texture("picture", image, TextureOptions::LINEAR)
            }
            None => self.backdrop.clone(),
        });
    }
}

/// The part of an image that fills an area without distorting it.
pub fn cover_uv(image: Vec2, area: Vec2) -> Rect {
    let scale = (area / image).max_elem();
    let visible = area / (image * scale);
    let hidden = Vec2::splat(1.0) - visible;
    let corner = pos2(hidden.x * CROP.x, hidden.y * CROP.y);
    Rect::from_min_size(corner, visible)
}

/// The same part of a picture, for a tile.
fn cover(picture: &RgbaImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let [tile_width, tile_height] = COVER_SIZE;
    let part_width = width.min(height * tile_width / tile_height).max(1);
    let part_height = height.min(width * tile_height / tile_width).max(1);
    let x = (width - part_width) as f32 * CROP.x;
    let y = (height - part_height) as f32 * CROP.y;
    let part = imageops::crop_imm(picture, x as u32, y as u32, part_width, part_height);
    shrink(&part.to_image(), tile_height)
}

pub fn shrink(image: &RgbaImage, limit: u32) -> RgbaImage {
    let longest = image.width().max(image.height());
    if longest <= limit {
        return image.clone();
    }
    let scaled = |side: u32| (side * limit / longest).max(1);
    let (width, height) = (scaled(image.width()), scaled(image.height()));
    imageops::resize(image, width, height, FilterType::Lanczos3)
}

/// The icon or cover as a huge, soft blur on a dark shade of its own color.
fn backdrop(icon: Option<&RgbaImage>, color: Color32) -> RgbaImage {
    let shade = |value: f32| {
        let hsva = Hsva::from(color);
        let shade = Color32::from(Hsva::new(hsva.h, hsva.s.min(0.65), value, 1.0));
        Rgba(shade.to_array())
    };
    let [width, height] = BACKDROP_SIZE;
    let mut canvas = RgbaImage::from_pixel(width, height, shade(0.12));

    let size = height + 20;
    let shape = match icon {
        Some(icon) => imageops::resize(icon, size, size, FilterType::Triangle),
        None => {
            let radius = size as f32 / 2.0;
            RgbaImage::from_fn(size, size, |x, y| {
                let distance = (x as f32 - radius).hypot(y as f32 - radius);
                let glow = shade(0.58);
                if distance < radius * 0.8 {
                    glow
                } else {
                    Rgba([0; 4])
                }
            })
        }
    };
    // To the right, away from the game's name.
    imageops::overlay(&mut canvas, &shape, i64::from(width - size) + 6, -10);
    let mut blurred = imageops::fast_blur(&canvas, 13.0);
    // Keeps bright icons from outshining the text in front of them.
    for channel in blurred.pixels_mut().flat_map(|pixel| &mut pixel.0[..3]) {
        *channel = (f32::from(*channel) * 0.72) as u8;
    }
    blurred
}

/// Dark pictures are shown as they are, and white ones at half their brightness.
fn comfortable_brightness(image: &RgbaImage) -> f32 {
    let sum: u64 = image
        .pixels()
        .map(|pixel| pixel.0[..3].iter().map(|c| u64::from(*c)).sum::<u64>())
        .sum();
    let channels = u64::from(image.width()) * u64::from(image.height()) * 3;
    let average = sum as f32 / channels as f32 / 255.0;
    (0.4 / average).clamp(0.5, 1.0)
}

/// The image's typical color, or `None` if it is black, white and grey.
fn typical_color(image: &RgbaImage) -> Option<Color32> {
    let mut sum = [0_u64; 3];
    let mut total = 0;
    for pixel in image.pixels() {
        let [red, green, blue, alpha] = pixel.0;
        let vividness = red.max(green).max(blue) - red.min(green).min(blue);
        if vividness < 32 {
            continue;
        }
        let weight = u64::from(vividness) * u64::from(alpha);
        total += weight;
        for (sum, channel) in sum.iter_mut().zip([red, green, blue]) {
            *sum += u64::from(channel) * weight;
        }
    }
    if total == 0 {
        return None;
    }
    let [red, green, blue] = sum.map(|sum| (sum / total) as u8);
    Some(Color32::from_rgb(red, green, blue))
}

/// A color for a game without an icon. The same path always gets the same one.
fn path_color(exe: &Path) -> Color32 {
    let mut hasher = DefaultHasher::new();
    exe.hash(&mut hasher);
    let hue = (hasher.finish() % 360) as f32 / 360.0;
    Hsva::new(hue, 0.6, 0.7, 1.0).into()
}

fn accent(color: Color32) -> Color32 {
    let Hsva { h, mut s, .. } = Hsva::from(color);
    // As vivid as the color allows: blue has to get much paler than yellow.
    loop {
        let accent = Color32::from(Hsva::new(h, s, 1.0, 1.0));
        if s <= 0.0 || luminance(accent) >= 0.32 {
            return accent;
        }
        s -= 0.02;
    }
}

/// As defined by the WCAG accessibility guidelines.
pub fn luminance(color: Color32) -> f32 {
    let [red, green, blue, _] = egui::Rgba::from(color).to_array();
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

#[cfg(test)]
mod tests {
    use eframe::egui::ecolor::Hsva;
    use image::Rgba;

    use super::*;
    use crate::theme::INK;

    #[test]
    fn icon_color_ignores_transparent_and_grey_pixels() {
        let mut icon = RgbaImage::from_pixel(4, 1, Rgba([0, 0, 0, 0]));
        icon.put_pixel(0, 0, Rgba([200, 20, 20, 255]));
        icon.put_pixel(1, 0, Rgba([128, 128, 128, 255]));
        icon.put_pixel(2, 0, Rgba([0, 255, 0, 0]));
        assert_eq!(typical_color(&icon), Some(Color32::from_rgb(200, 20, 20)));
    }

    #[test]
    fn a_grey_icon_has_no_color() {
        let icon = RgbaImage::from_pixel(2, 2, Rgba([90, 90, 90, 255]));
        assert_eq!(typical_color(&icon), None);
    }

    #[test]
    fn games_without_an_icon_get_their_own_lasting_color() {
        let doom = path_color(Path::new("/games/doom.exe"));
        assert_eq!(doom, path_color(Path::new("/games/doom.exe")));
        assert_ne!(doom, path_color(Path::new("/games/braid.exe")));
    }

    /// The Play button has dark text on the accent, whatever color the icon is.
    #[test]
    fn dark_text_is_readable_on_every_accent() {
        for hue in 0..36 {
            for (saturation, value) in [(1.0, 1.0), (1.0, 0.1), (0.3, 0.5), (0.0, 0.0)] {
                let color = Hsva::new(hue as f32 / 36.0, saturation, value, 1.0).into();
                let contrast = (luminance(accent(color)) + 0.05) / (luminance(INK) + 0.05);
                assert!(contrast >= 4.5, "{color:?}: {contrast}");
            }
        }
    }

    #[test]
    fn pictures_fill_an_area_without_distortion() {
        let area = vec2(200.0, 100.0);
        for picture in [vec2(400.0, 100.0), vec2(60.0, 90.0), vec2(20.0, 10.0)] {
            let part = cover_uv(picture, area);
            let shown = part.size() * picture;
            assert!((shown.x / shown.y - 2.0).abs() < 0.001, "{picture}: {part}");
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            assert!(all.expand(0.001).contains_rect(part), "{picture}: {part}");
            assert!(part.width().max(part.height()) > 0.999, "{picture}: {part}");
        }
    }

    #[test]
    fn covers_have_the_shape_of_a_tile() {
        for (width, height) in [(1600, 900), (600, 900), (3000, 100), (528, 748)] {
            let cover = cover(&RgbaImage::new(width, height));
            let (width, height) = cover.dimensions();
            assert!((width * 7).abs_diff(height * 5) <= 7, "{width} x {height}");
            assert!(width <= COVER_SIZE[0] && height <= COVER_SIZE[1]);
        }
        assert_eq!(cover(&RgbaImage::new(1, 1)).dimensions(), (1, 1));
    }

    #[test]
    fn only_bright_pictures_are_dimmed() {
        let brightness = |value: u8| {
            comfortable_brightness(&RgbaImage::from_pixel(
                2,
                2,
                Rgba([value, value, value, 255]),
            ))
        };
        assert_eq!(brightness(0), 1.0);
        assert_eq!(brightness(90), 1.0);
        assert!(brightness(160) < 1.0);
        assert_eq!(brightness(255), 0.5);
    }
}

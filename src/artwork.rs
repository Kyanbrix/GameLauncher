//! The pictures of games, both chosen and downloaded ones.
//!
//! The launcher keeps its own copies, so the originals can be moved or deleted.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
};

use image::{
    DynamicImage, ImageDecoder, ImageReader, ImageResult, Rgb, RgbImage, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};

use crate::{files, theme::INK};

/// Sharp enough for a large window, without filling up the graphics card.
const MAX_SIDE: u32 = 1600;

/// Opens any supported picture, ready to be shown.
pub fn read(file: &Path) -> ImageResult<RgbImage> {
    // Goes by the content, because downloaded pictures often have a wrong ending.
    let reader = ImageReader::open(file)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    // Photos can be saved lying on their side.
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    if picture.width().max(picture.height()) > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, FilterType::CatmullRom);
    }
    Ok(without_transparency(picture))
}

fn without_transparency(picture: DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let picture = picture.into_rgba8();
    let [r, g, b, _] = INK.to_array();
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0;
        let alpha = f32::from(alpha) / 255.0;
        let blend = |front: u8, back: u8| {
            (f32::from(front) * alpha + f32::from(back) * (1.0 - alpha)).round() as u8
        };
        Rgb([blend(red, r), blend(green, g), blend(blue, b)])
    })
}

/// The folder with the launcher's own copies.
pub struct ArtworkFolder(PathBuf);

impl ArtworkFolder {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Returns the name to load it by. No two games share a file.
    pub fn store(&self, exe: &Path, picture: &RgbImage) -> ImageResult<String> {
        let mut content = Vec::new();
        JpegEncoder::new_with_quality(&mut content, 90).encode_image(picture)?;
        let mut hasher = DefaultHasher::new();
        (exe, &content).hash(&mut hasher);
        let name = format!("{:016x}.jpg", hasher.finish());
        files::replace(&self.0.join(&name), &content)?;
        Ok(name)
    }

    /// Keeps a downloaded picture as it is, but refuses what cannot be shown.
    pub fn store_as(&self, name: &str, content: &[u8]) -> ImageResult<()> {
        image::load_from_memory(content)?;
        let file = self.file(name).ok_or(io::ErrorKind::InvalidFilename);
        let file = file.map_err(io::Error::from)?;
        Ok(files::replace(&file, content)?)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.file(name).is_some_and(|file| file.is_file())
    }

    pub fn load(&self, name: &str) -> Option<RgbImage> {
        read(&self.file(name)?).ok()
    }

    pub fn delete(&self, name: &str) {
        if let Some(file) = self.file(name) {
            // At worst, an unused picture stays behind.
            let _ = fs::remove_file(file);
        }
    }

    /// The names come from a file that could have been edited by hand.
    fn file(&self, name: &str) -> Option<PathBuf> {
        let is_plain = Path::new(name).file_name() == Some(name.as_ref());
        is_plain.then(|| self.0.join(name))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{Rgb, Rgba, RgbaImage};
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::theme::INK;

    fn folder() -> (TempDir, ArtworkFolder) {
        let dir = tempdir().unwrap();
        let folder = ArtworkFolder::new(dir.path().join("artwork"));
        (dir, folder)
    }

    fn is_close(a: Rgb<u8>, b: [u8; 3]) -> bool {
        a.0.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8)
    }

    #[test]
    fn reads_all_offered_formats_whatever_the_file_is_called() {
        let dir = tempdir().unwrap();
        for format in ["png", "jpg", "webp"] {
            let picture = RgbImage::from_pixel(40, 20, Rgb([200, 80, 40]));
            let file = dir.path().join(format!("picture.{format}"));
            picture.save(&file).unwrap();
            let renamed = dir.path().join("picture.png");
            fs::rename(file, &renamed).unwrap();
            let picture = read(&renamed).unwrap();
            assert_eq!(picture.dimensions(), (40, 20), "{format}");
            assert!(
                is_close(*picture.get_pixel(20, 10), [200, 80, 40]),
                "{format}"
            );
        }
    }

    #[test]
    fn large_pictures_are_shrunk_and_small_ones_are_not_enlarged() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("picture.png");
        RgbImage::new(3200, 1000).save(&file).unwrap();
        assert_eq!(read(&file).unwrap().dimensions(), (MAX_SIDE, 500));
        RgbImage::new(30, 90).save(&file).unwrap();
        assert_eq!(read(&file).unwrap().dimensions(), (30, 90));
    }

    #[test]
    fn transparent_parts_get_the_color_of_the_window() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("picture.png");
        let clear = RgbaImage::from_pixel(4, 4, Rgba([255, 255, 255, 0]));
        clear.save(&file).unwrap();
        let [red, green, blue, _] = INK.to_array();
        assert_eq!(read(&file).unwrap().get_pixel(1, 1).0, [red, green, blue]);
    }

    #[test]
    fn other_files_are_refused() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("picture.png");
        fs::write(&file, "not a picture").unwrap();
        assert!(read(&file).is_err());
        assert!(read(&dir.path().join("missing.png")).is_err());
    }

    #[test]
    fn stored_pictures_can_be_loaded_and_deleted() {
        let (_dir, folder) = folder();
        let picture = RgbImage::from_pixel(40, 20, Rgb([200, 80, 40]));
        let name = folder.store(Path::new("/a.exe"), &picture).unwrap();
        let loaded = folder.load(&name).unwrap();
        assert!(is_close(*loaded.get_pixel(20, 10), [200, 80, 40]));
        folder.delete(&name);
        assert!(folder.load(&name).is_none());
    }

    /// Otherwise removing one game would take the picture of the other.
    #[test]
    fn games_with_the_same_picture_have_their_own_copies() {
        let (_dir, folder) = folder();
        let picture = RgbImage::new(4, 4);
        let first = folder.store(Path::new("/a.exe"), &picture).unwrap();
        let second = folder.store(Path::new("/b.exe"), &picture).unwrap();
        folder.delete(&first);
        assert!(folder.load(&second).is_some());
    }

    #[test]
    fn only_files_in_the_folder_can_be_deleted() {
        let (dir, folder) = folder();
        let other = dir.path().join("library.json");
        fs::write(&other, "").unwrap();
        folder.delete("../library.json");
        folder.delete(other.to_str().unwrap());
        assert!(other.exists());
    }

    #[test]
    fn damaged_downloads_are_refused() {
        let (dir, folder) = folder();
        let file = dir.path().join("whole.jpg");
        RgbImage::from_pixel(64, 64, Rgb([200, 80, 40]))
            .save(&file)
            .unwrap();
        let whole = fs::read(file).unwrap();
        for damaged in [
            &b"<html>Not found</html>"[..],
            b"",
            &whole[..whole.len() / 4],
        ] {
            assert!(folder.store_as("co1.jpg", damaged).is_err());
            assert!(!folder.contains("co1.jpg"));
        }
        folder.store_as("co1.jpg", &whole).unwrap();
        assert!(folder.contains("co1.jpg"));
        assert!(folder.load("co1.jpg").is_some());
        assert!(folder.store_as("../co1.jpg", &whole).is_err());
    }
}

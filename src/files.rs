use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

/// Replaces a file's content, creating its folder if needed.
///
/// Writes to a temporary file first, so a crash cannot leave a half-written file.
pub fn replace(file: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = file.with_added_extension("tmp");
    let mut output = File::create(&temporary)?;
    output.write_all(content)?;
    output.sync_all()?;
    fs::rename(&temporary, file)
}

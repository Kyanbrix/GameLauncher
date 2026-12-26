use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

/// Replaces a file's content, creating its folder if needed.
///
/// Writes to a temporary file first, so a crash cannot leave a half-written file.
pub fn replace(file: &Path, content: &[u8]) -> io::Result<()> {
    replace_with(OpenOptions::new().write(true), file, content)
}

/// Like `replace`, but other users of the computer cannot read the file.
///
/// On Windows, only this user has access to the data folder anyway.
pub fn replace_private(file: &Path, content: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    replace_with(&mut options, file, content)
}

fn replace_with(options: &mut OpenOptions, file: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = file.with_added_extension("tmp");
    // One that was left behind by a crash could be readable for others.
    match fs::remove_file(&temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut output = options.create_new(true).open(&temporary)?;
    output.write_all(content)?;
    output.sync_all()?;
    fs::rename(&temporary, file)
}

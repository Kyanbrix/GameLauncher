//! The password that protects the Admin tab.
//!
//! It keeps people from changing the games inside the launcher. It cannot stop
//! someone who is able to edit or delete the launcher's files.

use std::{fmt, fs, io, path::PathBuf};

use argon2::{
    Argon2,
    password_hash::{Error as HashError, PasswordHasher, PasswordVerifier, phc::PasswordHash},
};

use crate::files;

const MIN_LENGTH: usize = 4;

/// Only a salted hash of the password is stored.
pub struct AdminPassword {
    file: PathBuf,
}

#[derive(Debug)]
pub enum PasswordError {
    TooShort,
    Wrong,
    AlreadySet,
    Damaged(PathBuf),
    File(io::Error),
}

impl fmt::Display for PasswordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "Use at least {MIN_LENGTH} characters."),
            Self::Wrong => write!(f, "That password is not correct."),
            Self::AlreadySet => write!(f, "A password was already created. Open Admin again."),
            Self::Damaged(file) => write!(
                f,
                "The saved password is damaged. Delete {} to create a new one.",
                file.display()
            ),
            Self::File(error) => write!(f, "The password file could not be used: {error}"),
        }
    }
}

impl AdminPassword {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    /// When in doubt there is a password, so that a file problem never unlocks Admin.
    pub fn is_set(&self) -> bool {
        self.file.try_exists().unwrap_or(true)
    }

    pub fn create(&self, new: &str) -> Result<(), PasswordError> {
        if self.is_set() {
            return Err(PasswordError::AlreadySet);
        }
        self.store(new)
    }

    pub fn check(&self, password: &str) -> Result<(), PasswordError> {
        let damaged = || PasswordError::Damaged(self.file.clone());
        let bytes = fs::read(&self.file).map_err(PasswordError::File)?;
        let hash = str::from_utf8(&bytes)
            .ok()
            .and_then(|text| PasswordHash::new(text).ok())
            .filter(|hash| hash.salt.is_some() && hash.hash.is_some())
            .ok_or_else(damaged)?;
        match Argon2::default().verify_password(password.as_bytes(), &hash) {
            Ok(()) => Ok(()),
            Err(HashError::PasswordInvalid) => Err(PasswordError::Wrong),
            Err(_) => Err(damaged()),
        }
    }

    pub fn change(&self, current: &str, new: &str) -> Result<(), PasswordError> {
        self.check(current)?;
        self.store(new)
    }

    fn store(&self, new: &str) -> Result<(), PasswordError> {
        if new.chars().count() < MIN_LENGTH {
            return Err(PasswordError::TooShort);
        }
        let hash: PasswordHash = Argon2::default()
            .hash_password(new.as_bytes())
            .map_err(|error| PasswordError::File(io::Error::other(error.to_string())))?;
        files::replace(&self.file, hash.to_string().as_bytes()).map_err(PasswordError::File)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::{TempDir, tempdir};

    use super::*;

    fn unset() -> (TempDir, AdminPassword) {
        let dir = tempdir().unwrap();
        let password = AdminPassword::new(dir.path().join("data/admin-password"));
        (dir, password)
    }

    #[test]
    fn only_the_created_password_is_accepted() {
        let (_dir, password) = unset();
        assert!(!password.is_set());
        password.create("open sesame").unwrap();
        assert!(password.is_set());
        password.check("open sesame").unwrap();
        for wrong in ["", "Open sesame", "open sesame "] {
            let error = password.check(wrong).unwrap_err();
            assert!(matches!(error, PasswordError::Wrong), "{error:?}");
        }
    }

    #[test]
    fn the_password_itself_is_not_saved() {
        let (_dir, password) = unset();
        password.create("open sesame").unwrap();
        let saved = fs::read_to_string(&password.file).unwrap();
        assert!(saved.starts_with("$argon2id$"), "{saved}");
        assert!(!saved.contains("sesame"));
    }

    #[test]
    fn an_existing_password_cannot_be_created_over() {
        let (_dir, password) = unset();
        password.create("first").unwrap();
        let error = password.create("second").unwrap_err();
        assert!(matches!(error, PasswordError::AlreadySet), "{error:?}");
        password.check("first").unwrap();
    }

    #[test]
    fn short_passwords_are_refused() {
        let (_dir, password) = unset();
        let error = password.create("abc").unwrap_err();
        assert!(matches!(error, PasswordError::TooShort), "{error:?}");
        assert!(!password.is_set());
    }

    #[test]
    fn changing_needs_the_current_password() {
        let (_dir, password) = unset();
        password.create("first").unwrap();
        let error = password.change("guess", "second").unwrap_err();
        assert!(matches!(error, PasswordError::Wrong), "{error:?}");
        password.check("first").unwrap();

        password.change("first", "second").unwrap();
        password.check("second").unwrap();
        assert!(password.check("first").is_err());
    }

    #[test]
    fn a_damaged_file_keeps_everyone_out() {
        for content in ["", "garbage", "$argon2id$v=19$m=19456,t=2,p=1"] {
            let dir = tempdir().unwrap();
            let password = AdminPassword::new(dir.path().join("admin-password"));
            fs::write(&password.file, content).unwrap();
            assert!(password.is_set());
            let error = password.check("").unwrap_err();
            assert!(matches!(error, PasswordError::Damaged(_)), "{error:?}");
            assert!(password.create("second").is_err());
        }
    }
}

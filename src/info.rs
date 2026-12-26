//! What is known about a game from igdb.com.

use serde::{Deserialize, Serialize};

const DAY: i64 = 24 * 60 * 60;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameInfo {
    pub id: u64,
    pub name: String,
    pub summary: String,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    /// In seconds since 1970, so it is negative for older games.
    pub released: Option<i64>,
    pub platforms: Vec<String>,
    pub links: Vec<Link>,
    /// Its page on igdb.com.
    pub url: String,
    /// The cover, the banner and the gallery are IDs of pictures on IGDB.
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub gallery: Vec<String>,
}

/// Whether a game was found on IGDB.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lookup {
    #[default]
    Pending,
    NotFound,
    /// The admin says that it has no match, so it is never looked up again.
    Declined,
    Found(Box<GameInfo>),
}

impl Lookup {
    pub fn info(&self) -> Option<&GameInfo> {
        match self {
            Self::Found(info) => Some(info),
            _ => None,
        }
    }

    pub fn is_pending(&self) -> bool {
        *self == Self::Pending
    }
}

impl GameInfo {
    pub fn release_date(&self) -> Option<String> {
        let (year, month, day) = date(self.released?);
        Some(format!("{} {day}, {year}", MONTHS[month - 1]))
    }

    /// Tells games with the same name apart.
    pub fn title_with_year(&self) -> String {
        match self.released {
            Some(released) => format!("{} ({})", self.name, date(released).0),
            None => self.name.clone(),
        }
    }

    /// The IDs of all its pictures, each one once.
    pub fn pictures(&self) -> Vec<&str> {
        let all = self.cover.iter().chain(&self.banner).chain(&self.gallery);
        let mut pictures = Vec::new();
        for picture in all.map(String::as_str) {
            if !pictures.contains(&picture) {
                pictures.push(picture);
            }
        }
        pictures
    }
}

/// The year, month and day in the Gregorian calendar.
///
/// It counts in eras of 400 years, which all have the same number of days, and
/// lets the year start in March, so that leap days are at its end.
fn date(time: i64) -> (i64, usize, i64) {
    let days = time.div_euclid(DAY) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as usize, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn released(time: Option<i64>) -> GameInfo {
        GameInfo {
            name: "Roblox".into(),
            released: time,
            ..GameInfo::default()
        }
    }

    #[test]
    fn release_dates_are_written_out() {
        for (time, date) in [
            (1_157_068_800, "September 1, 2006"),
            (951_782_400, "February 29, 2000"),
            (-1, "December 31, 1969"),
        ] {
            assert_eq!(released(Some(time)).release_date().as_deref(), Some(date));
        }
        assert_eq!(released(None).release_date(), None);
    }

    #[test]
    fn the_year_tells_games_with_the_same_name_apart() {
        assert_eq!(
            released(Some(1_157_068_800)).title_with_year(),
            "Roblox (2006)"
        );
        assert_eq!(released(None).title_with_year(), "Roblox");
    }

    #[test]
    fn pictures_are_listed_once() {
        let info = GameInfo {
            cover: Some("cover".into()),
            banner: Some("first".into()),
            gallery: vec!["first".into(), "second".into()],
            ..GameInfo::default()
        };
        assert_eq!(info.pictures(), ["cover", "first", "second"]);
        assert!(GameInfo::default().pictures().is_empty());
    }
}

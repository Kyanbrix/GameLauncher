//! Puts into words how long and how recently a game was played.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::library::Game;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const TWO_HOURS: u64 = 2 * HOUR;
const DAY: u64 = 24 * HOUR;

/// The current time in seconds, as it is saved and compared everywhere.
pub fn now() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| time.as_secs())
}

pub fn describe(game: &Game, is_running: bool, now: u64) -> String {
    let Some(last_played) = game.last_played else {
        return "No playtime yet".to_owned();
    };
    let played = duration(game.playtime);
    if is_running {
        return format!("{played} played");
    }
    let ago = ago(now.saturating_sub(last_played));
    format!("{played} played, last played {ago}")
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..MINUTE => "Less than a minute".to_owned(),
        MINUTE..TWO_HOURS => count(seconds / MINUTE, "minute"),
        _ => {
            let (hours, tenths) = (seconds / HOUR, seconds % HOUR * 10 / HOUR);
            if hours >= 100 || tenths == 0 {
                format!("{hours} hours")
            } else {
                format!("{hours}.{tenths} hours")
            }
        }
    }
}

/// Avoids words like "yesterday", which depend on the time zone.
fn ago(seconds: u64) -> String {
    let days = seconds / DAY;
    let time = match seconds {
        0..MINUTE => return "just now".to_owned(),
        MINUTE..HOUR => count(seconds / MINUTE, "minute"),
        HOUR..DAY => count(seconds / HOUR, "hour"),
        _ if days < 14 => count(days, "day"),
        _ if days < 60 => count(days / 7, "week"),
        _ if days < 365 => count(days / 30, "month"),
        _ => count(days / 365, "year"),
    };
    format!("{time} ago")
}

fn count(number: u64, unit: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {unit}{plural}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn described(playtime: u64, ago: u64) -> String {
        let game = Game {
            playtime,
            last_played: Some(1000 * DAY - ago),
            ..Game::default()
        };
        describe(&game, false, 1000 * DAY)
    }

    #[test]
    fn a_game_without_playtime_says_so() {
        assert_eq!(describe(&Game::default(), false, DAY), "No playtime yet");
    }

    #[test]
    fn playtime_is_rounded_to_what_matters() {
        for (seconds, text) in [
            (20, "Less than a minute played"),
            (60, "1 minute played"),
            (119 * 60 + 59, "119 minutes played"),
            (2 * HOUR, "2 hours played"),
            (3 * HOUR + 30 * 60, "3.5 hours played"),
            // Rounding up would claim more than was played.
            (100 * HOUR - 1, "99.9 hours played"),
            (250 * HOUR + 1800, "250 hours played"),
        ] {
            let text = format!("{text}, last played just now");
            assert_eq!(described(seconds, 0), text);
        }
    }

    #[test]
    fn the_last_time_is_told_in_the_largest_fitting_unit() {
        for (seconds, text) in [
            (59, "just now"),
            (60, "1 minute ago"),
            (5 * HOUR, "5 hours ago"),
            (DAY, "1 day ago"),
            (13 * DAY, "13 days ago"),
            (14 * DAY, "2 weeks ago"),
            (90 * DAY, "3 months ago"),
            (364 * DAY, "12 months ago"),
            (800 * DAY, "2 years ago"),
        ] {
            let text = format!("2 hours played, last played {text}");
            assert_eq!(described(2 * HOUR, seconds), text);
        }
    }

    #[test]
    fn a_running_game_was_not_last_played_some_time_ago() {
        let game = Game {
            playtime: 5 * HOUR,
            last_played: Some(DAY),
            ..Game::default()
        };
        assert_eq!(describe(&game, true, DAY + 30), "5 hours played");
    }

    #[test]
    fn a_clock_that_was_set_back_does_no_harm() {
        let game = Game {
            playtime: HOUR,
            last_played: Some(2 * DAY),
            ..Game::default()
        };
        let text = describe(&game, false, DAY);
        assert_eq!(text, "60 minutes played, last played just now");
    }
}

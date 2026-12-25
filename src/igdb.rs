//! Gets information about games from igdb.com.

use serde::Deserialize;

use crate::info::{GameInfo, Link};

const FIELDS: &str = "name,alternative_names.name,summary,url,first_release_date,\
    total_rating_count,genres.name,cover.image_id,artworks.image_id,screenshots.image_id,\
    platforms.name,involved_companies.developer,involved_companies.publisher,\
    involved_companies.company.name,websites.url,websites.type.type";
const GALLERY_SIZE: usize = 10;

/// A game that could be the one that was searched for.
struct Candidate {
    info: GameInfo,
    other_names: Vec<String>,
    /// How many people rated it, which shows how well known it is.
    ratings: u64,
}

/// A game the way IGDB describes it. It leaves out whatever it does not know.
#[derive(Deserialize)]
struct Answer {
    id: u64,
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    url: String,
    first_release_date: Option<i64>,
    #[serde(default)]
    total_rating_count: u64,
    #[serde(default)]
    alternative_names: Vec<Named>,
    #[serde(default)]
    genres: Vec<Named>,
    #[serde(default)]
    platforms: Vec<Named>,
    cover: Option<Picture>,
    #[serde(default)]
    artworks: Vec<Picture>,
    #[serde(default)]
    screenshots: Vec<Picture>,
    #[serde(default)]
    involved_companies: Vec<Involvement>,
    #[serde(default)]
    websites: Vec<Website>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Picture {
    #[serde(default)]
    image_id: String,
}

#[derive(Deserialize)]
struct Involvement {
    company: Option<Named>,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    publisher: bool,
}

#[derive(Deserialize)]
struct Website {
    #[serde(default)]
    url: String,
    #[serde(rename = "type")]
    kind: Option<WebsiteKind>,
}

#[derive(Deserialize)]
struct WebsiteKind {
    #[serde(rename = "type", default)]
    name: String,
}

fn search_query(text: &str) -> String {
    let is_special = |c: char| c.is_control() || c == '"' || c == '\\';
    let text = text.replace(is_special, " ");
    format!("search \"{text}\"; fields {FIELDS}; where version_parent = null; limit 20;")
}

fn parse_games(json: &[u8]) -> serde_json::Result<Vec<Candidate>> {
    let answers: Vec<Answer> = serde_json::from_slice(json)?;
    Ok(answers.into_iter().map(Candidate::from).collect())
}

impl From<Answer> for Candidate {
    fn from(answer: Answer) -> Self {
        let screenshots = picture_ids(answer.screenshots);
        let artworks = picture_ids(answer.artworks);
        let banner = artworks.first().or(screenshots.first()).cloned();
        let mut gallery = if screenshots.is_empty() {
            artworks
        } else {
            screenshots
        };
        gallery.truncate(GALLERY_SIZE);

        let companies = |is_involved: fn(&Involvement) -> bool| {
            let companies = answer.involved_companies.iter();
            let involved = companies.filter(|company| is_involved(company));
            let names = involved.filter_map(|company| Some(company.company.as_ref()?.name.clone()));
            names.filter(|name| !name.is_empty()).collect()
        };
        let links = answer.websites.into_iter().filter(|site| is_web(&site.url));
        Self {
            info: GameInfo {
                id: answer.id,
                name: answer.name,
                summary: answer.summary,
                genres: names(answer.genres),
                publishers: companies(|company| company.publisher),
                developers: companies(|company| company.developer),
                released: answer.first_release_date,
                platforms: names(answer.platforms),
                links: links.map(Link::from).collect(),
                url: Some(answer.url)
                    .filter(|url| is_web(url))
                    .unwrap_or_default(),
                cover: picture_ids(answer.cover).pop(),
                banner,
                gallery,
            },
            other_names: names(answer.alternative_names),
            ratings: answer.total_rating_count,
        }
    }
}

impl From<Website> for Link {
    fn from(site: Website) -> Self {
        let name = site.kind.map(|kind| kind.name);
        Self {
            name: name
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Website".to_owned()),
            url: site.url,
        }
    }
}

fn names(named: Vec<Named>) -> Vec<String> {
    let names = named.into_iter().map(|named| named.name);
    names.filter(|name| !name.is_empty()).collect()
}

/// The IDs become file names, so anything unusual is left out.
fn picture_ids(pictures: impl IntoIterator<Item = Picture>) -> Vec<String> {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let ids = pictures.into_iter().map(|picture| picture.image_id);
    ids.filter(|id| !id.is_empty() && id.chars().all(is_plain))
        .collect()
}

/// Other links could do more than open a page.
fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Rather finds nothing than the wrong game: only the same name counts.
fn best_match(name: &str, candidates: Vec<Candidate>) -> Option<GameInfo> {
    let name = simplified(name);
    if name.is_empty() {
        return None;
    }
    let is_match = |candidate: &Candidate| {
        let mut names = candidate.other_names.iter().chain([&candidate.info.name]);
        names.any(|other| simplified(other) == name)
    };
    let matches = candidates.into_iter().filter(is_match);
    let best = matches.max_by_key(|candidate| candidate.ratings)?;
    Some(best.info)
}

fn simplified(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_on_the_page_is_read() {
        let json = r#"[{
            "id": 11, "name": "Roblox", "summary": "Play together.",
            "url": "https://www.igdb.com/games/roblox",
            "first_release_date": 1157068800, "total_rating_count": 9,
            "alternative_names": [{"id": 1, "name": "RBLX"}],
            "genres": [{"id": 1, "name": "Adventure"}, {"id": 2, "name": "Platform"}],
            "platforms": [{"id": 6, "name": "PC"}, {"id": 7, "name": "Xbox One"}],
            "cover": {"id": 1, "image_id": "co1"},
            "artworks": [{"id": 1, "image_id": "ar1"}, {"id": 2, "image_id": "ar2"}],
            "screenshots": [{"id": 1, "image_id": "sc1"}, {"id": 2, "image_id": "sc2"}],
            "involved_companies": [
                {"id": 1, "company": {"id": 1, "name": "Maker"}, "developer": true, "publisher": false},
                {"id": 2, "company": {"id": 2, "name": "Seller"}, "developer": false, "publisher": true}
            ],
            "websites": [
                {"id": 1, "url": "https://roblox.com", "type": {"id": 1, "type": "Official Website"}},
                {"id": 2, "url": "https://example.com"}
            ]
        }]"#;
        let link = |name: &str, url: &str| Link {
            name: name.into(),
            url: url.into(),
        };
        let game = parse_games(json.as_bytes()).unwrap().remove(0);
        let expected = GameInfo {
            id: 11,
            name: "Roblox".into(),
            summary: "Play together.".into(),
            genres: vec!["Adventure".into(), "Platform".into()],
            publishers: vec!["Seller".into()],
            developers: vec!["Maker".into()],
            released: Some(1_157_068_800),
            platforms: vec!["PC".into(), "Xbox One".into()],
            links: vec![
                link("Official Website", "https://roblox.com"),
                link("Website", "https://example.com"),
            ],
            url: "https://www.igdb.com/games/roblox".into(),
            cover: Some("co1".into()),
            banner: Some("ar1".into()),
            gallery: vec!["sc1".into(), "sc2".into()],
        };
        assert_eq!(game.info, expected);
        assert_eq!((game.other_names, game.ratings), (vec!["RBLX".into()], 9));
    }

    #[test]
    fn a_game_with_only_a_name_is_read() {
        let games = parse_games(br#"[{"id": 1, "name": "Doom"}]"#).unwrap();
        let expected = GameInfo {
            id: 1,
            name: "Doom".into(),
            ..GameInfo::default()
        };
        assert_eq!(games[0].info, expected);
    }

    #[test]
    fn missing_pictures_are_replaced_by_others() {
        let pictures = |kind: &str, count: usize| {
            let ids: Vec<_> = (0..count)
                .map(|n| format!(r#"{{"image_id": "{kind}{n}"}}"#))
                .collect();
            let json = format!(
                r#"[{{"id": 1, "name": "", "{kind}": [{}]}}]"#,
                ids.join(",")
            );
            parse_games(json.as_bytes()).unwrap().remove(0).info
        };
        let info = pictures("screenshots", 12);
        assert_eq!(info.banner.as_deref(), Some("screenshots0"));
        assert_eq!(info.gallery.len(), 10);
        assert_eq!(pictures("artworks", 2).gallery, ["artworks0", "artworks1"]);
    }

    /// The IDs become file names, and the links are opened in the browser.
    #[test]
    fn unsafe_picture_ids_and_links_are_dropped() {
        let json = r#"[{
            "id": 1, "name": "Doom", "url": "file:///etc/passwd",
            "cover": {"image_id": "../x"},
            "screenshots": [{"image_id": ""}, {"image_id": "a/b"}, {"image_id": "ok_1-2"}],
            "websites": [{"url": "javascript:alert(1)"}, {"url": "http://example.com"}]
        }]"#;
        let info = parse_games(json.as_bytes()).unwrap().remove(0).info;
        assert_eq!((info.url.as_str(), info.cover), ("", None));
        assert_eq!(info.gallery, ["ok_1-2"]);
        let links: Vec<_> = info.links.iter().map(|link| link.url.as_str()).collect();
        assert_eq!(links, ["http://example.com"]);
    }

    #[test]
    fn quotes_cannot_break_the_query() {
        let query = search_query("a\"; fields *; \\\n");
        assert!(
            query.starts_with("search \"a ; fields *;   \"; fields name,"),
            "{query}"
        );
        assert_eq!(query.matches('"').count(), 2);
    }

    fn candidate(name: &str, other_names: &[&str], ratings: u64) -> Candidate {
        Candidate {
            info: GameInfo {
                id: ratings,
                name: name.into(),
                ..GameInfo::default()
            },
            other_names: other_names.iter().map(|name| (*name).into()).collect(),
            ratings,
        }
    }

    #[test]
    fn only_the_same_name_is_a_match() {
        let matches =
            |app: &str, game: &str| best_match(app, vec![candidate(game, &[], 5)]).is_some();
        assert!(matches("ROBLOX™", "Roblox"));
        assert!(matches("Baldurs Gate 3", "Baldur's Gate 3"));
        assert!(matches("東方", "東方"));
        assert!(!matches("Discord", "Discord Bot Maker"));
        assert!(!matches("Doom", "Doom II"));
        assert!(!matches("???", "!!!"));
    }

    #[test]
    fn another_name_of_a_game_also_matches() {
        let games = vec![candidate("Counter-Strike 2", &["CS2", "CS 2"], 5)];
        assert_eq!(best_match("cs2", games).unwrap().name, "Counter-Strike 2");
    }

    #[test]
    fn the_best_known_game_wins() {
        let games = vec![
            candidate("Doom", &[], 3),
            candidate("DOOM", &[], 900),
            candidate("Doom", &[], 20),
        ];
        assert_eq!(best_match("Doom", games).unwrap().id, 900);
    }
}

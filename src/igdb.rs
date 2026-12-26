//! Gets information about games from igdb.com.

use std::{
    collections::VecDeque,
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use eframe::egui;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;
use ureq::{
    Agent,
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

use crate::{
    artwork::ArtworkFolder,
    files,
    info::{GameInfo, Link},
};

const FIELDS: &str = "name,alternative_names.name,summary,url,first_release_date,\
    total_rating_count,genres.name,cover.image_id,artworks.image_id,screenshots.image_id,\
    platforms.name,involved_companies.developer,involved_companies.publisher,\
    involved_companies.company.name,websites.url,websites.type.type";
/// IGDB never sends more games at once.
pub const MAX_REFRESHED: usize = 500;
const GALLERY_SIZE: usize = 10;
const TIMEOUT: Duration = Duration::from_secs(20);
/// IGDB answers at most four requests per second.
const PAUSE: Duration = Duration::from_millis(250);

/// What IGDB gives to everyone who wants to use it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub client_id: String,
    pub client_secret: String,
}

impl Key {
    pub fn load(file: &Path) -> Option<Self> {
        let key: Self = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        (!key.client_id.is_empty() && !key.client_secret.is_empty()).then_some(key)
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        files::replace_private(file, &serde_json::to_vec_pretty(self)?)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    KeyRefused,
    Unreachable,
    /// This one answer made no sense.
    Confusing,
}

impl Problem {
    /// Whether other requests would fail as well.
    pub fn concerns_everything(self) -> bool {
        match self {
            Self::KeyRefused | Self::Unreachable => true,
            Self::Confusing => false,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::KeyRefused => "IGDB did not accept the key. Check it under IGDB key.",
            Self::Confusing => "IGDB's answer could not be understood. Try another name.",
            Self::Unreachable => {
                "IGDB could not be reached. Information about apps will be filled in later."
            }
        })
    }
}

#[derive(Debug)]
pub enum Request {
    Find {
        exe: PathBuf,
        name: String,
    },
    /// Lists everything that could be meant.
    Search(String),
    /// Asks again about the games with these IDs, at most `MAX_REFRESHED`.
    Refresh(Vec<u64>),
    /// Downloads the pictures that are not there yet.
    Pictures {
        exe: PathBuf,
        info: Box<GameInfo>,
    },
}

#[derive(Debug)]
pub enum Reply {
    Found {
        exe: PathBuf,
        /// The name that was looked up.
        name: String,
        info: Option<Box<GameInfo>>,
    },
    Candidates {
        text: String,
        games: Result<Vec<GameInfo>, Problem>,
    },
    /// What IGDB says about a game now. Its pictures are already there.
    Refreshed(Box<GameInfo>),
    /// Some of its pictures arrived.
    Pictures {
        exe: PathBuf,
    },
    Failed(Problem),
}

/// Answers requests on a thread, which ends when the sender is dropped.
pub fn start(
    ctx: &egui::Context,
    key: Key,
    pictures: PathBuf,
) -> (Sender<Request>, Receiver<Reply>) {
    let (request_sender, requests) = mpsc::channel();
    let (reply_sender, replies) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        let folder = ArtworkFolder::new(pictures);
        let mut client = Client::new(key, Servers::default());
        let mut waiting = VecDeque::new();
        loop {
            if waiting.is_empty() {
                let Ok(request) = requests.recv() else { return };
                waiting.push_back(request);
            }
            loop {
                match requests.try_recv() {
                    Ok(request) => waiting.push_back(request),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
            let Some(request) = next(&mut waiting) else {
                continue;
            };
            let mut failed = false;
            client.answer(request, &folder, &mut |reply| {
                failed |= matches!(reply, Reply::Failed(problem) if problem.concerns_everything());
                // Sending only fails when nobody is interested any more.
                let _ = reply_sender.send(reply);
                ctx.request_repaint();
            });
            if failed {
                // The others would fail as well, each after a long wait.
                waiting.retain(|request| {
                    !matches!(request, Request::Find { .. } | Request::Refresh(_))
                });
            }
        }
    });
    (request_sender, replies)
}

/// Someone is waiting for the result of a search, so it goes first.
fn next(waiting: &mut VecDeque<Request>) -> Option<Request> {
    let search = |request: &Request| matches!(request, Request::Search(_));
    waiting.remove(waiting.iter().position(search).unwrap_or(0))
}

pub fn picture_file(id: &str) -> String {
    format!("{id}.jpg")
}

/// Where to send requests.
struct Servers {
    token: String,
    games: String,
    pictures: String,
}

impl Default for Servers {
    fn default() -> Self {
        Self {
            token: "https://id.twitch.tv/oauth2/token".to_owned(),
            games: "https://api.igdb.com/v4/games".to_owned(),
            pictures: "https://images.igdb.com/igdb/image/upload".to_owned(),
        }
    }
}

struct Client {
    agent: Agent,
    key: Key,
    servers: Servers,
    /// Works for about 60 days.
    token: Option<String>,
    last_request: Option<Instant>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

impl Client {
    fn new(key: Key, servers: Servers) -> Self {
        let tls = TlsConfig::builder();
        let tls = if cfg!(windows) {
            // Virus scanners and company networks add their own certificates to Windows.
            tls.provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
        } else {
            tls.provider(TlsProvider::Rustls)
        };
        let config = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .tls_config(tls.build());
        Self {
            agent: config.build().into(),
            key,
            servers,
            token: None,
            last_request: None,
        }
    }

    fn answer(&mut self, request: Request, folder: &ArtworkFolder, reply: &mut dyn FnMut(Reply)) {
        match request {
            Request::Find { exe, name } => reply(match self.games(&search_query(&name)) {
                Ok(games) => Reply::Found {
                    info: best_match(&name, games).map(Box::new),
                    exe,
                    name,
                },
                Err(problem) => Reply::Failed(problem),
            }),
            Request::Search(text) => {
                let games = self.games(&search_query(&text));
                let games = games.map(|games| games.into_iter().map(|game| game.info).collect());
                reply(Reply::Candidates { text, games });
            }
            Request::Refresh(ids) => match self.games(&refresh_query(&ids)) {
                Ok(games) => {
                    for Candidate { info, .. } in games {
                        for id in info.pictures() {
                            self.fetch_picture(id, info.cover.as_deref() == Some(id), folder);
                        }
                        reply(Reply::Refreshed(Box::new(info)));
                    }
                }
                Err(problem) => reply(Reply::Failed(problem)),
            },
            Request::Pictures { exe, info } => {
                for id in info.pictures() {
                    let is_cover = info.cover.as_deref() == Some(id);
                    // One that is missing is tried again at the next start.
                    self.fetch_picture(id, is_cover, folder);
                    if is_cover {
                        reply(Reply::Pictures { exe: exe.clone() });
                    }
                }
                reply(Reply::Pictures { exe });
            }
        }
    }

    fn games(&mut self, query: &str) -> Result<Vec<Candidate>, Problem> {
        let mut was_refused = false;
        let mut was_too_fast = false;
        loop {
            let token = match &self.token {
                Some(token) => token.clone(),
                None => {
                    let token = self.new_token()?;
                    self.token.insert(token).clone()
                }
            };
            if let Some(last_request) = self.last_request {
                thread::sleep(PAUSE.saturating_sub(last_request.elapsed()));
            }
            let request = self
                .agent
                .post(&self.servers.games)
                .header("Client-ID", &self.key.client_id)
                .header("Authorization", format!("Bearer {token}"));
            let answer = request.send(query);
            self.last_request = Some(Instant::now());
            match read(answer)? {
                (200, content) => {
                    return parse_games(&content).map_err(|_| Problem::Confusing);
                }
                (401, _) => {
                    self.token = None;
                    if was_refused {
                        return Err(Problem::KeyRefused);
                    }
                    was_refused = true;
                }
                (429, _) if !was_too_fast => {
                    was_too_fast = true;
                    thread::sleep(Duration::from_secs(1));
                }
                (403 | 429, _) => return Err(Problem::Unreachable),
                _ => return Err(Problem::Confusing),
            }
        }
    }

    fn new_token(&self) -> Result<String, Problem> {
        let answer = self.agent.post(&self.servers.token).send_form([
            ("client_id", self.key.client_id.as_str()),
            ("client_secret", self.key.client_secret.as_str()),
            ("grant_type", "client_credentials"),
        ]);
        match read(answer)? {
            (200, content) => {
                let token: Token =
                    serde_json::from_slice(&content).map_err(|_| Problem::Unreachable)?;
                Ok(token.access_token)
            }
            (400 | 401 | 403, _) => Err(Problem::KeyRefused),
            _ => Err(Problem::Unreachable),
        }
    }

    fn fetch_picture(&self, id: &str, is_cover: bool, folder: &ArtworkFolder) {
        let file = picture_file(id);
        if folder.contains(&file) {
            return;
        }
        let size = if is_cover {
            "t_cover_big_2x"
        } else {
            "t_screenshot_huge"
        };
        let address = format!("{}/{size}/{id}.jpg", self.servers.pictures);
        if let Ok((200, content)) = read(self.agent.get(address).call()) {
            // A damaged one is as good as none.
            let _ = folder.store_as(&file, &content);
        }
    }
}

/// The status and the content.
fn read(answer: Result<Response<ureq::Body>, ureq::Error>) -> Result<(u16, Vec<u8>), Problem> {
    let mut answer = answer.map_err(|_| Problem::Unreachable)?;
    let content = answer.body_mut().read_to_vec();
    let content = content.map_err(|_| Problem::Unreachable)?;
    Ok((answer.status().as_u16(), content))
}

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
    #[serde(default, deserialize_with = "lenient")]
    summary: String,
    #[serde(default, deserialize_with = "lenient")]
    url: String,
    #[serde(default, deserialize_with = "lenient")]
    first_release_date: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    total_rating_count: f64,
    #[serde(default, deserialize_with = "lenient_list")]
    alternative_names: Vec<Named>,
    #[serde(default, deserialize_with = "lenient_list")]
    genres: Vec<Named>,
    #[serde(default, deserialize_with = "lenient_list")]
    platforms: Vec<Named>,
    #[serde(default, deserialize_with = "lenient")]
    cover: Option<Picture>,
    #[serde(default, deserialize_with = "lenient_list")]
    artworks: Vec<Picture>,
    #[serde(default, deserialize_with = "lenient_list")]
    screenshots: Vec<Picture>,
    #[serde(default, deserialize_with = "lenient_list")]
    involved_companies: Vec<Involvement>,
    #[serde(default, deserialize_with = "lenient_list")]
    websites: Vec<Website>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default, deserialize_with = "lenient")]
    name: String,
}

#[derive(Deserialize)]
struct Picture {
    #[serde(default, deserialize_with = "lenient")]
    image_id: String,
}

#[derive(Deserialize)]
struct Involvement {
    #[serde(default, deserialize_with = "lenient")]
    company: Option<Named>,
    #[serde(default, deserialize_with = "lenient")]
    developer: bool,
    #[serde(default, deserialize_with = "lenient")]
    publisher: bool,
}

#[derive(Deserialize)]
struct Website {
    #[serde(default, deserialize_with = "lenient")]
    url: String,
    #[serde(rename = "type", default, deserialize_with = "lenient")]
    kind: Option<WebsiteKind>,
}

#[derive(Deserialize)]
struct WebsiteKind {
    #[serde(rename = "type", default, deserialize_with = "lenient")]
    name: String,
}

/// Treats a value that makes no sense like a missing one.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Leaves out the entries that make no sense.
fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let values: Vec<Value> = lenient(deserializer)?;
    Ok(understood(values))
}

fn understood<T: DeserializeOwned>(values: Vec<Value>) -> Vec<T> {
    let values = values.into_iter();
    values
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect()
}

fn search_query(text: &str) -> String {
    let is_special = |c: char| c.is_control() || c == '"' || c == '\\';
    let text = text.replace(is_special, " ");
    format!("search \"{text}\"; fields {FIELDS}; where version_parent = null; limit 20;")
}

fn refresh_query(ids: &[u64]) -> String {
    let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
    let ids = ids.join(",");
    format!("fields {FIELDS}; where id = ({ids}); limit {MAX_REFRESHED};")
}

fn parse_games(json: &[u8]) -> serde_json::Result<Vec<Candidate>> {
    let answers: Vec<Answer> = understood(serde_json::from_slice(json)?);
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
            ratings: answer.total_rating_count as u64,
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
    // Of several equal ones, this finds the last, but IGDB lists the best result first.
    let best = matches.rev().max_by_key(|candidate| candidate.ratings)?;
    Some(best.info)
}

fn simplified(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use tempfile::{TempDir, tempdir};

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
    fn odd_parts_of_an_answer_are_left_out() {
        let json = r#"[
            {"id": 1},
            7,
            {"id": 2, "name": "Doom", "summary": null, "url": 5, "genres": null,
             "total_rating_count": 3.0, "first_release_date": "1993", "cover": 12,
             "platforms": [6, {"id": 6, "name": "PC"}, {"name": null}],
             "screenshots": [{"image_id": null}, {"image_id": "sc1"}],
             "involved_companies": [
                 {"company": 3, "developer": true},
                 {"company": {"name": "Maker"}, "developer": true, "publisher": null}
             ],
             "websites": [{"url": "https://example.com", "type": 1}]}
        ]"#;
        let mut games = parse_games(json.as_bytes()).unwrap();
        assert_eq!(games.len(), 1);
        let game = games.remove(0);
        assert_eq!(game.ratings, 3);
        let expected = GameInfo {
            id: 2,
            name: "Doom".into(),
            developers: vec!["Maker".into()],
            platforms: vec!["PC".into()],
            links: vec![Link {
                name: "Website".into(),
                url: "https://example.com".into(),
            }],
            banner: Some("sc1".into()),
            gallery: vec!["sc1".into()],
            ..GameInfo::default()
        };
        assert_eq!(game.info, expected);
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

        // IGDB lists the best result first.
        let mut games = vec![candidate("Doom", &[], 0), candidate("Doom", &[], 0)];
        games[0].info.id = 1;
        assert_eq!(best_match("Doom", games).unwrap().id, 1);
    }

    const TOKEN: &str = r#"{"access_token": "secret-token", "expires_in": 5000000}"#;
    const DOOM: &str = r#"[{"id": 1, "name": "Doom"}]"#;

    /// Gives these answers one after another, and passes on what it was asked.
    fn server(answers: Vec<(u16, Vec<u8>)>) -> (Servers, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sender, requests) = mpsc::channel();
        thread::spawn(move || {
            for (status, content) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                while !is_complete(&request) {
                    let mut part = [0; 4096];
                    let length = stream.read(&mut part).unwrap();
                    assert!(length > 0, "the request ended early");
                    request.extend_from_slice(&part[..length]);
                }
                let _ = sender.send(String::from_utf8(request).unwrap());
                let head = format!(
                    "HTTP/1.1 {status} Answer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&content).unwrap();
            }
        });
        let servers = Servers {
            token: format!("{address}/token"),
            games: format!("{address}/games"),
            pictures: format!("{address}/pictures"),
        };
        (servers, requests)
    }

    fn is_complete(request: &[u8]) -> bool {
        let request = String::from_utf8_lossy(request).into_owned();
        let Some((head, body)) = request.split_once("\r\n\r\n") else {
            return false;
        };
        let head = head.to_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "));
        body.len() >= length.map_or(0, |length| length.parse().unwrap())
    }

    fn text(status: u16, content: &str) -> (u16, Vec<u8>) {
        (status, content.as_bytes().to_vec())
    }

    fn key() -> Key {
        Key {
            client_id: "my-id".into(),
            client_secret: "my-secret".into(),
        }
    }

    /// All replies to a request, with a folder for pictures.
    fn ask(servers: Servers, request: Request) -> (TempDir, Vec<Reply>) {
        let dir = tempdir().unwrap();
        let folder = ArtworkFolder::new(dir.path().to_owned());
        let mut replies = Vec::new();
        let mut client = Client::new(key(), servers);
        client.answer(request, &folder, &mut |reply| replies.push(reply));
        (dir, replies)
    }

    fn find_doom() -> Request {
        Request::Find {
            exe: "/games/doom.exe".into(),
            name: "Doom".into(),
        }
    }

    fn is_doom(replies: &[Reply]) -> bool {
        matches!(replies, [Reply::Found { exe, name, info: Some(info) }]
            if exe == Path::new("/games/doom.exe") && name == "Doom" && info.name == "Doom")
    }

    #[test]
    fn a_game_is_found() {
        let (servers, requests) = server(vec![text(200, TOKEN), text(200, DOOM)]);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(is_doom(&replies), "{replies:?}");

        let requests: Vec<_> = requests.try_iter().collect();
        assert!(requests[0].starts_with("POST /token "), "{}", requests[0]);
        for field in [
            "client_id=my-id",
            "client_secret=my-secret",
            "grant_type=client_credentials",
        ] {
            assert!(requests[0].contains(field), "{}", requests[0]);
        }
        assert!(requests[1].starts_with("POST /games "), "{}", requests[1]);
        let head = requests[1].to_lowercase();
        assert!(head.contains("client-id: my-id"), "{head}");
        assert!(
            head.contains("authorization: bearer secret-token"),
            "{head}"
        );
        assert!(requests[1].ends_with(&search_query("Doom")));
    }

    #[test]
    fn a_game_that_is_not_there_is_not_a_problem() {
        let (servers, _) = server(vec![text(200, TOKEN), text(200, "[]")]);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(matches!(&replies[..], [Reply::Found { info: None, .. }]));
    }

    #[test]
    fn a_search_lists_all_games() {
        let games = r#"[{"id": 1, "name": "Doom II"}, {"id": 2, "name": "Doom 3"}]"#;
        let (servers, _) = server(vec![text(200, TOKEN), text(200, games)]);
        let (_dir, replies) = ask(servers, Request::Search("Doom".into()));
        let [Reply::Candidates { text, games }] = &replies[..] else {
            panic!("{replies:?}");
        };
        let games = games.as_ref().unwrap();
        assert_eq!((text.as_str(), games.len()), ("Doom", 2));
    }

    #[test]
    fn an_expired_token_is_replaced() {
        let answers = vec![
            text(200, TOKEN),
            text(401, "{}"),
            text(200, TOKEN),
            text(200, DOOM),
        ];
        let (servers, _) = server(answers);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(is_doom(&replies), "{replies:?}");
    }

    #[test]
    fn a_wrong_key_is_reported() {
        let refused = text(400, r#"{"message": "invalid client"}"#);
        let (servers, _) = server(vec![refused]);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(matches!(&replies[..], [Reply::Failed(Problem::KeyRefused)]));

        let refused = || text(401, "{}");
        let answers = vec![text(200, TOKEN), refused(), text(200, TOKEN), refused()];
        let (servers, _) = server(answers);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(matches!(&replies[..], [Reply::Failed(Problem::KeyRefused)]));
    }

    #[test]
    fn being_too_fast_is_tried_again() {
        let answers = vec![text(200, TOKEN), text(429, ""), text(200, DOOM)];
        let (servers, _) = server(answers);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(is_doom(&replies), "{replies:?}");
    }

    #[test]
    fn only_a_problem_with_the_connection_or_key_stops_other_lookups() {
        assert!(Problem::KeyRefused.concerns_everything());
        assert!(Problem::Unreachable.concerns_everything());
        assert!(!Problem::Confusing.concerns_everything());
    }

    #[test]
    fn a_name_igdb_cannot_handle_is_not_a_lost_connection() {
        for status in [400, 500] {
            let (servers, _) = server(vec![text(200, TOKEN), text(status, "{}")]);
            let (_dir, replies) = ask(servers, find_doom());
            assert!(matches!(&replies[..], [Reply::Failed(Problem::Confusing)]));
        }
    }

    #[test]
    fn no_connection_is_reported() {
        let closed = "http://127.0.0.1:1".to_owned();
        let servers = Servers {
            token: closed.clone(),
            games: closed.clone(),
            pictures: closed,
        };
        let (_dir, replies) = ask(servers, find_doom());
        assert!(matches!(
            &replies[..],
            [Reply::Failed(Problem::Unreachable)]
        ));
    }

    /// Other apps can still be looked up after that.
    #[test]
    fn an_answer_that_makes_no_sense_is_reported() {
        let (servers, _) = server(vec![text(200, TOKEN), text(200, "<html>Sorry</html>")]);
        let (_dir, replies) = ask(servers, find_doom());
        assert!(matches!(&replies[..], [Reply::Failed(Problem::Confusing)]));
    }

    /// The launcher shows the old cover until then.
    #[test]
    fn refreshed_games_arrive_after_their_pictures() {
        let dir = tempdir().unwrap();
        let mut picture = io::Cursor::new(Vec::new());
        image::RgbImage::new(8, 8)
            .write_to(&mut picture, image::ImageFormat::Png)
            .unwrap();
        let games = r#"[{"id": 1, "name": "Doom", "cover": {"image_id": "co2"}}]"#;
        let answers = vec![
            text(200, TOKEN),
            text(200, games),
            (200, picture.into_inner()),
        ];
        let (servers, requests) = server(answers);
        let folder = ArtworkFolder::new(dir.path().join("igdb"));
        let mut names = Vec::new();
        Client::new(key(), servers).answer(Request::Refresh(vec![1, 7]), &folder, &mut |reply| {
            let Reply::Refreshed(info) = reply else {
                panic!("{reply:?}");
            };
            assert!(folder.contains("co2.jpg"));
            names.push(info.name);
        });
        assert_eq!(names, ["Doom"]);
        let query = requests.try_iter().nth(1).unwrap();
        assert!(query.ends_with("; where id = (1,7); limit 500;"), "{query}");
    }

    #[test]
    fn pictures_are_kept_and_not_fetched_twice() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("picture.png");
        let pixel = image::Rgb([200, 80, 40]);
        image::RgbImage::from_pixel(8, 8, pixel)
            .save(&file)
            .unwrap();
        let picture = fs::read(file).unwrap();

        let info = GameInfo {
            cover: Some("co1".into()),
            gallery: vec!["lost".into(), "sc1".into()],
            ..GameInfo::default()
        };
        let request = || Request::Pictures {
            exe: "/games/doom.exe".into(),
            info: Box::new(info.clone()),
        };
        let answers = vec![(200, picture.clone()), text(404, ""), (200, picture)];
        let (servers, requests) = server(answers);
        let folder = ArtworkFolder::new(dir.path().join("igdb"));
        let mut client = Client::new(key(), servers);
        // After the cover, the library can already show it.
        let mut covers = Vec::new();
        client.answer(request(), &folder, &mut |reply| {
            assert!(matches!(reply, Reply::Pictures { .. }));
            covers.push((folder.contains("co1.jpg"), folder.contains("sc1.jpg")));
        });
        assert_eq!(covers, [(true, false), (true, true)]);
        let paths: Vec<_> = requests
            .try_iter()
            .map(|request| request.split(' ').nth(1).unwrap().to_owned())
            .collect();
        let expected = [
            "/pictures/t_cover_big_2x/co1.jpg",
            "/pictures/t_screenshot_huge/lost.jpg",
            "/pictures/t_screenshot_huge/sc1.jpg",
        ];
        assert_eq!(paths, expected);

        folder
            .store_as(
                "lost.jpg",
                &fs::read(dir.path().join("picture.png")).unwrap(),
            )
            .unwrap();
        // The server is gone, but nothing is missing any more.
        client.answer(request(), &folder, &mut |_| {});
        assert!(
            info.pictures()
                .iter()
                .all(|id| folder.contains(&picture_file(id)))
        );
    }

    #[test]
    fn a_search_does_not_wait_for_other_requests() {
        let mut waiting = VecDeque::from([find_doom(), Request::Search("Quake".into())]);
        assert!(matches!(next(&mut waiting), Some(Request::Search(_))));
        assert!(matches!(next(&mut waiting), Some(Request::Find { .. })));
        assert!(next(&mut waiting).is_none());
    }

    #[test]
    fn the_key_is_saved_and_loaded() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("data/igdb-key.json");
        assert!(Key::load(&file).is_none());
        key().save(&file).unwrap();
        assert!(Key::load(&file) == Some(key()));
    }

    #[cfg(unix)]
    #[test]
    fn the_key_is_saved_for_this_user_only() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let file = dir.path().join("igdb-key.json");
        // What a crash could have left behind.
        fs::write(dir.path().join("igdb-key.json.tmp"), "").unwrap();
        key().save(&file).unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_damaged_or_incomplete_key_counts_as_no_key() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("igdb-key.json");
        for content in ["", "[]", r#"{"client_id": "a", "client_secret": ""}"#] {
            fs::write(&file, content).unwrap();
            assert!(Key::load(&file).is_none(), "{content}");
        }
    }
}

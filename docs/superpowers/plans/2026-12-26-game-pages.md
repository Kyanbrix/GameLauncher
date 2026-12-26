# Game Pages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the launcher into a cover library in which every app has a page with information from IGDB.

**Architecture:** `igdb.rs` talks to IGDB on its own thread and exchanges `Request`s and `Reply`s with `App` over channels, like `running::watch` does. The information is saved in `library.json` with each game, and the pictures in a folder of their own. The stage is replaced by a grid (`shelf`) and a page (`src/app/page.rs`).

**Tech Stack:** Rust 2024, eframe/egui 0.38, ureq 3.6 (new), serde_json, image, egui_kittest.

**Spec:** `docs/superpowers/specs/2026-12-26-game-pages-design.md`

## Global Constraints

- Code says "game"; text shown to users says "app". Exception: "Game metadata by" and names from IGDB.
- New `Game` fields need `#[serde(default)]`.
- No test may reach the internet. The IGDB thread is started in `main.rs`, never in `App::new`.
- Any state that refers to a game by path must be updated in `App::follow_update`.
- Custom-drawn widgets need `widget_info`. Test names are sentences.
- Must fit `MIN_WINDOW_SIZE` (820 × 480).
- Each task ends with these passing: `cargo test --locked`, `cargo clippy --all-targets`, `cargo clippy --all-targets --target x86_64-pc-windows-msvc`, `cargo fmt --check`.

## Review Focus

1. An `.exe` name with quotes or backslashes must not break the IGDB query (Task 2).
2. A game with almost no information on IGDB gets a page without empty rows (Task 6).
3. A picture that arrives damaged is not kept, and is fetched again at the next start (Task 4).
4. An app that updates itself during a lookup, or while its page is open, keeps both (Tasks 4 and 5).
5. The second click of a double-click must not press Remove or open a link on the new page (Task 5).

---

### Task 1: Information in the library

**Files:** Create `src/info.rs`. Modify `src/library.rs`, `src/main.rs`.

**Produces:**

```rust
// info.rs; both structs derive Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize
// and have #[serde(default)]
pub struct Link { pub name: String, pub url: String }
pub struct GameInfo {
    pub id: u64, pub name: String, pub summary: String,
    pub genres: Vec<String>, pub publishers: Vec<String>, pub developers: Vec<String>,
    /// Seconds since 1970; negative before.
    pub released: Option<i64>,
    pub platforms: Vec<String>, pub links: Vec<Link>,
    /// Its page on igdb.com.
    pub url: String,
    /// IDs of pictures on IGDB.
    pub cover: Option<String>, pub banner: Option<String>, pub gallery: Vec<String>,
}
impl GameInfo {
    pub fn release_date(&self) -> Option<String>; // "September 1, 2006"
    pub fn title_with_year(&self) -> String;      // "Roblox (2006)", or "Roblox"
    pub fn pictures(&self) -> Vec<&str>;          // cover, banner, gallery; no duplicates
}
#[serde(rename_all = "kebab-case")]
pub enum Lookup { #[default] Pending, NotFound, Declined, Found(Box<GameInfo>) }
impl Lookup { pub fn info(&self) -> Option<&GameInfo>; pub fn is_pending(&self) -> bool; }

// library.rs
// Game gets: #[serde(default, skip_serializing_if = "Lookup::is_pending")] pub lookup: Lookup
pub fn set_lookup(&mut self, exe: &Path, lookup: Lookup)
/// After a rename, an app that was not found is looked up again.
// rename(): if the name changed and lookup == NotFound, it becomes Pending
```

`NotFound` is IGDB's answer; `Declined` is the admin's "No match" and never changes by itself.

There is no date library. Convert days since 1970 (`released.div_euclid(86_400)`) with:

```rust
let z = days + 719_468;
let era = z.div_euclid(146_097);
let doe = z.rem_euclid(146_097);
let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
let mp = (5 * doy + 2) / 153;
let day = doy - (153 * mp + 2) / 5 + 1;
let month = if mp < 10 { mp + 3 } else { mp - 9 };
let year = yoe + era * 400 + i64::from(month <= 2);
```

- [ ] **Step 1: Write failing tests.** In `info.rs`: `release_dates_are_written_out` (`1_157_068_800` → `"September 1, 2006"`, `951_782_400` → `"February 29, 2000"`, `-1` → `"December 31, 1969"`, `None` → `None`); `pictures_are_listed_once` (banner equal to `gallery[0]`). In `library.rs`: `information_is_saved` (round trip of `Found` and `Declined`); `lists_saved_before_lookups_existed_still_load` (JSON without `lookup` gives `Pending`); `renaming_an_app_that_was_not_found_looks_it_up_again` (`NotFound` → `Pending`; `Declined` and `Found` stay).
- [ ] **Step 2:** `cargo test info:: library::` fails to compile (run the two filters separately).
- [ ] **Step 3:** Implement. `Game` literals elsewhere already end in `..Game::default()`.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Commit "Save information about games in the library".

### Task 2: Understanding IGDB's answers

**Files:** Create `src/igdb.rs`. Modify `src/main.rs`.

**Consumes:** `GameInfo`, `Link`. **Produces:**

```rust
pub struct Candidate { pub info: GameInfo, other_names: Vec<String>, ratings: u64 }
fn search_query(text: &str) -> String
fn parse_games(json: &[u8]) -> serde_json::Result<Vec<Candidate>>
fn best_match(name: &str, candidates: Vec<Candidate>) -> Option<GameInfo>
```

The query, with `"`, `\` and control characters in `{text}` replaced by spaces:

```
search "{text}"; fields name,alternative_names.name,summary,url,first_release_date,total_rating_count,genres.name,cover.image_id,artworks.image_id,screenshots.image_id,platforms.name,involved_companies.developer,involved_companies.publisher,involved_companies.company.name,websites.url,websites.type.type; where version_parent = null; limit 20;
```

Rules for `parse_games`: every field but `id` and `name` can be missing. `gallery` is the first 10 screenshots, or artworks if there are none. `banner` is the first artwork, else `gallery[0]`. Picture IDs with anything but ASCII letters, digits, `_` and `-` are dropped, because they become file names. `url` and links that do not start with `https://` or `http://` are dropped. A link without a type is called "Website".

`best_match` compares names after removing everything but letters and digits and lowercasing. The name and `other_names` count equally; the most `ratings` wins; an app name with no letters or digits matches nothing.

- [ ] **Step 1: Write failing tests:** `everything_on_the_page_is_read` (a full JSON game shaped like the query, checking every `GameInfo` field, with one company that only publishes and one that only develops), `a_game_with_only_a_name_is_read`, `unsafe_picture_ids_and_links_are_dropped` (`"../x"`, `"javascript:alert(1)"`), `quotes_cannot_break_the_query` (`a"; fields *; \` stays inside one pair of quotes), `only_the_same_name_is_a_match` (`ROBLOX™` matches `Roblox`; `Discord` does not match `Discord Bot Maker`), `another_name_of_a_game_also_matches`, `the_best_known_game_wins`.
- [ ] **Step 2:** `cargo test igdb::` fails. **Step 3:** Implement. **Step 4:** It passes.
- [ ] **Step 5:** Commit "Read games from IGDB's answers".

### Task 3: Talking to IGDB

**Files:** Modify `Cargo.toml`, `Cargo.lock`, `src/igdb.rs`, `src/files.rs`, `src/artwork.rs`.

**Produces:**

```rust
// files.rs: like replace(), but only this user can read the file (mode 0600 on Unix, set on creation)
pub fn replace_private(file: &Path, content: &[u8]) -> io::Result<()>

// artwork.rs
impl ArtworkFolder {
    /// Keeps a downloaded picture; refuses content that is not a picture.
    pub fn store_as(&self, name: &str, content: &[u8]) -> ImageResult<()>;
    pub fn contains(&self, name: &str) -> bool;
}

// igdb.rs
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Key { pub client_id: String, pub client_secret: String }
impl Key { pub fn load(file: &Path) -> Option<Self>; pub fn save(&self, file: &Path) -> io::Result<()>; }
pub fn picture_file(id: &str) -> String              // "{id}.jpg"
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem { KeyRefused, Unreachable }          // Display, see below
pub enum Request { Find { exe: PathBuf, name: String }, Search(String), Pictures { exe: PathBuf, info: Box<GameInfo> } }
pub enum Reply {
    Found { exe: PathBuf, name: String, info: Option<Box<GameInfo>> },
    Candidates { text: String, games: Result<Vec<GameInfo>, Problem> },
    /// Some more pictures are there now.
    Pictures { exe: PathBuf },
    Failed(Problem),
}
/// The thread ends when the sender is dropped.
pub fn start(ctx: &egui::Context, key: Key, pictures: PathBuf) -> (Sender<Request>, Receiver<Reply>)
```

Messages: `KeyRefused` "IGDB did not accept the key. Check it under IGDB key."; `Unreachable` "IGDB could not be reached. Information about apps will be filled in later."

Dependencies. Windows uses its own TLS because the other one needs a Windows C compiler, which breaks the check from Linux:

```toml
ureq = { version = "3.6", default-features = false, features = ["gzip"] }
# cfg(windows):      ureq = { version = "3.6", default-features = false, features = ["native-tls"] }
# cfg(not(windows)): ureq = { version = "3.6", default-features = false, features = ["rustls"] }
```

Select the matching `TlsProvider` in the agent, with `timeout_global` 20 s and `http_status_as_error(false)`.

An inner `struct Client` holds the key, the token (memory only, fetched on first use) and three base addresses, so that tests can use a local server: `https://id.twitch.tv/oauth2/token`, `https://api.igdb.com/v4/games`, `https://images.igdb.com/igdb/image/upload`. Rules:

- Token: POST form `client_id`, `client_secret`, `grant_type=client_credentials`. Status 400, 401 or 403 means `KeyRefused`.
- Games: POST with headers `Client-ID` and `Authorization: Bearer …`. On 401, get a new token and try once more, then `KeyRefused`. On 429, wait 1 s and try once more, then `Unreachable`. Any other failure is `Unreachable`.
- At least 250 ms between requests to the games address.
- Pictures: `/t_cover_big_2x/{id}.jpg` for the cover, `/t_screenshot_huge/{id}.jpg` for the rest. Skip those the folder already contains. Send `Reply::Pictures` after the cover and again at the end. A failed picture is skipped without a message.
- Every reply is followed by `ctx.request_repaint()`.

- [ ] **Step 1: Write failing tests** against a `std::net::TcpListener` on `127.0.0.1:0` that gives canned answers in order and records the requests: `a_game_is_found` (checks both headers and the query), `an_expired_token_is_replaced` (401, token, 200), `a_wrong_key_is_reported`, `being_too_fast_is_tried_again` (429, 200), `no_connection_is_reported` (closed port), `pictures_are_kept_and_not_fetched_twice`. In `artwork.rs`: `damaged_downloads_are_refused`. In `igdb.rs`: `the_key_is_saved_for_this_user_only` (Unix: mode is `0o600`), `a_damaged_key_file_counts_as_no_key`.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** They pass.
- [ ] **Step 5:** Commit "Get games and pictures from IGDB".

### Task 4: Looking up apps

**Files:** Create `src/app/lookup.rs`, `src/app/key_form.rs`. Modify `src/app.rs`, `src/app/dialogs.rs`, `src/app/artwork_field.rs`, `src/art.rs`, `src/main.rs`. Test in `src/app/tests.rs`.

**Produces:**

```rust
// art.rs
pub fn new(ctx, exe, icon: Option<&RgbaImage>, picture: Option<RgbImage>, game_cover: Option<RgbImage>) -> Art
// Art gets: pub has_picture: bool   (a picture was chosen by hand)

// app/lookup.rs, impl App
pub fn go_online(&mut self)                           // called in main.rs
fn start_lookups(&mut self)                           // also after the key changed
fn request(&self, request: Request)                   // does nothing without a key
fn look_up_pending(&self)
fn receive_replies(&mut self)                         // called in logic()
fn handle_reply(&mut self, reply: Reply)              // tests call this
fn set_info(&mut self, exe: &Path, info: GameInfo, may_rename: bool)
fn delete_unused_pictures(&self, info: &GameInfo)     // spares those other games use
// app/dialogs.rs: Dialog::IgdbKey(KeyForm)
```

`App` gets `game_pictures: ArtworkFolder` (`igdb/` in the data folder), `key_file` (`igdb-key.json`), `lookups: Option<(Sender<Request>, Receiver<Reply>)>`, and `retry_at: Option<f64>`.

**Art:** `cover` is now cut to 280 × 392 (5:7) and comes from `picture`, else `game_cover`. With only a `game_cover`, the backdrop is the blurred cover, never the full picture. Everything that used `cover.is_some()` to mean "a picture was chosen" has to use `has_picture`: `paint_backdrop` (twice), and "Current picture" in `artwork_field.rs`.

**Behavior:**

- `start_lookups` loads the key, starts the thread, looks up all `Pending` games, and requests `Pictures` for found games that miss any. An old thread ends because its channel is dropped.
- `add_games` looks up each new game. `rename` to `Pending` does too.
- `Found` is ignored unless the game is still `Pending` and still has the name that was looked up. If the path is unknown, use `find_same_app`. `None` sets `NotFound`.
- `set_info` renames only if `may_rename` and the current name equals `exe_info::read(exe).name` or the previous info's name. It saves, deletes the previous match's unused pictures and requests the new ones.
- `Reply::Pictures` reloads the game's art.
- `Failed` keeps games `Pending`. It is reported only in `Tab::Admin`. `Unreachable` sets `retry_at` 300 s ahead, with `request_repaint_after`.
- Removing an app deletes its unused IGDB pictures.
- Admin's header gets a button "IGDB key". Its dialog has "Client ID" and "Client Secret" (hidden), the text "Free with a Twitch account. Create an application at dev.twitch.tv and copy both values.", and "Save key", which is enabled if both fields are filled or both are empty. Both empty deletes the file. Saving reports "IGDB key saved." or "IGDB key removed." and restarts the lookups with the new key.
- So that saving a key in a test stays offline, `App` gets `goes_online: bool`, `false` in `App::new`. `main.rs` sets it through `pub fn go_online(&mut self)`, which then calls `start_lookups`. While it is `false`, `start_lookups` starts no thread.

- [ ] **Step 1: Write failing tests** using `handle_reply`: `information_is_filled_in_after_adding`, `a_name_from_the_exe_is_replaced_but_not_a_chosen_one`, `an_answer_for_an_old_name_is_ignored`, `an_app_that_updates_during_a_lookup_keeps_its_information` (reply with the `OLD` Roblox path after moving to `NEW`), `a_chosen_picture_stays_after_a_match` (`has_picture` and accent unchanged), `a_game_cover_is_not_shown_as_a_chosen_picture` (Edit says "No picture"), `a_missing_picture_is_requested_again` (put a test channel into `lookups`), `connection_problems_are_only_shown_in_admin`, `removing_an_app_spares_pictures_others_use`, `the_key_can_be_saved_and_removed`.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** They pass.
- [ ] **Step 5:** Commit "Look up apps on IGDB".

### Task 5: The library grid and opening a page

**Files:** Create `src/app/page.rs`. Modify `src/app.rs`, `src/app/sidebar.rs`, `src/app/widgets.rs`, `src/app/tests.rs`.

**Produces:**

```rust
// app/page.rs
pub struct Page { pub exe: PathBuf, opened_at: Option<f64>, pub shown: usize, /* pictures: Task 6 */ }
enum PageAction { Back, Perform(Action), Show(usize), Open(String) }
impl App { fn open_page(&mut self, exe: PathBuf); fn page(&mut self, ui: &mut Ui); }
// App gets: page: Option<Page>
```

- `stage` and `icon_space` are removed. The grid fills the window below the header; tiles are 140 × 196 (`TILE_CELL` adds 28 for the name) with 20 between them. Without a cover, a tile shows the icon or letter as before.
- Click selects and opens. Clicks set `opened_at` from `input.time`. All `PageAction`s are dropped while `time - opened_at < 0.3`; a double-click in that time (`pointer.button_double_clicked`) plays instead.
- The page has a "Library" button (accessible label "Back to library"), the cover or icon, name, `play_button` at the full width of the right column, and playtime. Edit and Remove follow only in `Tab::Admin`.
- Esc goes back, unless a dialog was open at the start of the frame. Enter plays the page's game.
- A click on any row in the sidebar, "Apps" included, closes the page. `open_tab` keeps it open, so that after unlocking Admin you are still on it. Removing its game closes it. `follow_update` updates `page.exe`.
- After adding, the new app is selected and scrolled to; its page does not open.

- [ ] **Step 1: Adapt the tests.** Add `fn open_page(harness, name)` (clicks `Select {name}`, then `run_steps(10)` to get past the 0.3 s) and `fn selected(harness) -> String`. Tests that press Play, Edit or Remove, or read "X is running" from the button, call `open_page` first. Tests that used "Play X" to see what is selected use `selected`. Keep every existing behavior assertion; `everything_fits_in_the_smallest_window` checks header, tile and sidebar in the library, then Play, Edit and Remove on the page.
- [ ] **Step 2: Write failing tests:** `clicking_an_app_opens_its_page`, `escape_and_library_go_back`, `escape_in_a_dialog_keeps_the_page_open`, `the_second_click_of_a_double_click_presses_nothing_on_the_page` (Admin; second click at the position of Remove; no dialog opens and the app is played), `a_page_stays_open_while_unlocking_admin`, `a_page_follows_an_updated_app`, `choosing_a_section_closes_the_page`.
- [ ] **Step 3:** They fail. **Step 4:** Implement. **Step 5:** All tests pass.
- [ ] **Step 6:** Commit "Show apps as a library with a page for each".

### Task 6: What is on the page

**Files:** Modify `src/app/page.rs`, `src/app/lookup.rs`, `src/app/tests.rs`.

- **Loading:** opening a page, and `Reply::Pictures` for it, start a thread that reads the banner and gallery from `game_pictures` and sends each as a large picture and one shrunk to 212 × 120. Textures live in `Page` and go away with it.
- **Banner:** behind the header, 200 high, `cover_uv`, darkened from `INK` at 0.55 to solid at its lower edge.
- **Left:** the shown picture at 16:9 with corner radius 14; below it thumbnails of 106 × 60 in a horizontal scroll area, the shown one outlined, labeled "Picture 1 of 8"; then the summary. Left and right arrows change the picture.
- **Right, 300 wide:** Play, playtime, Edit and Remove, then "Details" on a card with the rows Genres, Publisher, Developer, Release Date, Platforms, Links, and "Game metadata by" with the link "IGDB". Long values wrap. Rows without a value are left out. Links open with `ctx.open_url`.
- **Below 760 of content width:** one column: Play, playtime, Edit and Remove, picture, thumbnails, summary, details. The page scrolls vertically.
- **`Pending` while a lookup thread runs:** "Looking for information…" on the left. Otherwise nothing.

- [ ] **Step 1: Write failing tests:** `a_page_shows_the_information` (genres, "September 1, 2006", publisher, developer, platforms, summary, "IGDB"), `missing_information_leaves_no_empty_rows` (only a name: no "Publisher", "Links" or "Release Date"), `an_app_without_a_match_shows_only_play` (no "Details"), `screenshots_can_be_chosen_with_mouse_and_arrows`, `play_is_on_the_right_of_the_screenshot`, `play_is_visible_in_the_smallest_window` (with a 2000-character summary and 25 platforms; no text wider than the window).
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** They pass.
- [ ] **Step 5:** Commit "Show pictures, description and details on the page".

### Task 7: Correcting a match

**Files:** Create `src/app/match_field.rs`. Modify `src/app/dialogs.rs`, `src/app/lookup.rs`, `src/app/tests.rs`.

**Produces:** `MatchField { pub change: MatchChange, text: String, searching: bool, results: Option<Result<Vec<GameInfo>, Problem>> }`, `enum MatchChange { #[default] Keep, Decline, Use(Box<GameInfo>) }`; `Dialog::EditGame` gets `game_match: MatchField`.

- "Information from IGDB" shows the current match as `title_with_year()`, or "No match". Below it is a search field, filled with the app's name, and "Search". Enter in it searches and does not save the dialog.
- Results are radio buttons labeled with `title_with_year()` and the platforms, plus "No match". No results: "Nothing found. Try another name." Without a key: "Enter an IGDB key first."
- `Reply::Candidates` goes to the open dialog if its text is what was last searched; otherwise it is dropped.
- Saving with `Use` calls `set_info` with `may_rename` only if the name was not edited in this dialog. `Decline` sets `Declined` and deletes the unused pictures.

- [ ] **Step 1: Write failing tests:** `another_game_can_be_picked`, `no_match_can_be_chosen_and_stays` (also after reopening), `a_name_edited_in_the_same_dialog_wins`, `enter_in_the_search_does_not_save`, `late_search_results_are_ignored`, `cancelling_keeps_the_match`; extend `the_edit_dialog_fits_in_the_smallest_window` with 20 results.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** They pass.
- [ ] **Step 5:** Commit "Let the admin correct a match".

### Task 8: Looks and documentation

**Files:** Modify `src/app/tests.rs`, `CLAUDE.md`.

- [ ] **Step 1:** Extend the ignored `text_is_readable_on_a_white_picture` with the page: a white banner and cover, checking title, genres, playtime and "Library" for contrast of at least 4.5.
- [ ] **Step 2:** Let `preview` also write `target/preview-page.png`, a page with drawn sample pictures and full information. Run it, look at both images next to the user's screenshot, and fix what is off.
- [ ] **Step 3:** Update `CLAUDE.md` (git ignores it, so it is not committed): the data folder (`igdb/`, `igdb-key.json`), the IGDB thread and that tests use `handle_reply`, `has_picture` and `cover`, the page instead of the stage, and why ureq uses different TLS on Windows.
- [ ] **Step 4:** Run all checks from Global Constraints, and the ignored tests by name.
- [ ] **Step 5:** With the user's IGDB key, entered by the user: add a real app in `cargo run`, and check that the information, the pictures and a correction in Edit work.
- [ ] **Step 6:** Commit "Check the look of the pages".

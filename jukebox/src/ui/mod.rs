//! The pane. It has three views, each in its own file with how it is drawn and used, and a help
//! screen above them. Keys, clicks and pastes are handed out from here.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

mod actions;
mod back;
mod chrome;
mod columns;
mod edit;
mod header;
mod help;
mod info;
mod layout;
mod list;
mod lyrics;
mod menu;
mod nav;
mod overlay;
mod pins;
mod player;
mod recent;
mod seek;
mod settings;
mod tabs;
mod up_next;
mod view;
mod volume;

use crate::{
    api::{Found, Playback, Source, Tab},
    auth, background, cover, desktop,
    lyrics::Lyrics,
    once, sleep,
    soloist::Player,
    state::{Listing, Queue, Report, UpNext},
    store::{self, now_ms},
    sys,
    thumbs::Thumbs,
};
use rexkit_block::{
    widgets::{truncate, width, List, TextInput},
    BlockMethodSpec, BlockSpec, Frame, KeyEvent, MouseEvent, MouseKind, RexBlock, Style,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
use view::Sort;

/// Times between requests for what is playing. Spotify doesn't say what its limits are.
const PLAYING_MS: u64 = 10_000;
const PAUSED_MS: u64 = 30_000;
const IDLE_MS: u64 = 60_000;
/// Never ask again sooner than this.
const SOONEST_MS: u64 = 2000;
/// Commands that must not overtake one another on the way to Spotify.
const ORDERED: [&str; 7] = [
    "seek", "volume", "shuffle", "repeat", "move", "play", "pause",
];
/// Commands after which a seek from before no longer counts. But for the first two, which set it
/// themselves, neither does a play or pause.
const MOVES: [&str; 11] = [
    "play", "pause", "next", "previous", "start", "songs", "liked", "jump", "transfer", "device",
    "shuffled",
];
/// The color that the user chose to mark things with.
fn accent() -> String {
    crate::settings::get().accent()
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum View {
    #[default]
    Player,
    List,
    Lyrics,
    /// The page of a song or artist.
    Info,
    Settings,
}

/// What the keys do in a list.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
enum Mode {
    /// Move through the rows.
    #[default]
    Browse,
    /// Type a search.
    Search,
    /// Type the filter.
    Filter,
    /// Fill in the form of a playlist.
    Edit(edit::Form),
}

/// What this pane is doing. Rex keeps it, because the program ends after each event.
#[derive(Debug, Default, Serialize, Deserialize)]
// Each is a flag of its own.
#[allow(clippy::struct_excessive_bools)]
struct Screen {
    view: View,
    input: TextInput,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    reverse: bool,
    /// Only rows with this text show.
    #[serde(default)]
    filter: TextInput,
    /// The type of search result asked for.
    #[serde(default)]
    tab: Tab,
    /// Whether the help screen is over the view.
    #[serde(default)]
    help: bool,
    /// The first key that the help screen shows.
    #[serde(default)]
    help_top: usize,
    list: List,
    /// The lists opened on the way to this one, which is last.
    #[serde(default)]
    trail: Vec<Source>,
    /// Where the lists that can play were left, the last one last.
    #[serde(default)]
    kept: Vec<(Source, List)>,
    /// The song last played from one of them.
    #[serde(default)]
    last_played: Option<back::Picked>,
    /// The menu that is over the view.
    #[serde(default)]
    menu: Option<menu::Menu>,
    /// Where to go back to, the last one last.
    #[serde(default)]
    past: Vec<nav::Spot>,
    /// Where the list that is opening is to go.
    #[serde(default)]
    aim: Option<back::Aim>,
    /// What a second press of the same key will do.
    #[serde(default)]
    armed: Option<String>,
    /// From the options the pane was opened with.
    #[serde(default)]
    player: Option<Player>,
    /// Playlists that the song was just added to, so that a second Enter doesn't add it again.
    #[serde(default)]
    added: Vec<String>,
    /// How far the timeline is scrolled, and the song during which it was.
    #[serde(default)]
    scroll: i16,
    #[serde(default)]
    scrolled: String,
    /// The pages of songs and artists opened one from another, the one that shows last.
    #[serde(default)]
    pages: Vec<String>,
    #[serde(default)]
    returns: Option<usize>,
    #[serde(default)]
    page_top: u16,
    #[serde(default)]
    picked: usize,
    #[serde(default)]
    setting: usize,
    #[serde(default)]
    hex: String,
    #[serde(default)]
    restoring: bool,
    /// The mouse was pressed on the volume slider and hasn't been let go.
    #[serde(default)]
    dragging: bool,
    /// It was the one of the bar.
    #[serde(default)]
    dragging_bar: bool,
    /// The same for a progress bar.
    #[serde(default)]
    scrub: Option<seek::Scrub>,
    /// Whether the lyrics are over the views.
    #[serde(default)]
    lyrics_open: bool,
    /// The first line that the overlay shows of lyrics without times.
    #[serde(default)]
    lyrics_top: usize,
    /// The end time shows how long is left.
    #[serde(default)]
    remaining: bool,
    /// The volume from before it was muted here.
    #[serde(default)]
    unmuted: Option<u8>,
    /// The recent search that is selected.
    #[serde(default)]
    recent_at: usize,
}

/// What a file says, so that the program that Rex runs reads it once.
#[derive(Default)]
struct Kept<T>(RefCell<Option<Rc<T>>>);

impl<T> Kept<T> {
    /// `keep` says to use what was read before.
    fn get(&self, keep: bool, read: impl FnOnce() -> T) -> Rc<T> {
        let kept = self.0.borrow().clone();
        kept.filter(|_| keep).unwrap_or_else(|| self.set(read()))
    }

    fn set(&self, value: T) -> Rc<T> {
        let value = Rc::new(value);
        *self.0.borrow_mut() = Some(Rc::clone(&value));
        value
    }
}

/// Prints text, cut off where the pane ends.
fn line(frame: &mut Frame, x: u16, y: u16, text: &str, style: Style) {
    let room = usize::from(frame.width.saturating_sub(x + 1));
    frame.print_styled(x, y, truncate(text, room), style);
}

/// Splits `text` for two rows of `room` columns: at a space if both parts then fit, and else
/// anywhere, so that a link stays whole where it can.
fn wrap(text: &str, room: usize) -> (&str, &str) {
    if width(text) <= room {
        return (text, "");
    }
    let fits = |part: &str| width(part) <= room;
    let mut spaces = text.rmatch_indices(' ').map(|(at, _)| at);
    if let Some(at) = spaces.find(|&at| fits(&text[..at]) && fits(&text[at + 1..])) {
        return (&text[..at], &text[at + 1..]);
    }
    let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
    let end = ends.take_while(|&end| fits(&text[..end])).last();
    text.split_at(end.unwrap_or(0))
}

/// When to ask what is playing again, after asking at `asked`. Without an answer, the wait doubles
/// each time, up to a minute.
fn due_at(report: &Report, asked: u64) -> u64 {
    let due = news_at(report, asked);
    if report.failures == 0 {
        return due;
    }
    let back_off = (SOONEST_MS << report.failures.min(5)).min(IDLE_MS);
    due.max(asked + back_off)
}

/// While music plays, the answer is only news at the end of the song, or when another device changes
/// something.
fn news_at(report: &Report, asked: u64) -> u64 {
    let Some(now) = &report.playback else {
        return asked + IDLE_MS;
    };
    if !now.playing {
        return asked + PAUSED_MS;
    }
    let left = now.duration_ms.saturating_sub(now.progress_ms);
    let song_over = report.fetched_at_ms + left + 500;
    song_over.clamp(asked + SOONEST_MS, asked + PLAYING_MS)
}

#[allow(clippy::struct_excessive_bools)] // Unrelated to one another.
pub(crate) struct Spotify {
    report: Report,
    logged_in: bool,
    screen: Screen,
    size: (u16, u16),
    /// Whether the block's Lua can show pictures, which it says when it starts the program.
    pub(crate) shows_pictures: bool,
    /// Set by the program, which Rex runs for one event. Rex keeps only the frame of the draw that
    /// follows the event, and the files don't have to be read again before then.
    pub(crate) one_shot: bool,
    /// Whether the next frame is one that Rex throws away.
    thrown_away: bool,
    /// The state that Rex has.
    saved: Option<Value>,
    listing: Kept<Listing>,
    lyrics: Kept<Lyrics>,
    up_next: Kept<UpNext>,
    thumbs: Kept<Thumbs>,
    /// Whether the Spotify app is here, once that has been looked for.
    app: Kept<Option<bool>>,
}

impl Spotify {
    pub(crate) fn load() -> Self {
        Self {
            report: Report::load(),
            logged_in: auth::logged_in(),
            screen: Screen::default(),
            size: (80, 24),
            shows_pictures: false,
            one_shot: false,
            thrown_away: false,
            saved: None,
            listing: Kept::default(),
            lyrics: Kept::default(),
            up_next: Kept::default(),
            thumbs: Kept::default(),
            app: Kept::default(),
        }
    }

    fn listing(&self) -> Rc<Listing> {
        self.listing.get(self.one_shot, Listing::load)
    }

    fn update_listing(&self, change: impl FnOnce(&mut Listing)) -> Rc<Listing> {
        self.listing.set(Listing::update(change))
    }

    /// Puts another list on screen. Its new generation makes loaders of the one before give up.
    fn new_listing(&self, listing: Listing) {
        self.update_listing(|old| {
            let generation = old.generation.wrapping_add(1);
            *old = Listing {
                generation,
                ..listing
            };
        });
    }

    fn lyrics(&self) -> Rc<Lyrics> {
        self.lyrics.get(self.one_shot, Lyrics::load)
    }

    fn thumbs(&self) -> Rc<Thumbs> {
        self.thumbs.get(self.one_shot, Thumbs::load)
    }

    /// Whether to mark the places of pictures for the block's Lua.
    fn marks_pictures(&self) -> bool {
        self.shows_pictures && cover::pictures()
    }

    /// Has the small covers that are about to show, and aren't kept, downloaded.
    fn want_thumbs(&mut self) {
        if !self.logged_in || self.screen.help {
            return;
        }
        // The list that they are of, so that one that failed is tried again for another.
        let listing;
        let next;
        let (list, urls) = match self.screen.view {
            View::List if !matches!(self.screen.mode, Mode::Edit(_)) => {
                listing = self.listing();
                let list = format!("list {}", listing.generation);
                (list, self.list_thumbs(&listing))
            }
            View::Player if !self.view_hidden() => {
                let Some(section) = self.section(self.body()) else {
                    return;
                };
                next = section;
                let list = format!("next {}", self.uri());
                (list, next.covers())
            }
            _ => return,
        };
        if urls.iter().all(|url| url.is_empty()) {
            return;
        }
        let missing = self.thumbs().missing(&list, &urls, cover::pictures());
        if missing.is_empty() {
            return;
        }
        self.thumbs.set(Thumbs::ask(&list, &missing));
        // Owned, because the addresses are borrowed from the pane.
        let words: Vec<String> = std::iter::once("thumbs")
            .chain(missing)
            .map(str::to_owned)
            .collect();
        self.start(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }

    fn app(&self) -> Option<bool> {
        *self.app.get(self.one_shot, desktop::found)
    }

    fn installed(&self) -> bool {
        self.app() == Some(true)
    }

    fn show(&mut self, view: View) {
        self.forget_note();
        self.screen.view = view;
        self.screen.mode = Mode::Browse;
        self.screen.list = List::default();
        if view == View::Lyrics {
            self.want_lyrics();
        }
        self.uncover();
    }

    /// Starts a background process.
    fn start(&mut self, words: &[&str]) {
        self.try_start(words);
    }

    /// `false` where nothing is started, such as for the same again.
    fn try_start(&mut self, words: &[&str]) -> bool {
        if !self.logged_in || !once::claim(words) {
            return false;
        }
        if words.iter().take(2).any(|word| MOVES.contains(word)) {
            // Soloist's play comes with a word before it, and holds nothing.
            let sets = matches!(words, ["play" | "pause"]);
            self.report = Report::update(|report| {
                report.release(|what, _| what == "seek" || what == "playing" && !sets);
            });
        }
        let ordered = words.first().is_some_and(|word| ORDERED.contains(word));
        let started = if ordered {
            Queue::push(words);
            sys::run_in_background(&["queued"])
        } else {
            sys::run_in_background(words)
        };
        if let Err(err) = started {
            self.start_failed(&err.to_string());
            return false;
        }
        true
    }

    /// Says that a background process didn't start, so that nothing waits for it.
    fn start_failed(&mut self, error: &str) {
        Queue::clear();
        once::forget();
        self.report = Report::update(|report| {
            // Nothing was sent.
            report.release(|_, _| true);
            report.unpick();
            // A heart may have changed for nothing.
            report.saved = None;
            report.problem = Some(error.to_owned());
            report.failures = report.failures.saturating_add(1);
        });
        self.update_listing(|listing| {
            if listing.loading {
                listing.add(Err(error.to_owned()));
            }
        });
    }

    /// Shows the result of a command at once, and sends it to Spotify in the background.
    fn change(&mut self, words: &[&str], apply: impl FnOnce(&mut Playback)) {
        let now = now_ms();
        self.report = Report::update(|report| {
            let progress = report.progress_ms(now);
            if let Some(playback) = &mut report.playback {
                playback.progress_ms = progress;
                report.fetched_at_ms = now;
                apply(playback);
            }
            report.hold(words, now);
        });
        self.start(words);
    }

    fn player(&self) -> Player {
        self.screen.player.unwrap_or_else(Player::saved)
    }

    /// Starts a command that puts music on, with the player of this pane.
    fn start_playing(&mut self, words: &[&str]) {
        let mut words = words.to_vec();
        if self.player() == Player::Soloist {
            words.insert(0, background::HERE);
        }
        self.start(&words);
    }

    fn command(&mut self, command: &str) {
        if !self.allows(command) {
            return;
        }
        match command {
            "play" if self.player() == Player::Soloist => {
                self.start(&[background::HERE, "play"]);
            }
            "play" | "pause" => self.change(&[command], |now| {
                now.playing = command == "play";
                // These were about the state before, and would hide the button.
                now.disallows
                    .retain(|what| what != "pausing" && what != "resuming");
            }),
            _ => self.start(&[command]),
        }
    }

    /// Shows the row that is being played as the song, before Spotify says so.
    fn show_picked(&mut self, row: &Found) {
        if row.uri.is_empty() {
            return;
        }
        let now = now_ms();
        let playing = self.report.playback.as_ref();
        let context = row.context.clone();
        let context = context.or_else(|| playing.map(|one| one.context.clone()));
        let song = Playback {
            title: row.name.clone(),
            artist: row.by.clone(),
            uri: row.uri.clone(),
            duration_ms: row.duration_ms,
            progress_ms: row.resume_ms,
            playing: true,
            album: row.album.clone(),
            album_uri: row.album_uri.clone(),
            image: row.image.clone(),
            thumb: row.image.clone(),
            context: context.unwrap_or_default(),
            ..Playback::default()
        };
        self.report = Report::update(|report| report.pick(song, now));
    }

    /// Plays the first of `uris`, songs of what plays next, with the others after it.
    fn jump_to(&mut self, uris: &[&str]) {
        self.start(&["jump", &uris.join(",")]);
    }

    fn playing(&self) -> bool {
        self.report
            .playback
            .as_ref()
            .is_some_and(|playback| playback.playing)
    }

    fn toggle(&mut self) {
        self.command(if self.playing() { "pause" } else { "play" });
    }

    /// Takes the keys that work in more than one view. `false` if it isn't one.
    fn common_key(&mut self, event: &KeyEvent) -> bool {
        let typing = self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse);
        // The settings take letters for the color.
        let taken = self.screen.view == View::Settings && event.key != "?";
        if typing || taken || event.ctrl || event.alt {
            return false;
        }
        let slept = match event.key.as_str() {
            "," if self.screen.view != View::Settings => {
                self.open_settings();
                return true;
            }
            "g" => {
                self.song_page();
                return true;
            }
            "w" => {
                self.artist_page();
                return true;
            }
            "?" => {
                self.screen.help = true;
                self.screen.help_top = 0;
                None
            }
            "z" if self.screen.view != View::Lyrics => {
                let until = sleep::cycle();
                if until.is_some() {
                    self.start(&["sleep"]);
                }
                Some(until)
            }
            _ => return false,
        };
        // Like any other key, takes back what was armed.
        if self.screen.view == View::List {
            self.disarm();
            // The list has no line for the timer, so says it once.
            if let Some(until) = slept {
                let says = until.and_then(|_| sleep::minutes_left(now_ms()));
                let says = says.map_or_else(
                    || "Sleep timer off.".to_owned(),
                    |minutes| format!("Pausing in {minutes} min."),
                );
                self.update_listing(|listing| listing.note = Some(says));
            }
        }
        true
    }

    fn key_in_list(&mut self, event: &KeyEvent) {
        match self.screen.mode {
            Mode::Edit(_) => self.edit_key(event),
            Mode::Filter => self.filter_key(event),
            Mode::Browse | Mode::Search => {
                let taken = self.recent_key(event)
                    || self.tab_key(event)
                    || matches!(self.screen.mode, Mode::Browse)
                        && (self.pin_key(event)
                            || self.view_key(event)
                            || self.held_row_key(event));
                if !taken {
                    self.list_key(event);
                }
            }
        }
    }

    /// Asks what is playing, if it's time to.
    fn poll(&mut self) {
        // All panes share one stamp, so more panes don't mean more requests.
        let stamp = store::path("polled.json");
        let now = now_ms();
        let due = now >= due_at(&self.report, store::read(&stamp).unwrap_or(0));
        if due && store::write(&stamp, &now).is_ok() {
            self.start(&["poll"]);
        }
    }
}

impl Spotify {
    /// Draws the view that shows.
    fn draw(&self, frame: &mut Frame) {
        if !self.logged_in {
            line(
                frame,
                3,
                2,
                "Not logged in to Spotify.",
                Style::plain().bold(),
            );
            line(frame, 3, 4, "In a terminal, run:", Style::plain().dim());
            line(
                frame,
                3,
                5,
                "rexkit-jukebox login CLIENT_ID",
                Style::plain().fg(accent()),
            );
            return;
        }
        // `layout` says who gets what above the bar.
        let size = (frame.width, frame.height);
        let areas = self.areas_for(size);
        if !areas.hidden {
            (frame.width, frame.height) = areas.view;
            self.draw_view(frame);
            if areas.view != size {
                let (width, height) = areas.view;
                // By where they start: the marker of a picture is longer than what it takes up.
                frame.ops.retain(|op| op.y < height && op.x <= width);
            }
            (frame.width, frame.height) = size;
        }
        if let Some(rect) = areas.overlay {
            self.draw_overlay(frame, rect);
        }
        self.draw_now_bar(frame);
    }

    fn draw_view(&self, frame: &mut Frame) {
        if self.screen.help {
            return self.draw_help(frame);
        }
        if let Some(menu) = &self.screen.menu {
            return self.draw_menu(frame, menu);
        }
        match self.screen.view {
            View::Player => self.draw_player(frame),
            View::List if matches!(self.screen.mode, Mode::Edit(_)) => self.draw_edit(frame),
            View::List => self.draw_list(frame),
            View::Lyrics => self.draw_lyrics(frame),
            View::Info => self.draw_info(frame),
            View::Settings => self.draw_settings(frame),
        }
    }
}

impl RexBlock for Spotify {
    fn spec(&self) -> BlockSpec {
        // No keys here: a method's key would be taken from the search box.
        let method = |name: &str, description: &str| BlockMethodSpec {
            name: name.to_owned(),
            description: description.to_owned(),
            args: BTreeMap::new(),
            keys: None,
        };
        BlockSpec {
            flavor: "dev.rexkit.jukebox".to_owned(),
            plugin_name: "rexkit_jukebox".to_owned(),
            action_name: "rexkit_jukebox_open".to_owned(),
            title: "Jukebox".to_owned(),
            category: "Media".to_owned(),
            keywords: "music player song podcast search lyrics".to_owned(),
            description: "See and control what Spotify is playing.".to_owned(),
            binary_name: "rexkit-jukebox".to_owned(),
            daemon_args: self
                .shows_pictures
                .then(|| crate::install::PICTURES.to_owned())
                .into_iter()
                .collect(),
            methods: vec![
                method("toggle", "Play or pause."),
                method("next", "Skip to the next one."),
                method("previous", "Go back one."),
                method("device", "Move to the next device."),
            ],
        }
    }

    fn on_init(&mut self, state: Option<Value>) {
        if let Some(screen) = state
            .as_ref()
            .and_then(|state| Screen::deserialize(state).ok())
        {
            self.screen = screen;
        }
        // A pane that was just opened asks anew what plays next.
        if state.is_none() {
            UpNext::forget();
        }
        self.saved = state;
    }

    /// Nothing when Rex has this state already.
    fn save_state(&self) -> Option<Value> {
        let state = serde_json::to_value(&self.screen).ok()?;
        (self.saved.as_ref() != Some(&state)).then_some(state)
    }

    fn on_options(&mut self, options: Value) {
        if let Some(player) = options["player"].as_str().and_then(Player::parse) {
            self.screen.player = Some(player);
        }
    }

    fn on_resize(&mut self, width: u16, height: u16) {
        self.size = (width, height);
        self.thrown_away = false;
        // A draw saves nothing, so this is done for each, until an event keeps it.
        self.take_aim();
        // Rex says the size before each draw, when what will show is known.
        self.want_thumbs();
    }

    fn render(&self, frame: &mut Frame) {
        if self.one_shot && self.thrown_away {
            return;
        }
        self.draw(frame);
        settings::adapt(frame);
    }

    fn on_tick(&mut self, _elapsed_ms: u64) {
        self.thrown_away = true;
        self.take_aim();
        if !self.logged_in || now_ms() < self.report.wait_until_ms {
            return;
        }
        match self.screen.view {
            View::Player => {
                self.want_app();
                self.want_up_next();
            }
            View::Lyrics => self.want_lyrics(),
            View::List | View::Info | View::Settings => {}
        }
        if self.screen.lyrics_open {
            self.want_lyrics();
        }
        self.poll();
    }

    fn on_key(&mut self, event: KeyEvent) {
        self.thrown_away = true;
        // Whoever types has let go of the mouse.
        self.screen.scrub = None;
        if !self.logged_in {
            return;
        }
        self.take_aim();
        self.keep_place();
        // Whoever types has taken over.
        self.screen.aim = None;
        if self.screen.help {
            return self.help_key(&event);
        }
        if self.screen.menu.is_some() {
            return self.menu_key(&event.key);
        }
        if self.overlay_key(&event) || self.common_key(&event) {
            return;
        }
        match self.screen.view {
            // The search box takes Ctrl and Alt, to edit text.
            View::List => self.key_in_list(&event),
            _ if event.ctrl || event.alt => {}
            View::Player => self.player_key(&event.key),
            View::Lyrics => self.lyrics_key(&event.key),
            View::Info => self.info_key(&event.key),
            View::Settings => self.settings_key(&event.key),
        }
    }

    fn on_paste(&mut self, text: &str) {
        if self.screen.view == View::Settings && !self.screen.help {
            return self.type_color(text.trim());
        }
        if self.screen.view != View::List || self.screen.help {
            return;
        }
        let line = text.replace(['\r', '\n'], " ");
        match self.screen.mode {
            Mode::Browse => {}
            Mode::Search => self.screen.input.insert(&line),
            Mode::Filter => self.screen.filter.insert(&line),
            Mode::Edit(_) => self.edit_paste(text),
        }
    }

    fn on_mouse(&mut self, event: MouseEvent) {
        self.thrown_away = true;
        if !self.logged_in {
            return;
        }
        self.take_aim();
        let acts = matches!(
            event.kind,
            MouseKind::Down | MouseKind::ScrollUp | MouseKind::ScrollDown
        );
        // A release or a move would select among the rows that are in so far.
        if self.screen.aim.is_some() && !acts {
            return;
        }
        self.keep_place();
        self.screen.aim = None;
        // Both, so that each hears that its drag has ended.
        let seeks = self.seek_mouse(&event);
        if self.volume_mouse(&event) || seeks || self.overlay_mouse(&event) {
            return;
        }
        let right = event.kind == MouseKind::Down && event.button.as_deref() == Some("right");
        if right && self.right_click(&event) {
            return;
        }
        if self.click_now_bar(&event) {
            return;
        }
        if self.screen.help {
            let link = help::SETTINGS_COLUMN..help::SETTINGS_COLUMN + 10;
            if nav::over_back(&event) {
                self.screen.help = false;
            } else if event.kind == MouseKind::Down && event.y == 1 && link.contains(&event.x) {
                self.screen.help = false;
                self.open_settings();
            }
            return;
        }
        if self.screen.menu.is_some() {
            return self.menu_mouse(&event);
        }
        // Takes back what was armed, and any note. Not on release, which would end a new one.
        if self.screen.view == View::List && !matches!(event.kind, MouseKind::Up | MouseKind::Drag)
        {
            self.disarm();
        }
        if self.screen.view == View::Info {
            return self.info_mouse(&event);
        }
        if self.screen.view == View::Settings {
            return self.settings_mouse(&event);
        }
        if self.click_tabs(&event) {
            return;
        }
        match self.screen.view {
            View::Player => self.player_mouse(&event),
            View::List if matches!(self.screen.mode, Mode::Edit(_)) => self.edit_mouse(&event),
            View::List => self.list_mouse(&event),
            View::Lyrics if nav::over_back(&event) => self.go_back(),
            View::Lyrics | View::Info | View::Settings => {}
        }
    }

    fn on_call_failed(&mut self, method: &str, error: &str) {
        // Rex starts the background processes for the block on Windows.
        if method == "rexkit.start" {
            self.start_failed(error);
        }
    }

    fn on_method(&mut self, name: &str, _args: Value) -> Result<Value, String> {
        if !self.logged_in {
            return Err("not logged in".to_owned());
        }
        match name {
            "toggle" => self.toggle(),
            "next" | "previous" | "device" => self.command(name),
            _ => return Err(format!("unknown method: {name}")),
        }
        Ok(json!({ "ok": true }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn nothing_waits_for_a_process_that_did_not_start() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("b"));
        assert!(Listing::load().loading);
        pane.on_call_failed("rexkit.start", "nope");
        let listing = Listing::load();
        assert_eq!(
            (listing.loading, listing.problem.as_deref()),
            (false, Some("nope"))
        );
        testing::break_starting();
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("q"));
        assert!(!Listing::load().loading);
        assert!(testing::screen(&pane).contains("can't start"));
    }

    #[test]
    fn a_play_or_pause_keeps_its_button() {
        for (before, key, no, button) in [
            (true, "pause", "resuming", "▸  "),
            (false, "play", "pausing", "▮▮"),
        ] {
            let mut pane = testing::pane();
            pane.screen.player = Some(Player::App);
            Report {
                playback: Some(Playback {
                    playing: before,
                    disallows: vec![no.to_owned(), "seeking".to_owned()],
                    ..Playback::default()
                }),
                ..Report::default()
            }
            .save();
            pane.report = Report::load();
            pane.command(key);
            assert!(testing::screen(&pane).contains(button), "{key}");
            let left = Report::load().playback.map(|now| now.disallows);
            assert_eq!(left, Some(vec!["seeking".to_owned()]));
        }
    }

    #[test]
    fn long_text_takes_two_rows() {
        assert_eq!(wrap("short", 10), ("short", ""));
        assert_eq!(wrap("a b c d", 5), ("a b c", "d"));
        assert_eq!(wrap("Failed: abcdefgh", 9), ("Failed:", "abcdefgh"));
        assert_eq!(wrap("Failed: abcdefgh", 10), ("Failed:", "abcdefgh"));
        assert_eq!(wrap("No: abcdefgh", 6), ("No: ab", "cdefgh"));
    }

    #[test]
    fn help_covers_the_view_until_closed() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("?"));
        assert!(testing::screen(&pane).contains("Help"));
        pane.on_key(testing::key("b"));
        assert_eq!(testing::started().len(), 0);
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("z"));
        assert!(testing::screen(&pane).contains("Nothing is playing."));
        pane.on_key(testing::key("b"));
        for says in ["Pausing in 30 min.", "Pausing in 45 min."] {
            pane.on_key(testing::key("z"));
            assert_eq!(Listing::load().note.as_deref(), Some(says));
        }
        pane.on_key(testing::key("z"));
        pane.on_key(testing::key("z"));
        assert_eq!(Listing::load().note.as_deref(), Some("Sleep timer off."));
        pane.on_key(testing::key("/"));
        pane.on_key(testing::key("?"));
        pane.on_key(testing::key("z"));
        assert_eq!(pane.screen.input.text(), "?z");
    }

    #[test]
    fn a_new_playlist_is_named_and_made() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("b"));
        pane.on_key(testing::key("c"));
        pane.on_paste("Mix");
        assert!(testing::screen(&pane).contains("Playlist name: "));
        pane.on_key(testing::key("Enter"));
        assert_eq!(testing::started()[1], ["create", "Mix"]);
        assert!(matches!(pane.screen.mode, Mode::Browse));
    }

    #[test]
    fn the_program_draws_and_reads_once() {
        let mut pane = testing::pane();
        pane.one_shot = true;
        pane.on_key(testing::key("b"));
        assert_eq!(testing::screen(&pane), "");
        pane.on_resize(80, 24);
        assert!(testing::screen(&pane).contains("Your library"));
        Listing::default().save();
        assert!(pane.listing().source.is_some());
    }

    #[test]
    fn only_a_changed_state_is_saved() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("b"));
        let state = pane.save_state();
        assert!(state.is_some());
        let mut again = Spotify::load();
        again.on_init(state);
        again.on_tick(1000);
        assert_eq!(again.save_state(), None);
        again.on_key(testing::key("?"));
        assert!(again.save_state().is_some());
    }

    #[test]
    fn quick_presses_are_queued() {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                volume: Some(50),
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        let mut pane_again = Spotify::load();
        pane_again.on_key(testing::key("Up"));
        pane_again.on_key(testing::key("Up"));
        pane.on_tick(1000);
        assert_eq!(testing::started(), [["queued"], ["queued"], ["poll"]]);
        assert_eq!(
            Queue::pop(),
            Some(vec!["volume".to_owned(), "60".to_owned()])
        );
        assert_eq!(Queue::pop(), None);
    }

    #[test]
    fn waits_longer_after_each_ask_without_an_answer() {
        let playback = Some(Playback {
            playing: true,
            ..Playback::default()
        });
        let after = |failures| {
            let report = Report {
                playback: playback.clone(),
                failures,
                ..Report::default()
            };
            due_at(&report, 100_000) - 100_000
        };
        assert_eq!((after(0), after(1), after(3)), (2000, 4000, 16_000));
        assert_eq!(after(200), IDLE_MS);
    }

    #[test]
    fn asks_less_when_nothing_changes_and_at_the_end_of_a_song() {
        let mut report = Report::default();
        assert_eq!(due_at(&report, 100_000), 160_000);
        report.playback = Some(Playback {
            duration_ms: 200_000,
            ..Playback::default()
        });
        assert_eq!(due_at(&report, 100_000), 130_000);
        report.fetched_at_ms = 100_000;
        if let Some(now) = &mut report.playback {
            now.playing = true;
        }
        assert_eq!(due_at(&report, 100_000), 110_000);
        if let Some(now) = &mut report.playback {
            now.progress_ms = 196_000;
        }
        assert_eq!(due_at(&report, 100_000), 104_500);
    }
}

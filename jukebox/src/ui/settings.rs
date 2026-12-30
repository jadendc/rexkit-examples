//! The settings page, and what the look that it chooses does to a finished frame.

use super::{
    chrome::accent_fill,
    lyric_settings::{self, Lyric},
    nav::{draw_page_header, over_back},
    Spotify, View,
};
use crate::{
    cover,
    settings::{self, Settings},
    sleep,
    soloist::Player,
    store::now_ms,
};
use crate::{
    state::{Listing, UpNext},
    store,
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Style,
};
use std::fs;

/// The first row under the title and the keys.
const TOP: u16 = 3;
/// Where the values start.
const VALUE: u16 = 24;

pub(super) const COLORS: [(&str, &str); 7] = [
    ("amber", settings::ACCENT),
    ("green", "#1db954"),
    ("blue", "#3b9cff"),
    ("pink", "#ff5fa2"),
    ("purple", "#a78bfa"),
    ("red", "#ff5c5c"),
    ("white", "#ffffff"),
];
const STEPS: [i8; 4] = [1, 2, 5, 10];
const LOUDNESS: [&str; 5] = ["auto", "off", "quiet", "normal", "loud"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// One of how the lyrics look.
    Lyric(Lyric),
    MusicBrainz,
    Wikipedia,
    Lyrics,
    Accent,
    Custom,
    Contrast,
    Plain,
    Labels,
    Compact,
    Pictures,
    Step,
    Explicit,
    Player,
    Loudness,
    Sleep,
    Defaults,
}

/// A line of the page: each text with its column, style and the row it is of.
type Line = Vec<(u16, String, Style, usize)>;

/// A heading, or a setting that can be chosen.
pub(super) struct Row {
    key: Option<Key>,
    label: &'static str,
    value: String,
    notes: Vec<String>,
}

pub(super) fn row(key: Key, label: &'static str, value: impl Into<String>, notes: &[&str]) -> Row {
    Row {
        key: Some(key),
        label,
        value: value.into(),
        notes: notes.iter().map(|&note| note.to_owned()).collect(),
    }
}

pub(super) const fn heading(label: &'static str) -> Row {
    Row {
        key: None,
        label,
        value: String::new(),
        notes: Vec::new(),
    }
}

pub(super) const fn switch(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// The one `by` places on from `now` in `all`, going around.
pub(super) fn turn<T: Copy + PartialEq>(all: &[T], now: T, by: isize) -> T {
    let at = all.iter().position(|&one| one == now).unwrap_or(0);
    let count = isize::try_from(all.len()).unwrap_or(1);
    let to = (isize::try_from(at).unwrap_or(0) + by).rem_euclid(count);
    all[to.unsigned_abs()]
}

/// Changes the setting `key` to the next of its values, or the one before.
fn change(settings: &mut Settings, key: Key, by: isize) {
    let flip = |on: &mut bool| *on = !*on;
    match key {
        Key::Lyric(key) => lyric_settings::change(&mut settings.lyric_look, key, by),
        Key::MusicBrainz => flip(&mut settings.musicbrainz),
        Key::Wikipedia => flip(&mut settings.wikipedia),
        Key::Lyrics => flip(&mut settings.lyrics),
        Key::Contrast => flip(&mut settings.high_contrast),
        Key::Plain => flip(&mut settings.plain),
        Key::Labels => flip(&mut settings.labels),
        Key::Compact => flip(&mut settings.compact),
        Key::Pictures => flip(&mut settings.pictures_off),
        Key::Explicit => flip(&mut settings.hide_explicit),
        Key::Accent => {
            let colors = COLORS.map(|(_, color)| color);
            let now = settings.accent();
            let now = colors.into_iter().find(|&color| color == now);
            settings.set_accent(turn(&colors, now.unwrap_or(""), by));
        }
        Key::Step => settings.set_volume_step(turn(&STEPS, settings.volume_step(), by)),
        Key::Player => settings.player = turn(&[Player::App, Player::Soloist], settings.player, by),
        Key::Loudness => {
            let now = LOUDNESS.into_iter().find(|&one| one == settings.normalize);
            let to = turn(&LOUDNESS, now.unwrap_or("auto"), by);
            to.clone_into(&mut settings.normalize);
        }
        // Not kept in the settings.
        Key::Custom | Key::Sleep | Key::Defaults => {}
    }
}

/// Has every list read anew, as what they hold has changed.
fn forget_lists() {
    Listing::update(|listing| listing.source = None);
    UpNext::default().save();
    let _ = fs::remove_file(store::path("places.json"));
}

impl Spotify {
    fn setting_rows(&self) -> Vec<Row> {
        let now = settings::get();
        let accent = now.accent();
        let color = COLORS.iter().find(|(_, color)| *color == accent);
        let typed = &self.screen.hex;
        let custom = if typed.is_empty() { &accent } else { typed };
        let sleeps = sleep::minutes_left(now_ms());
        let playing = self.report.playback.as_ref();
        let quality = playing.and_then(super::player::quality);
        let player = match now.player {
            Player::App => "Spotify app",
            Player::Soloist => "Soloist",
        };
        // What the pane was opened with counts over the setting.
        let overridden: Vec<&str> = match self.screen.player {
            Some(Player::App) => vec!["But this pane was opened with the Spotify app."],
            Some(Player::Soloist) => vec!["But this pane was opened with Soloist."],
            None => Vec::new(),
        };
        let loudness = if now.normalize.is_empty() {
            "auto"
        } else {
            &now.normalize
        };
        let restore = if self.screen.restoring {
            "press again to restore"
        } else {
            ""
        };
        let mut rows = vec![
            heading("Outside Spotify, off unless you turn them on"),
            row(
                Key::MusicBrainz,
                "MusicBrainz",
                switch(now.musicbrainz),
                &["Credits and artist facts. Gets a song's ISRC or title and artist, or an artist's Spotify address."],
            ),
            row(
                Key::Wikipedia,
                "Wikipedia",
                switch(now.wikipedia),
                &["Biographies, with MusicBrainz on. Wikidata and Wikipedia get the entry that MusicBrainz links to."],
            ),
            row(
                Key::Lyrics,
                "Lyrics (LRCLIB)",
                switch(now.lyrics),
                &["Gets title, artist, album and length. Spotify's Developer Policy doesn't allow it and may end your app's access."],
            ),
            heading("Looks"),
            row(
                Key::Accent,
                "Accent color",
                color.map_or("custom", |(name, _)| name),
                &[],
            ),
            row(Key::Custom, "Custom color", custom.as_str(), &["Type six hex digits."]),
            row(Key::Contrast, "High contrast", switch(now.high_contrast), &["No dim text."]),
            row(Key::Plain, "Plain symbols", switch(now.plain), &["ASCII in place of special glyphs."]),
            row(Key::Labels, "Words on buttons", switch(now.labels), &[]),
            row(Key::Compact, "Compact rows", switch(now.compact), &["One line each, without covers."]),
            row(Key::Pictures, "Pictures", switch(cover::pictures()), &["Real pictures where Rex can show them."]),
            heading("Playing"),
            row(Key::Step, "Volume step", format!("{}%", now.volume_step()), &[]),
            row(
                Key::Explicit,
                "Hide explicit songs",
                switch(now.hide_explicit),
                &["Left out of lists, and skipped while Jukebox is open: a second or two may be heard, up to ten if started elsewhere. Spotify's own explicit filter, in its app, is the reliable block."],
            ),
            row(Key::Player, "Plays on", player, &overridden),
            row(Key::Loudness, "Soloist loudness", loudness, &["From the next Soloist start."]),
            row(
                Key::Sleep,
                "Sleep timer",
                sleeps.map_or_else(|| "off".to_owned(), |minutes| format!("{minutes} min left")),
                &[],
            ),
            row(Key::Defaults, "Restore defaults", restore, &["You stay logged in."]),
        ];
        // With the other looks, before what is about playing.
        let playing_at = rows.iter().position(|row| row.label == "Playing");
        let at = playing_at.unwrap_or(rows.len());
        rows.splice(at..at, Self::lyric_rows());
        let mut about = heading("Not set here");
        about.notes = vec![
            "Audio quality: Soloist has no setting for it. Choose it in a Spotify app, under the device's quality settings.".to_owned(),
            "Font size and screen readers are your terminal's: a pane can't set them.".to_owned(),
        ];
        if let Some(quality) = quality {
            about.notes.insert(1, format!("Playing now: {quality}."));
        }
        rows.push(about);
        rows
    }

    /// The lines of the page, each with its column, text, style and row, and the chosen row's lines.
    fn setting_lines(&self, columns: u16) -> (Vec<Line>, (usize, usize)) {
        let dim = Style::plain().dim();
        let room = usize::from(columns.saturating_sub(6)).max(1);
        let mut lines = Vec::new();
        let mut chosen = (0, 0);
        for (at, one) in self.setting_rows().into_iter().enumerate() {
            let from = lines.len();
            let picked = one.key.is_some() && self.picked_setting() == one.key;
            match one.key {
                None => {
                    if at > 0 {
                        lines.push(Vec::new());
                    }
                    lines.push(vec![(3, one.label.to_owned(), Style::plain().bold(), at)]);
                }
                Some(key) => {
                    let label = if picked {
                        accent_fill()
                    } else {
                        Style::plain()
                    };
                    let after = u16::try_from(width(one.label)).unwrap_or(0) + 7;
                    let x = if columns >= VALUE + 16 { VALUE } else { after };
                    // A color of the lyrics shows what is being typed for it.
                    let typed = &self.screen.hex;
                    let typing = picked && matches!(key, Key::Lyric(_)) && !typed.is_empty();
                    let value = if typing {
                        typed.clone()
                    } else if key == Key::Accent {
                        format!("‹ {} ›", one.value)
                    } else {
                        one.value
                    };
                    lines.push(vec![
                        (5, one.label.to_owned(), label, at),
                        (x, value, Style::plain().fg(settings::get().accent()), at),
                    ]);
                    if key == Key::Custom {
                        // What the color looks like, with text on it and as text.
                        lines.push(vec![
                            (7, " Play ".to_owned(), accent_fill(), at),
                            (
                                14,
                                "━━━●───".to_owned(),
                                Style::plain().fg(settings::get().accent()),
                                at,
                            ),
                        ]);
                    }
                }
            }
            let indent = if one.key.is_some() { 7 } else { 3 };
            for note in &one.notes {
                for part in super::info::lines(note, room.saturating_sub(indent - 3)) {
                    let x = u16::try_from(indent).unwrap_or(3);
                    lines.push(vec![(x, part, dim.clone(), at)]);
                }
            }
            if picked {
                chosen = (from, lines.len());
            }
        }
        (lines, chosen)
    }

    pub(super) fn picked_setting(&self) -> Option<Key> {
        let mut keys = self.setting_rows().into_iter().filter_map(|row| row.key);
        keys.nth(self.screen.setting)
    }

    /// The first line that shows, so that the chosen setting does.
    fn settings_top(height: u16, (from, to): (usize, usize)) -> usize {
        let room = usize::from(height.saturating_sub(TOP));
        // The first one keeps its heading.
        to.saturating_sub(room).min(from)
    }

    pub(super) fn open_settings(&mut self) {
        if self.screen.view == View::Settings {
            return;
        }
        self.forget_note();
        self.remember();
        self.screen.view = View::Settings;
        self.uncover();
        self.screen.setting = 0;
        self.screen.hex.clear();
        self.screen.restoring = false;
    }

    fn move_setting(&mut self, by: isize) {
        let count = self
            .setting_rows()
            .iter()
            .filter(|row| row.key.is_some())
            .count();
        let to = self.screen.setting.saturating_add_signed(by);
        self.screen.setting = to.min(count.saturating_sub(1));
        self.screen.hex.clear();
        self.screen.restoring = false;
    }

    fn save(&mut self, change: impl FnOnce(&mut Settings)) {
        if let Err(err) = settings::update(change) {
            self.report.problem = Some(err.to_string());
        }
    }

    fn choose_setting(&mut self, by: isize) {
        match self.picked_setting() {
            Some(Key::Sleep) => {
                if sleep::cycle().is_some() {
                    self.start(&["sleep"]);
                }
            }
            Some(Key::Defaults) => {
                let armed = self.screen.restoring;
                self.screen.restoring = !armed;
                if armed {
                    self.save(|settings| *settings = Settings::default());
                    self.screen.hex.clear();
                }
            }
            Some(key) => {
                self.save(|settings| change(settings, key, by));
                // A mode that takes all would hide this page.
                self.uncover();
                if key == Key::Explicit {
                    forget_lists();
                }
            }
            None => {}
        }
    }

    /// Takes a digit of a color that can be typed, and uses it as soon as it is whole.
    pub(super) fn type_color(&mut self, text: &str) {
        let Some(key) = self.picked_setting() else {
            return;
        };
        let takes = matches!(
            key,
            Key::Custom | Key::Lyric(Lyric::Current | Lyric::Other | Lyric::Background)
        );
        if !takes {
            return;
        }
        if let Some(color) = settings::color(text) {
            self.screen.hex = color;
        } else {
            for letter in text.chars().filter(char::is_ascii_hexdigit) {
                // A whole color starts anew.
                if self.screen.hex.len() >= 7 || self.screen.hex.is_empty() {
                    "#".clone_into(&mut self.screen.hex);
                }
                self.screen.hex.push(letter);
            }
        }
        // Part of a color changes nothing.
        let typed = self.screen.hex.clone();
        if settings::color(&typed).is_none() {
            return;
        }
        self.save(|settings| match key {
            Key::Lyric(key) => {
                lyric_settings::set_color(&mut settings.lyric_look, key, &typed);
            }
            _ => settings.set_accent(&typed),
        });
    }

    pub(super) fn settings_key(&mut self, key: &str) {
        self.forget_note();
        match key {
            "Esc" | "," => self.go_back(),
            "Up" | "k" => self.move_setting(-1),
            "Down" | "j" => self.move_setting(1),
            "Enter" | "Space" | " " | "Right" => self.choose_setting(1),
            "Left" => self.choose_setting(-1),
            "Backspace" => {
                self.screen.hex.pop();
            }
            _ if key.chars().count() == 1 => self.type_color(key),
            _ => {}
        }
    }

    pub(super) fn settings_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => self.move_setting(-1),
            MouseKind::ScrollDown => self.move_setting(1),
            MouseKind::Down if over_back(event) => self.go_back(),
            MouseKind::Down => {
                let Some(row) = event.y.checked_sub(TOP) else {
                    return;
                };
                let (lines, chosen) = self.setting_lines(self.body().0);
                let at = Self::settings_top(self.body().1, chosen) + usize::from(row);
                let Some(&(.., clicked)) = lines.get(at).and_then(|line| line.first()) else {
                    return;
                };
                let rows = self.setting_rows();
                if rows[clicked].key.is_none() {
                    return;
                }
                let keys = rows[..clicked]
                    .iter()
                    .filter(|row| row.key.is_some())
                    .count();
                self.move_setting(0);
                if self.screen.setting != keys {
                    self.screen.setting = keys;
                }
                self.choose_setting(1);
            }
            _ => {}
        }
    }

    pub(super) fn draw_settings(&self, frame: &mut Frame) {
        let keys = "esc back · up down choose · enter or left right change";
        draw_page_header(frame, "Settings", keys);
        let (lines, chosen) = self.setting_lines(frame.width);
        let top = Self::settings_top(frame.height, chosen);
        for (y, spans) in (TOP..frame.height).zip(lines.into_iter().skip(top)) {
            for (x, text, style, _) in spans {
                let room = usize::from(frame.width.saturating_sub(x));
                frame.print_styled(x, y, truncate(&text, room), style);
            }
        }
    }
}

/// A special glyph in ASCII, as wide as it was.
const fn ascii(glyph: char) -> char {
    match glyph {
        '▸' | '›' | '→' => '>',
        '◂' | '‹' => '<',
        '▮' => '|',
        '━' | '╾' => '=',
        '─' | '·' => '-',
        '●' => 'O',
        '♪' => 'V',
        '♥' => '*',
        '♡' => '+',
        '⋯' => ':',
        '░' | '…' => '.',
        '↓' => 'v',
        '↑' => '^',
        '⇄' => 'x',
        '↻' => '@',
        other => other,
    }
}

/// Makes a finished frame as plain as asked. In one place, so that no view can miss it.
pub(super) fn adapt(frame: &mut Frame) {
    let now = settings::get();
    if !now.plain && !now.high_contrast {
        return;
    }
    for span in frame.ops.iter_mut().flat_map(|op| &mut op.spans) {
        if let Some(style) = &mut span.style {
            style.dim &= !now.high_contrast;
        }
        // A picture's marker has a path in it.
        if now.plain && !span.text.starts_with(cover::MARKER) {
            span.text = span.text.chars().map(ascii).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, lyrics, state::Report, testing};
    use rexkit_block::{MouseKind, RexBlock};

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                playing: true,
                uri: "spotify:track:t".to_owned(),
                duration_ms: 100_000,
                volume: Some(50),
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(80, 60);
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    /// Moves to the setting with `label`.
    fn choose(pane: &mut Spotify, label: &str) {
        let rows = pane.setting_rows();
        let keys = rows.iter().filter(|row| row.key.is_some());
        let at = keys.map(|row| row.label).position(|one| one == label);
        assert!(at.is_some(), "{label}");
        pane.screen.setting = at.unwrap_or(0);
    }

    fn frame(pane: &Spotify) -> Frame {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        frame
    }

    #[test]
    fn opens_from_a_key_and_a_link_and_goes_back_where_it_was() {
        let mut pane = pane();
        press(&mut pane, &[",", "Esc"]);
        assert_eq!(pane.screen.view, View::Player);
        press(&mut pane, &["b", ",", ","]);
        assert_eq!(pane.screen.view, View::List);
        // The link at the foot of the player, and the line of keys to go back.
        let mut pane = self::pane();
        let link = frame(&pane)
            .ops
            .into_iter()
            .find(|op| op.spans.iter().any(|span| span.text == ", settings"));
        let (x, y) = link.map_or((0, 0), |op| (op.x, op.y));
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
        assert_eq!(pane.screen.view, View::Settings);
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 1));
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn keys_and_clicks_change_and_save_each_setting() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        for label in [
            "MusicBrainz",
            "Wikipedia",
            "Lyrics (LRCLIB)",
            "High contrast",
        ] {
            choose(&mut pane, label);
            press(&mut pane, &["Enter"]);
        }
        for label in [
            "Plain symbols",
            "Words on buttons",
            "Compact rows",
            "Pictures",
        ] {
            choose(&mut pane, label);
            press(&mut pane, &["Space"]);
        }
        let now = settings::get();
        assert!(now.musicbrainz && now.wikipedia && now.lyrics && now.high_contrast);
        assert!(now.plain && now.labels && now.compact && now.pictures_off);
        assert!(lyrics::enabled() && !cover::pictures());
        choose(&mut pane, "Volume step");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().volume_step(), 10);
        press(&mut pane, &["Left", "Left"]);
        assert_eq!(settings::get().volume_step(), 2);
        choose(&mut pane, "Plays on");
        press(&mut pane, &["Enter"]);
        assert_eq!(Player::saved(), Player::Soloist);
        choose(&mut pane, "Soloist loudness");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().normalize, "off");
        choose(&mut pane, "Sleep timer");
        press(&mut pane, &["Enter"]);
        assert_eq!(
            testing::started().last().map(|words| words.join(" ")),
            Some("sleep".to_owned())
        );
        // A click changes what is on its line.
        press(&mut pane, &["Esc", ","]);
        let at = frame(&pane)
            .ops
            .into_iter()
            .find(|op| op.spans.iter().any(|span| span.text == "Wikipedia"));
        let y = at.map_or(0, |op| op.y);
        pane.on_mouse(testing::mouse(MouseKind::Down, 6, y));
        assert!(!settings::get().wikipedia);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 6, y));
        assert_eq!(pane.screen.setting, 2);
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 6, y));
        assert_eq!(pane.screen.setting, 1);
        // A heading takes no click.
        pane.on_mouse(testing::mouse(MouseKind::Down, 6, TOP));
        assert_eq!(pane.screen.setting, 1);
    }

    #[test]
    fn a_color_is_a_preset_or_typed_and_text_on_it_reads() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        choose(&mut pane, "Accent color");
        press(&mut pane, &["Right"]);
        assert_eq!(settings::get().accent(), "#1db954");
        press(&mut pane, &["Left", "Left"]);
        assert_eq!(settings::get().accent(), "#ffffff");
        assert_eq!(accent_fill().fg.as_deref(), Some("#000000"));
        choose(&mut pane, "Custom color");
        press(&mut pane, &["1", "0", "2", "0"]);
        assert_eq!(settings::get().accent(), "#ffffff");
        press(&mut pane, &["4", "0"]);
        assert_eq!(settings::get().accent(), "#102040");
        assert_eq!(accent_fill().fg.as_deref(), Some("#ffffff"));
        assert_eq!(accent_fill().bg.as_deref(), Some("#102040"));
        press(&mut pane, &["a", "Backspace"]);
        assert_eq!(pane.screen.hex, "#");
        pane.on_paste("#00FF00");
        assert_eq!(settings::get().accent(), "#00ff00");
        // It shows on the page before leaving it.
        assert!(frame(&pane)
            .ops
            .iter()
            .any(|op| op.spans.iter().any(|span| {
                span.style.as_ref().and_then(|style| style.bg.as_deref()) == Some("#00ff00")
            })));
    }

    #[test]
    fn restoring_defaults_takes_two_presses_and_keeps_the_login() {
        let mut pane = pane();
        assert!(settings::update(|now| now.plain = true).is_ok());
        press(&mut pane, &[","]);
        choose(&mut pane, "Restore defaults");
        press(&mut pane, &["Enter"]);
        assert!(settings::get().plain);
        assert!(testing::screen(&pane).contains("press again to restore"));
        press(&mut pane, &["k", "j", "Enter"]);
        assert!(settings::get().plain);
        press(&mut pane, &["Enter"]);
        assert_eq!(*settings::get(), Settings::default());
        assert!(crate::store::path("tokens.json").is_file());
    }

    #[test]
    fn plain_and_high_contrast_change_every_view() {
        let mut pane = pane();
        pane.on_resize(80, 30);
        let text = |pane: &Spotify| testing::screen(pane);
        assert!(text(&pane).contains('▮') && text(&pane).contains('━'));
        assert!(settings::update(|now| {
            now.plain = true;
            now.high_contrast = true;
        })
        .is_ok());
        for keys in [&[][..], &["b"], &["Esc", ","]] {
            press(&mut pane, keys);
            let frame = frame(&pane);
            for span in frame.ops.iter().flat_map(|op| &op.spans) {
                assert!(
                    span.style.as_ref().is_none_or(|style| !style.dim),
                    "{}",
                    span.text
                );
                assert!(span.text.chars().all(|c| ascii(c) == c), "{}", span.text);
            }
        }
    }

    #[test]
    fn words_on_buttons_and_compact_rows() {
        let mut pane = pane();
        assert!(settings::update(|now| now.labels = true).is_ok());
        for columns in [80, 30] {
            pane.on_resize(columns, 30);
            let text = testing::screen(&pane);
            for word in ["prev", "next"] {
                assert!(text.contains(word), "{columns} {word}: {text}");
            }
        }
    }

    #[test]
    fn fits_short_and_narrow_panes() {
        let mut pane = pane();
        press(&mut pane, &[","]);
        pane.on_resize(30, 12);
        for _ in 0..30 {
            press(&mut pane, &["Down"]);
        }
        let shown = frame(&pane);
        assert!(testing::screen(&pane).contains("Restore defaults"));
        assert!(shown.ops.iter().all(|op| op.y < 12));
    }

    /// One event as Rex has it done: by a new process, which reads everything anew.
    fn process<T: Send + 'static>(
        state: &mut Option<serde_json::Value>,
        columns: u16,
        event: impl FnOnce(&mut Spotify) -> T + Send + 'static,
    ) -> T {
        let kept = state.clone();
        let (saved, result) = testing::elsewhere(move || {
            let mut pane = Spotify::load();
            pane.on_init(kept.or_else(|| Some(serde_json::json!({}))));
            pane.on_resize(columns, 60);
            let result = event(&mut pane);
            (pane.save_state(), result)
        })
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        *state = saved.or_else(|| state.take());
        result
    }

    /// Presses enter on the setting `label` until `done`, on the page.
    fn set(label: &'static str, done: fn(&settings::Settings) -> bool) {
        process(&mut None, 80, move |pane| {
            press(pane, &[","]);
            choose(pane, label);
            for _ in 0..12 {
                if done(&settings::get()) {
                    break;
                }
                press(pane, &["Enter"]);
            }
            assert!(done(&settings::get()), "{label}");
        });
    }

    /// The frame of a new process, after `keys`.
    fn shown(columns: u16, keys: &'static [&'static str]) -> String {
        process(&mut None, columns, move |pane| {
            press(pane, keys);
            let mut frame = Frame::new(columns, 60);
            pane.render(&mut frame);
            serde_json::to_string(&frame.ops).unwrap_or_default()
        })
    }

    fn playing() {
        drop(pane());
    }

    #[test]
    fn a_step_of_one_percent_moves_both_sliders_by_one() {
        playing();
        set("Volume step", |now| now.volume_step() == 1);
        let mut volume: i8 = 50;
        let now = || Report::load().playback.and_then(|now| now.volume);
        for (view, columns) in [("w", 80), ("w", 100), ("b", 60), ("b", 80), ("b", 120)] {
            let mut state = None;
            if view == "b" {
                process(&mut state, columns, |pane| press(pane, &["b"]));
            }
            if view == "w" {
                for (key, by) in [("+", 1), ("Up", 1), ("-", -1), ("Down", -1), ("+", 1)] {
                    process(&mut state, columns, move |pane| press(pane, &[key]));
                    volume += by;
                    assert_eq!(now(), Some(volume.unsigned_abs()), "{key} {columns}");
                }
            }
            for (kind, by) in [(MouseKind::ScrollUp, 1), (MouseKind::ScrollUp, 1)] {
                let drawn = process(&mut state, columns, move |pane| {
                    let slider = pane.slider(pane.screen.view != View::Player);
                    assert!(slider.is_some(), "a slider");
                    if let Some(slider) = slider {
                        pane.on_mouse(testing::mouse(kind, slider.x, slider.y));
                    }
                    testing::screen_of(pane, columns, 60)
                });
                volume += by;
                assert_eq!(now(), Some(volume.unsigned_abs()), "{view} {columns}");
                assert!(
                    drawn.contains(&format!("{volume}%")),
                    "{view} {columns} {drawn}"
                );
            }
        }
    }

    #[test]
    fn the_looks_take_effect_in_processes_started_after() {
        playing();
        let before = shown(100, &[]);
        assert!(
            before.contains("▮▮") && before.contains(r#""dim":true"#) && before.contains("#f5a623")
        );
        set("Accent color", |now| now.accent() != settings::ACCENT);
        assert!(!shown(100, &[]).contains("#f5a623"));
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Custom color");
            pane.on_paste("#123456");
        });
        assert!(shown(100, &[]).contains("#123456"));
        set("High contrast", |now| now.high_contrast);
        assert!(!shown(100, &[]).contains(r#""dim":true"#));
        set("Words on buttons", |now| now.labels);
        assert!(shown(100, &[]).contains("pause"));
        set("Plain symbols", |now| now.plain);
        assert!(!shown(100, &[]).contains('▮'));
        set("Compact rows", |now| now.compact);
        assert_eq!(process(&mut None, 100, |pane| pane.row_height()), 1);
        set("Pictures", |now| now.pictures_off);
        assert!(!process(&mut None, 80, |_| crate::cover::pictures()));
    }

    #[test]
    fn playing_settings_take_effect_in_processes_started_after() {
        playing();
        set("Plays on", |now| now.player == Player::Soloist);
        let started = process(&mut None, 80, |pane| {
            pane.start_playing(&["songs", "spotify:track:t"]);
            testing::started()
        });
        assert_eq!(started[0][0], crate::background::HERE);
        set("Soloist loudness", |now| now.normalize == "loud");
        let level = process(&mut None, 80, |_| settings::get().normalize.clone());
        assert_eq!(level, "loud");
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Sleep timer");
            press(pane, &["Enter"]);
        });
        assert!(process(&mut None, 80, |_| sleep::minutes_left(now_ms())).is_some());
        process(&mut None, 80, |pane| {
            press(pane, &[","]);
            choose(pane, "Restore defaults");
            press(pane, &["Enter"]);
        });
        // The first press only asks, and its pane remembers that.
        let mut state = None;
        for _ in 0..2 {
            process(&mut state, 80, |pane| {
                if pane.screen.view != View::Settings {
                    press(pane, &[","]);
                    choose(pane, "Restore defaults");
                }
                press(pane, &["Enter"]);
            });
        }
        assert_eq!(*settings::get(), settings::Settings::default());
    }

    #[test]
    fn outside_services_are_asked_only_once_switched_on() {
        playing();
        assert!(!process(&mut None, 80, |_| lyrics::enabled()));
        set("Lyrics (LRCLIB)", |now| now.lyrics);
        assert!(process(&mut None, 80, |_| lyrics::enabled()));
        set("MusicBrainz", |now| now.musicbrainz);
        set("Wikipedia", |now| now.wikipedia);
        let both = process(&mut None, 80, |_| {
            let now = settings::get();
            (now.musicbrainz, now.wikipedia)
        });
        assert_eq!(both, (true, true));
    }

    #[test]
    fn says_when_the_pane_was_opened_with_a_player_of_its_own() {
        let mut pane = pane();
        pane.on_options(serde_json::json!({ "player": "app" }));
        press(&mut pane, &[","]);
        assert!(testing::screen_of(&pane, 80, 60).contains("this pane was opened with"));
    }
}

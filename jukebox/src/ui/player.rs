//! The view of what is playing.
//!
//! ```text
//! tabs
//! cover  title
//! cover  artist
//! cover  album · year
//! cover  progress bar
//! cover  buttons, lyrics
//! cover  shuffle, repeat, volume
//! cover  device, sleep timer
//! cover  problem or note
//!        what plays next, in a pane tall enough
//!        help and link, on the last line
//! ```
//!
//! A short pane leaves out the empty rows, and then what doesn't fit. What Spotify disallows is left
//! out, and its key and click do nothing.

use super::{
    accent,
    chrome::{credits_on_tabs, print_to},
    menu::after,
};
use super::{
    chrome::{accent_fill, clicked, draw_transport, progress_spans, quiet_fill, transport},
    line,
    seek::Bar,
    volume::{self, Slider},
    wrap, Spotify, View,
};
use crate::{
    api::{Playback, Source},
    cover::{self, Cover},
    desktop, sleep, soloist,
    state::Report,
    store::{self, now_ms},
};
use rexkit_block::{widgets::width, Frame, MouseEvent, MouseKind, Style};
use std::io;

/// Where the parts of the player are. The artist and album are under the title, and the sleep timer
/// under the device.
#[derive(Clone, Copy)]
struct Rows {
    title: u16,
    bar: u16,
    buttons: u16,
    modes: u16,
    device: u16,
    note: u16,
}

/// The first height with room for empty rows between the parts.
const TALL: u16 = 20;

const fn rows(height: u16) -> Rows {
    if height >= TALL {
        Rows {
            title: 3,
            bar: 7,
            buttons: 9,
            modes: 11,
            device: 13,
            note: 16,
        }
    } else {
        Rows {
            title: 2,
            bar: 5,
            buttons: 6,
            modes: 7,
            device: 8,
            note: 10,
        }
    }
}

/// The first row below the cover of a tall pane, with one empty.
const UNDER_COVER: u16 = cover::COLUMNS / 2 + 4;
/// The cover only shows when the pane is this wide.
const COVER_FROM_WIDTH: u16 = 80;
const SEEK_MS: u64 = 10_000;
/// Speech is skipped through in longer steps.
const SPEECH_SEEK_MS: u64 = 15_000;
/// Time before looking for the app again, if the last search said nothing.
const DETECT_MS: u64 = 30_000;
/// How far right the cover pushes everything else.
const fn indent(pane_width: u16) -> u16 {
    if pane_width >= COVER_FROM_WIDTH {
        cover::COLUMNS + 2
    } else {
        0
    }
}

pub(super) fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// The first column of the progress bar, counted like the buttons', and its length.
fn bar_place(duration_ms: u64, pane_width: u16) -> (u16, u16) {
    // The time so far is printed as wide as the whole one.
    let time = width(&clock(duration_ms));
    let room = usize::from((pane_width - indent(pane_width)).saturating_sub(4));
    let length = room.saturating_sub(2 * time + 2).min(60);
    let small = |cells: usize| u16::try_from(cells).unwrap_or(0);
    (small(4 + time), small(length))
}

pub(super) fn disallows(playback: &Playback, what: &str) -> bool {
    playback.disallows.iter().any(|no| no == what)
}

/// Whether the button or key for `command` does anything.
pub(super) fn allowed(playback: &Playback, command: &str) -> bool {
    let what = match command {
        "play" => "resuming",
        "pause" => "pausing",
        "next" => "skipping_next",
        "previous" => "skipping_prev",
        "device" => "transferring_playback",
        _ => return true,
    };
    !disallows(playback, what)
}

/// Whether repeat may change at all.
pub(super) fn repeats(playback: &Playback) -> bool {
    !disallows(playback, "toggling_repeat_context") || !disallows(playback, "toggling_repeat_track")
}

/// The repeat state after the current one, past any that is disallowed.
fn next_repeat(playback: &Playback) -> Option<&'static str> {
    if !repeats(playback) {
        return None;
    }
    let states = ["off", "context", "track"];
    let at = states.iter().position(|state| *state == playback.repeat);
    let from = at.map_or(0, |at| at + 1);
    let mut after = states.into_iter().cycle().skip(from).take(states.len());
    after.find(|state| *state == "off" || !disallows(playback, &format!("toggling_repeat_{state}")))
}

fn seek_step(uri: &str) -> u64 {
    let speech = ["spotify:episode:", "spotify:chapter:"];
    if speech.iter().any(|kind| uri.starts_with(kind)) {
        SPEECH_SEEK_MS
    } else {
        SEEK_MS
    }
}

/// How good the sound is, which only Soloist says.
pub(super) fn quality(playback: &Playback) -> Option<String> {
    let quality = playback.quality.as_ref()?;
    if playback.device != soloist::NAME {
        return None;
    }
    let tier = quality.tier.to_lowercase().replace('_', " ");
    Some(match quality.bit_depth {
        Some(bits) => format!("{tier} {bits}-bit"),
        None => tier,
    })
}

/// Whether the buttons are the small ones, so that the link to the lyrics still fits beside them.
const fn compact(pane_width: u16) -> bool {
    pane_width - indent(pane_width) < 36
}

/// The buttons of a pane this wide, and after them the one for the lyrics.
fn buttons(pane_width: u16, playing: bool) -> [(u16, &'static str, &'static str); 4] {
    let small = compact(pane_width);
    let [previous, middle, next] = transport(3, playing, small);
    let lyrics = if small { 19 } else { 25 };
    [previous, middle, next, (lyrics, " lyrics ", "l")]
}

/// Shuffle and repeat, each with its column, key and whether it is on. What is disallowed is left
/// out.
fn modes(playback: &Playback) -> Vec<(u16, &'static str, (&'static str, bool))> {
    let repeat = match playback.repeat.as_str() {
        "context" => (" repeat all ", ("x", true)),
        "track" => (" repeat one ", ("x", true)),
        _ => (" repeat ", ("x", false)),
    };
    let shuffle = (" shuffle ", ("s", playback.shuffle));
    let mut x = 3;
    [
        (!disallows(playback, "toggling_shuffle")).then_some(shuffle),
        repeats(playback).then_some(repeat),
    ]
    .into_iter()
    .flatten()
    .map(|(label, what)| {
        let at = x;
        // No label is near the limits of `u16`.
        x += u16::try_from(width(label)).unwrap_or(0) + 1;
        (at, label, what)
    })
    .collect()
}

/// The device, and how good the sound is.
fn device_text(playback: &Playback) -> String {
    let device = format!("on {}", playback.device);
    match quality(playback) {
        Some(quality) => format!("{device} · {quality}"),
        None => device,
    }
}

/// What a key just did, or else what went wrong, and where it goes.
struct Message<'a> {
    x: u16,
    y: u16,
    first: &'a str,
    rest: &'a str,
}

impl Spotify {
    fn message(&self, (pane, height): (u16, u16)) -> Option<Message<'_>> {
        let text = self.report.note.as_ref().or(self.report.problem.as_ref())?;
        let indent = indent(pane);
        let long = width(text) > usize::from(pane.saturating_sub(indent + 4));
        // A link is only of use whole, so a long one goes below the cover, where there is room.
        let (x, y) = if long && indent > 0 && height > UNDER_COVER + 2 {
            (3, UNDER_COVER)
        } else {
            (indent + 3, rows(height).note)
        };
        let (first, rest) = wrap(text, usize::from(pane.saturating_sub(x + 1)));
        // In a short pane it moves up, over the links if it has to.
        let taken = if rest.is_empty() { 1 } else { 2 };
        let y = y.min(height.saturating_sub(taken)).max(1);
        Some(Message { x, y, first, rest })
    }

    /// The first row under the player, its cover and what it says.
    pub(super) fn player_end(&self, size: (u16, u16)) -> u16 {
        let rows = rows(size.1);
        let status = rows.device + 2;
        let own = if indent(size.0) > 0 {
            // Also where no cover is drawn yet, or a picture takes its place.
            status.max(rows.title + cover::COLUMNS / 2)
        } else {
            status
        };
        self.message(size).map_or(own, |message| {
            let lines = if message.rest.is_empty() { 1 } else { 2 };
            own.max(message.y + lines)
        })
    }

    /// The first row that the player may not use: the links', or a message's in a short pane.
    fn controls_end(&self, size: (u16, u16)) -> u16 {
        let links = size.1.saturating_sub(1);
        let beside = indent(size.0) + 3;
        match self.message(size) {
            Some(message) if message.x == beside => message.y.min(links),
            _ => links,
        }
    }

    /// Whether a message is where the links are.
    fn links_covered(&self, size: (u16, u16)) -> bool {
        self.message(size).is_some_and(|message| {
            let after = message.y + if message.rest.is_empty() { 1 } else { 2 };
            (message.y..after).contains(&size.1.saturating_sub(1))
        })
    }

    pub(super) fn draw_player(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let indent = indent(frame.width);
        let left = indent + 3;
        let size = (frame.width, frame.height);
        let rows = rows(frame.height);
        let end = self.controls_end(size);

        self.draw_tabs(frame);
        if let Some(message) = self.message(size) {
            line(frame, message.x, message.y, message.first, dim.clone());
            if !message.rest.is_empty() {
                line(frame, message.x, message.y + 1, message.rest, dim.clone());
            }
        }
        if !self.links_covered(size) && !credits_on_tabs(frame.width) {
            let y = frame.height.saturating_sub(1);
            line(frame, left, y, "Content from Spotify", dim.clone());
        }
        let text = |frame: &mut Frame, y: u16, text: &str, style: Style| {
            if y < end {
                line(frame, left, y, text, style);
            }
        };
        if let Some(minutes) = sleep::minutes_left(now_ms()) {
            let sleeps = format!("sleep {minutes}m");
            text(frame, rows.device + 1, &sleeps, dim.clone());
        }

        let title = rows.title;
        let Some(playback) = &self.report.playback else {
            text(frame, title, "Nothing is playing.", Style::plain().bold());
            let how = "Start something in Spotify, or press / to search.";
            text(frame, title + 1, how, dim.clone());
            text(frame, title + 2, "o opens Spotify.", dim);
            return;
        };
        if indent > 0 {
            let cover = Cover::load();
            // The kept cover may still be that of the song before.
            if cover.url == playback.image {
                cover.draw(frame, 3, rows.title, self.shows_pictures);
            }
        }
        let marks = after(left, &playback.title, frame.width, self.liked());
        let room = marks.first().map_or(frame.width, |mark| mark.0 - 1);
        if title < end {
            print_to(
                frame,
                (left, title),
                room,
                &playback.title,
                Style::plain().bold(),
            );
            for (x, label, _) in marks {
                frame.print_styled(x, title, label, Style::plain().fg(accent()));
            }
        }
        text(frame, title + 1, &playback.artist, Style::plain());
        let year = playback.year.map(|year| format!(" · {year}"));
        let album = playback.album.clone() + year.as_deref().unwrap_or_default();
        text(frame, title + 2, &album, dim.clone());
        text(frame, rows.device, &device_text(playback), dim);
        if rows.bar < end {
            self.draw_progress(frame, left, rows.bar, playback);
        }
        if rows.buttons < end {
            let [previous, middle, next, lyrics] = buttons(frame.width, playback.playing);
            let three = [previous, middle, next];
            draw_transport(frame, indent, rows.buttons, three, playback);
            frame.print_styled(indent + lyrics.0, rows.buttons, lyrics.1, quiet_fill());
        }
        if rows.modes < end {
            draw_modes(frame, rows.modes, playback);
        }
        if let Some(slider) = self.player_slider(size) {
            slider.draw(frame);
        }
        self.draw_up_next(frame);
    }

    /// Takes away what the last key said.
    pub(super) fn forget_note(&mut self) {
        if self.report.note.is_some() {
            self.report = Report::update(|report| report.note = None);
        }
    }

    pub(super) fn allows(&self, command: &str) -> bool {
        let playback = self.report.playback.as_ref();
        playback.is_none_or(|now| allowed(now, command))
    }

    fn disallowed(&self, what: &str) -> bool {
        let playback = self.report.playback.as_ref();
        playback.is_some_and(|now| disallows(now, what))
    }

    pub(super) fn uri(&self) -> &str {
        let playback = self.report.playback.as_ref();
        playback.map_or("", |now| now.uri.as_str())
    }

    /// Looks for the Spotify app, if that hasn't been done.
    pub(super) fn want_app(&mut self) {
        if self.app().is_some() {
            return;
        }
        let stamp = store::path("app-asked.json");
        let now = now_ms();
        let asked: Option<u64> = store::read(&stamp);
        if asked.is_some_and(|at| now < at + DETECT_MS) {
            return;
        }
        if store::write(&stamp, &now).is_ok() {
            self.start(&["detect-app"]);
        }
    }

    fn draw_progress(&self, frame: &mut Frame, left: u16, y: u16, playback: &Playback) {
        let progress = self.shown_progress();
        let (_, length) = bar_place(playback.duration_ms, frame.width);
        frame.print(
            left,
            y,
            progress_spans(
                progress,
                playback.duration_ms,
                length,
                self.screen.remaining,
            ),
        );
    }

    pub(super) fn player_key(&mut self, key: &str) {
        self.forget_note();
        let progress = self.report.progress_ms(now_ms());
        let step = seek_step(self.uri());
        match key {
            "Space" | " " => self.toggle(),
            "n" => self.command("next"),
            "p" => self.command("previous"),
            "Left" => self.seek(progress.saturating_sub(step)),
            "Right" => self.seek(progress + step),
            "Up" | "+" => self.change_volume(volume::step()),
            "Down" | "-" => self.change_volume(-volume::step()),
            "s" => self.toggle_shuffle(),
            "x" => self.change_repeat(),
            "d" if !self.disallowed("transferring_playback") => {
                self.screen.trail.clear();
                self.open(Source::Devices);
            }
            "r" => {
                self.command("poll");
                // It may have been installed since the last look.
                if !self.installed() {
                    self.start(&["detect-app"]);
                }
            }
            "o" => self.opened(desktop::open(self.uri(), self.installed())),
            "y" => self.copy_link(),
            "/" => self.search(),
            "b" => {
                self.screen.trail.clear();
                self.open(Source::Library);
            }
            "f" => self.save_current(),
            "." => self.playing_menu(false),
            "i" => {
                let uri = self.report.playback.as_ref().map(|now| now.uri.clone());
                self.screen.trail.clear();
                self.add_to_playlist(uri.unwrap_or_default());
            }
            "q" => {
                self.screen.trail.clear();
                self.open(Source::Queue);
            }
            "h" => {
                self.screen.trail.clear();
                self.open(Source::Recent);
            }
            "a" => self.open_album(),
            "t" => self.open_artist(),
            "l" => {
                self.remember();
                self.show(View::Lyrics);
            }
            "u" => self.return_to_list(),
            "j" => self.scroll_up_next(true),
            "k" => self.scroll_up_next(false),
            _ => {}
        }
    }

    pub(super) fn player_mouse(&mut self, event: &MouseEvent) {
        if matches!(event.kind, MouseKind::ScrollUp | MouseKind::ScrollDown) {
            if self.over_up_next(event.y) {
                self.scroll_up_next(event.kind == MouseKind::ScrollDown);
            }
            return;
        }
        if event.kind != MouseKind::Down {
            return;
        }
        let rows = rows(self.body().1);
        if self.click_up_next(event.x, event.y) {
            return;
        }
        // Clicks left of the player are on the cover.
        let Some(column) = event.x.checked_sub(indent(self.body().0)) else {
            let cover = rows.title..rows.title + cover::COLUMNS / 2;
            if event.x >= 3 && cover.contains(&event.y) {
                self.playing_menu(true);
            }
            return;
        };
        if event.y < self.controls_end(self.body()) && self.click_marks(event) {
            return;
        }
        if event.y < self.controls_end(self.body()) && self.click_album(column, event.y) {
            return;
        }
        if event.y < self.controls_end(self.body())
            && self.click_names(column, event.y.checked_sub(rows.title))
        {
            return;
        }
        let Some(playback) = &self.report.playback else {
            return;
        };
        if event.y >= self.controls_end(self.body()) {
        } else if event.y == rows.buttons {
            match clicked(&buttons(self.body().0, playback.playing), column) {
                Some("l") => self.player_key("l"),
                Some(command) => self.command(command),
                None => {}
            }
        } else if event.y == rows.modes {
            if let Some((key, _)) = clicked(&modes(playback), column) {
                self.player_key(key);
            }
        } else if event.y == rows.device {
            let name = 3..3 + width(&device_text(playback));
            if name.contains(&usize::from(column)) {
                self.player_key("d");
            }
        }
    }

    /// The volume, after shuffle and repeat.
    pub(super) fn player_slider(&self, size: (u16, u16)) -> Option<Slider> {
        let playback = self.report.playback.as_ref()?;
        let y = rows(size.1).modes;
        let after = modes(playback).last().map_or(3, |&(x, label, _)| {
            x + u16::try_from(width(label)).unwrap_or(0) + 1
        });
        let x = indent(size.0) + after + 1;
        let room = size.0.saturating_sub(x + 1);
        let slider = Slider {
            x,
            y,
            cells: volume::cells(room),
            volume: playback.volume?,
            buttons: volume::buttons(room),
        };
        (y < self.controls_end(size) && slider.width() <= room).then_some(slider)
    }

    pub(super) fn player_bar(&self, size: (u16, u16)) -> Option<Bar> {
        let playback = self.report.playback.as_ref()?;
        let (start, cells) = bar_place(playback.duration_ms, size.0);
        let y = rows(size.1).bar;
        let x = indent(size.0) + start;
        (y < self.controls_end(size)).then_some(Bar { x, y, cells })
    }

    pub(super) fn can_seek(&self) -> bool {
        !self.disallowed("seeking")
    }

    pub(super) fn seek(&mut self, to: u64) {
        let can = |now: &&Playback| !disallows(now, "seeking");
        let Some(playback) = self.report.playback.as_ref().filter(can) else {
            return;
        };
        // Stop short of the end, or the song is skipped.
        let to = to.min(playback.duration_ms.saturating_sub(1000));
        self.change(&["seek", &to.to_string()], |now| now.progress_ms = to);
    }

    fn toggle_shuffle(&mut self) {
        if self.disallowed("toggling_shuffle") {
            return;
        }
        if let Some(on) = self.report.playback.as_ref().map(|now| !now.shuffle) {
            self.change(&["shuffle", &on.to_string()], |now| now.shuffle = on);
        }
    }

    fn change_repeat(&mut self) {
        if let Some(state) = self.report.playback.as_ref().and_then(next_repeat) {
            self.change(&["repeat", state], |now| state.clone_into(&mut now.repeat));
        }
    }

    fn open_album(&mut self) {
        let Some(now) = self
            .report
            .playback
            .as_ref()
            .filter(|now| !now.album_uri.is_empty())
        else {
            return;
        };
        let source = Source::Album {
            uri: now.album_uri.clone(),
            name: now.album.clone(),
        };
        self.open_from(source);
    }

    fn open_artist(&mut self) {
        let Some(now) = self
            .report
            .playback
            .as_ref()
            .filter(|now| !now.artist_uri.is_empty())
        else {
            return;
        };
        let source = Source::Artist {
            uri: now.artist_uri.clone(),
            name: now.artist_name.clone(),
        };
        self.screen.trail.clear();
        self.open(source);
    }

    fn save_current(&mut self) {
        if let Some(uri) = self.report.playback.as_ref().map(|now| now.uri.clone()) {
            self.like(&uri);
        }
    }

    /// The heart and the button after the title.
    fn click_marks(&mut self, event: &MouseEvent) -> bool {
        let Some(now) = &self.report.playback else {
            return false;
        };
        let pane = self.body().0;
        let left = indent(pane) + 3;
        let marks = after(left, &now.title, pane, self.liked());
        let under = event.y == rows(self.body().1).title;
        let Some(key) = clicked(&marks, event.x).filter(|_| under) else {
            return false;
        };
        self.player_key(key);
        true
    }

    /// The album under the artist opens it.
    fn click_album(&mut self, column: u16, y: u16) -> bool {
        let album = self.report.playback.as_ref().map(|now| {
            let here = (3..3 + width(&now.album)).contains(&usize::from(column));
            here && !now.album_uri.is_empty()
        });
        if y != rows(self.body().1).title + 2 || album != Some(true) {
            return false;
        }
        self.open_album();
        true
    }

    /// Says why the browser or the app didn't open.
    pub(super) fn opened(&mut self, done: io::Result<()>) {
        if let Err(err) = done {
            self.report.problem = Some(err.to_string());
        }
    }

    fn copy_link(&mut self) {
        if let Some(url) = desktop::link(self.uri()) {
            self.start(&["copy", &url]);
        }
    }
}

fn draw_modes(frame: &mut Frame, y: u16, playback: &Playback) {
    let indent = indent(frame.width);
    for (x, label, (_, on)) in modes(playback) {
        let style = if on {
            accent_fill()
        } else {
            Style::plain().dim()
        };
        frame.print_styled(indent + x, y, label, style);
    }
}

#[cfg(test)]
mod tests {
    /// The column and row of a button at the top.
    fn at_top(pane: &Spotify, label: &str) -> (u16, u16) {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let found = frame
            .ops
            .iter()
            .find(|op| op.y == 1 && op.spans.iter().any(|span| span.text == label));
        (found.map_or(0, |op| op.x), 1)
    }

    use super::*;
    use crate::{api::Quality, soloist::Player, testing};
    use rexkit_block::RexBlock;

    fn song() -> Playback {
        Playback {
            title: "Title".to_owned(),
            artist: "Tyler, The Creator, Other".to_owned(),
            artist_name: "Tyler, The Creator".to_owned(),
            playing: true,
            progress_ms: 50_000,
            duration_ms: 200_000,
            device: "PC".to_owned(),
            uri: "spotify:track:1".to_owned(),
            album: "Album".to_owned(),
            album_uri: "spotify:album:2".to_owned(),
            artist_uri: "spotify:artist:3".to_owned(),
            volume: Some(50),
            repeat: "off".to_owned(),
            ..Playback::default()
        }
    }

    /// A pane that shows this, without the time moving on.
    fn with(playback: Playback) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(playback),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn click(pane: &mut Spotify, column: u16, row: u16) {
        let x = indent(pane.size.0) + column;
        pane.on_mouse(testing::mouse(MouseKind::Down, x, row));
    }

    /// The commands started, each joined into one line. Queued ones are read from the queue.
    fn sent() -> Vec<String> {
        let queued = std::iter::from_fn(crate::state::Queue::pop);
        let others = testing::started()
            .into_iter()
            .filter(|words| words != &["queued"]);
        others.chain(queued).map(|words| words.join(" ")).collect()
    }

    /// What is drawn, with the row and column of each.
    fn drawn(pane: &Spotify, width: u16, height: u16) -> Vec<(u16, u16, String)> {
        let mut frame = Frame::new(width, height);
        pane.draw_player(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect())
        };
        frame.ops.iter().map(text).collect()
    }

    #[test]
    fn draws_what_is_playing() {
        let mut pane = with(song());
        let screen = testing::screen(&pane);
        for text in [
            "Content from Spotify",
            "Title",
            "Tyler, The Creator, Other",
            "Album",
            "0:50",
            "3:20",
            "▮▮",
            " shuffle \n repeat \n♪ ━",
            " 50% +",
            "on PC",
            " ? ",
            " ⚙ ",
        ] {
            assert!(screen.contains(text), "{text}");
        }
        assert!(!screen.contains("sleep"));
        press(&mut pane, &["z"]);
        pane.report.saved = Some(("spotify:track:1".to_owned(), true));
        pane.report.problem = Some("Oops.".to_owned());
        if let Some(now) = &mut pane.report.playback {
            now.playing = false;
            now.shuffle = true;
        }
        let screen = testing::screen(&pane);
        for text in ["▸", "Title", "♥", "sleep 15m", "Oops."] {
            assert!(screen.contains(text), "{text}");
        }
    }

    #[test]
    fn draws_the_cover_of_this_song() {
        let mut playback = song();
        playback.image = "url".to_owned();
        let pane = with(playback);
        let cover = serde_json::json!({ "url": "url", "pixels": "A".repeat(32 * 32 * 4) });
        assert!(store::write(&store::path("cover.json"), &cover).is_ok());
        assert!(testing::screen(&pane).contains('▀'));
        assert!(!drawn(&pane, 60, 24).iter().any(|(_, _, t)| t.contains('▀')));
    }

    #[test]
    fn says_that_nothing_plays() {
        let mut pane = testing::pane();
        let screen = testing::screen(&pane);
        assert!(screen.contains("Nothing is playing."));
        assert!(screen.contains(" ? "));
        press(
            &mut pane,
            &["Left", "s", "x", "y", "a", "t", "f", "Up", "o"],
        );
        click(&mut pane, 8, rows(24).bar);
        click(&mut pane, 3, rows(24).buttons);
        assert_eq!(sent(), Vec::<String>::new());
        assert_eq!(testing::opened(), ["https://open.spotify.com"]);
    }

    #[test]
    fn says_the_quality_of_soloist_only() {
        let mut playback = song();
        playback.quality = Some(Quality {
            tier: "HI_RES".to_owned(),
            bit_depth: Some(24),
        });
        assert_eq!(quality(&playback), None);
        playback.device = soloist::NAME.to_owned();
        assert_eq!(quality(&playback).as_deref(), Some("hi res 24-bit"));
        let pane = with(playback.clone());
        assert!(testing::screen(&pane).contains("on Rex · hi res 24-bit"));
        playback.quality = Some(Quality {
            tier: "high".to_owned(),
            bit_depth: None,
        });
        assert_eq!(quality(&playback).as_deref(), Some("high"));
    }

    #[test]
    fn keys_change_what_plays() {
        let mut pane = with(song());
        press(&mut pane, &["n", "p", "Right", "Up", "Down", "s", "x", "f"]);
        let sent = sent();
        for command in [
            "next",
            "previous",
            "volume 50",
            "shuffle true",
            "repeat context",
            "save spotify:track:1",
        ] {
            assert!(sent.iter().any(|one| one == command), "{command}: {sent:?}");
        }
        assert!(sent.iter().any(|one| one == "seek 60000"), "{sent:?}");
        press(&mut pane, &["Space"]);
        assert!(!pane.playing());
    }

    #[test]
    fn speech_is_skipped_through_in_longer_steps() {
        for uri in ["spotify:episode:1", "spotify:chapter:1"] {
            let mut playback = song();
            playback.uri = uri.to_owned();
            let mut pane = with(playback);
            press(&mut pane, &["Left"]);
            assert_eq!(sent(), ["seek 35000"]);
        }
    }

    #[test]
    fn keys_open_the_views() {
        for (key, view) in [
            ("/", View::List),
            ("b", View::List),
            ("q", View::List),
            ("d", View::List),
            ("i", View::List),
            ("a", View::List),
            ("t", View::List),
            ("l", View::Lyrics),
        ] {
            let mut pane = with(song());
            press(&mut pane, &[key]);
            assert_eq!(pane.screen.view, view, "{key}");
        }
        // An episode has no album or artist.
        let mut pane = with(Playback::default());
        press(&mut pane, &["a", "t", "w"]);
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn t_opens_an_artist_with_a_comma_in_their_name() {
        let mut pane = with(song());
        press(&mut pane, &["t"]);
        let artist = Source::Artist {
            uri: "spotify:artist:3".to_owned(),
            name: "Tyler, The Creator".to_owned(),
        };
        assert_eq!(pane.screen.trail.last(), Some(&artist));
    }

    #[test]
    fn clicks_do_what_the_keys_do() {
        let mut pane = with(song());
        let at = rows(24);
        click(&mut pane, 17, at.buttons);
        click(&mut pane, 10, at.buttons);
        let (start, length) = bar_place(200_000, 80);
        click(&mut pane, start + length / 2, at.bar);
        let x = indent(pane.size.0) + start + length / 2;
        pane.on_mouse(testing::mouse(MouseKind::Up, x, at.bar));
        click(&mut pane, 1, at.bar);
        click(&mut pane, 3, at.modes);
        click(&mut pane, 13, at.modes);
        let sent = sent();
        assert_eq!(sent.len(), 5, "{sent:?}");
        // On the cover, on nothing, and not a press.
        pane.on_mouse(testing::mouse(MouseKind::Down, 1, at.buttons));
        click(&mut pane, 1, at.title);
        click(&mut pane, 9, at.device);
        pane.on_mouse(testing::mouse(MouseKind::Up, 40, at.buttons));
        click(&mut pane, 10, 23);
        assert_eq!(testing::opened(), Vec::<String>::new());
        assert_eq!(pane.screen.view, View::Player);
        // Help and settings are at the top right.
        let (x, label) = at_top(&pane, " ? ");
        pane.on_mouse(testing::mouse(MouseKind::Down, x, label));
        assert!(pane.screen.help);
        pane.screen.help = false;
        click(&mut pane, 3, at.device);
        assert_eq!(pane.screen.view, View::List);
        pane.show(View::Player);
        click(&mut pane, 25, at.buttons);
        assert_eq!(pane.screen.view, View::Lyrics);
    }

    #[test]
    fn a_short_pane_has_its_buttons_higher_and_smaller_in_a_narrow_one() {
        for (columns, height) in [(80, 14), (30, 24), (30, 12)] {
            let mut pane = with(song());
            pane.on_resize(columns, height);
            let y = rows(height).buttons;
            let before = testing::started().len();
            for (x, _, _) in buttons(columns, true) {
                click(&mut pane, x, y);
                assert!(
                    drawn(&pane, columns, height)
                        .iter()
                        .any(|(row, ..)| *row == y)
                        || pane.screen.view == View::Lyrics
                );
            }
            assert_eq!(pane.screen.view, View::Lyrics);
            assert_eq!(testing::started().len(), before + 3);
        }
    }

    #[test]
    fn leaves_out_what_is_disallowed() {
        let mut playback = song();
        playback.disallows = [
            "pausing",
            "seeking",
            "skipping_next",
            "skipping_prev",
            "toggling_shuffle",
            "toggling_repeat_context",
            "toggling_repeat_track",
            "transferring_playback",
        ]
        .map(str::to_owned)
        .to_vec();
        let mut pane = with(playback);
        let screen = testing::screen(&pane);
        for hidden in ["▮▮  ", "◂◂", "▸▸", "shuffle", "repeat"] {
            assert!(!screen.contains(hidden), "{hidden}");
        }
        assert!(screen.contains("50%"));
        press(
            &mut pane,
            &["Space", "n", "p", "Left", "Right", "s", "x", "d"],
        );
        for column in [3, 10, 17] {
            click(&mut pane, column, rows(24).buttons);
        }
        click(&mut pane, 3, rows(24).modes);
        click(&mut pane, 20, rows(24).bar);
        assert!(pane.on_method("next", serde_json::Value::Null).is_ok());
        assert!(pane.on_method("device", serde_json::Value::Null).is_ok());
        assert_eq!(sent(), Vec::<String>::new());
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn a_paused_song_that_may_not_resume_has_no_play_button() {
        let mut playback = song();
        playback.playing = false;
        playback.disallows = vec!["resuming".to_owned()];
        let mut pane = with(playback);
        assert!(!testing::screen(&pane).contains("▸   "));
        press(&mut pane, &["Space"]);
        assert_eq!(sent(), Vec::<String>::new());
    }

    #[test]
    fn repeat_goes_round_past_what_is_disallowed() {
        let next = |now: &str, no: &[&str]| {
            next_repeat(&Playback {
                repeat: now.to_owned(),
                disallows: no.iter().map(ToString::to_string).collect(),
                ..Playback::default()
            })
        };
        assert_eq!(next("off", &[]), Some("context"));
        assert_eq!(next("context", &[]), Some("track"));
        assert_eq!(next("track", &[]), Some("off"));
        assert_eq!(next("off", &["toggling_repeat_context"]), Some("track"));
        assert_eq!(next("context", &["toggling_repeat_track"]), Some("off"));
        let both = ["toggling_repeat_context", "toggling_repeat_track"];
        assert_eq!(next("off", &both), None);
    }

    #[test]
    fn opens_the_app_and_says_why_it_could_not() {
        let mut pane = with(song());
        assert!(store::write(
            &store::path("app.json"),
            &serde_json::json!({ "installed": true })
        )
        .is_ok());
        assert!(!testing::screen(&pane).contains("OPEN SPOTIFY"));
        press(&mut pane, &["o", "r"]);
        assert_eq!(testing::opened(), ["spotify:track:1"]);
        assert_eq!(testing::started(), [["poll"]]);
        testing::break_starting();
        press(&mut pane, &["o"]);
        assert!(testing::screen(&pane).contains("can't start"));
    }

    #[test]
    fn copies_the_link_and_drops_the_note_at_the_next_key() {
        let mut pane = with(song());
        press(&mut pane, &["y"]);
        assert_eq!(
            testing::started(),
            [["copy", "https://open.spotify.com/track/1"]]
        );
        Report::update(|report| report.note = Some("Link copied.".to_owned()));
        pane.report = Report::load();
        assert!(testing::screen(&pane).contains("Link copied."));
        press(&mut pane, &["w"]);
        assert_eq!(Report::load().note, None);
    }

    #[test]
    fn a_long_link_is_shown_whole() {
        let mut pane = with(song());
        let note = "Copy failed: https://open.spotify.com/track/4uLU6hMCjmi75M1A2tKUQC";
        pane.report.note = Some(note.to_owned());
        let at = |width, height| {
            let drawn = drawn(&pane, width, height);
            let found = drawn
                .into_iter()
                .find(|(_, _, text)| text.starts_with("Copy"));
            found.map(|(y, x, text)| (y, x, text == note))
        };
        assert_eq!(at(80, 24), Some((UNDER_COVER, 3, true)));
        assert_eq!(at(79, 24), Some((rows(24).note, 3, true)));
        // Two rows, over the links where there is no room above them.
        for (width, height, row) in [
            (60, 24, rows(24).note),
            (80, 14, rows(14).note),
            (50, 12, 10),
        ] {
            let drawn = drawn(&pane, width, height);
            let shown: String = drawn
                .iter()
                .filter(|(y, x, _)| (row..row + 2).contains(y) && *x >= indent(width))
                .map(|(_, _, text)| text.as_str())
                .collect();
            assert_eq!(shown.replace(' ', ""), note.replace(' ', ""));
        }
    }

    #[test]
    fn looks_for_the_app_once_in_a_while() {
        testing::login();
        let mut pane = Spotify::load();
        pane.want_app();
        pane.want_app();
        assert_eq!(testing::started(), [["detect-app"]]);
        assert!(store::write(&store::path("app-asked.json"), &0).is_ok());
        pane.on_tick(1000);
        assert_eq!(testing::started()[1], ["detect-app"]);
        press(&mut pane, &["r"]);
        assert!(testing::started().contains(&vec!["detect-app".to_owned()]));
        desktop::detect();
        assert!(store::write(&store::path("app-asked.json"), &0).is_ok());
        let before = testing::started().len();
        pane.want_app();
        assert_eq!(testing::started().len(), before);
    }

    #[test]
    fn finds_what_was_clicked() {
        assert_eq!(clicked(&buttons(80, true), 3), Some("previous"));
        assert_eq!(clicked(&buttons(80, true), 10), Some("pause"));
        assert_eq!(clicked(&buttons(80, false), 10), Some("play"));
        assert_eq!(clicked(&buttons(80, false), 9), None);
        assert_eq!(clicked(&buttons(30, false), 19), Some("l"));
    }

    #[test]
    fn time_is_minutes_and_seconds() {
        assert_eq!(clock(65_999), "1:05");
    }
}

//! What is around the views and shared by them: the tabs on top, the buttons for the help and the
//! settings at the top right, filled buttons, and under a list what is playing.
//!
//! ```text
//! wide    cover  title                   prev play next
//!         cover  artist          time  progress  time
//! narrow  title · artist    time         prev play next
//! ```

use super::menu::after;
use super::{
    accent,
    player::{allowed, clock, disallows, quality, repeats},
    seek::Bar,
    volume::Slider,
    Mode, Spotify, View,
};
use crate::{
    api::{Playback, Source},
    cover::{self, Cover},
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Span, Style,
};

pub(super) const TAB_ROW: u16 = 1;
/// Below this width, tabs have shorter names and the bar under a list is one row.
pub(super) const NARROW: u16 = 60;
/// A shorter pane has no bar under its lists.
/// From this height, a wide pane's bar has all its lines.
const BAR_FROM_HEIGHT: u16 = 14;
/// With fewer lines than this, there is no bar at all.
const BAR_AT_ALL: u16 = 8;
/// The buttons for the help and the settings, the roomy ones first: two labels, the columns between
/// them and the ones left after them. The glyphs have room around them, should one show wide.
type Corner = (&'static str, &'static str, u16, u16);
const ICONS: [Corner; 2] = [(" ? ", " ⚙ ", 0, 0), ("?", "⚙", 1, 1)];
/// In words, where special glyphs are off.
const WORDS: [Corner; 2] = [(" help ", " settings ", 0, 0), ("?", ",", 1, 1)];
const CREDIT: &str = "Content from Spotify";
/// Where the title and artist of the wide bar start.
pub(super) const BAR_TEXT: u16 = 3 + cover::TINY + 1;
/// The columns that the title and artist of the bar keep at least, where there is a choice.
const BAR_NAMES: u16 = 12;
/// The words at the right of the bar, each with the player's key that does the same.
const EXTRAS: [(&str, &str); 3] = [("lyrics", "l"), ("queue", "q"), ("devices", "d")];
/// What shows at the right, the fullest first: which of the words, then the cells of the volume.
/// The number always follows them, as a small step doesn't show on the bar.
const RIGHT: [(&[usize], u16); 9] = [
    (&[0, 1, 2], 10),
    (&[0, 1, 2], 8),
    (&[0, 1, 2], 5),
    (&[1, 2], 8),
    (&[1, 2], 5),
    (&[1], 5),
    (&[], 10),
    (&[], 5),
    (&[], 0),
];
/// Each tab: its name, its name in a narrow pane, and the player's key that does the same. The
/// player itself has none.
const TABS: [(&str, &str, &str); 5] = [
    (" Now ", " Now ", ""),
    (" Search ", " Find ", "/"),
    (" Library ", " Lib ", "b"),
    (" Queue ", " Queue ", "q"),
    (" History ", " Hist ", "h"),
];

/// Black or white, whichever reads better on `color`. One of them always reads well.
fn readable_on(color: &str) -> &'static str {
    let light = |at: usize| {
        let pair = color.get(at..at + 2).unwrap_or_default();
        let value = f32::from(u8::from_str_radix(pair, 16).unwrap_or_default()) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let lightness = 0.0722_f32.mul_add(light(5), 0.2126_f32.mul_add(light(1), 0.7152 * light(3)));
    if lightness > 0.179 {
        "#000000"
    } else {
        "#ffffff"
    }
}

/// Whether the bar has one line only, for lack of width or height.
pub(super) const fn slim((pane, height): (u16, u16)) -> bool {
    pane < NARROW || height < BAR_FROM_HEIGHT
}

/// A block in the accent color. Both colors are set, so that it reads on any theme.
pub(super) fn accent_fill() -> Style {
    let now = accent();
    Style::plain().fg(readable_on(&now)).bg(now)
}

/// A block that doesn't stand out.
pub(super) fn quiet_fill() -> Style {
    Style::plain().fg("#ffffff").bg("#4a4d55")
}

/// Which of the buttons is at `column`.
pub(super) fn clicked<T: Copy>(row: &[(u16, &str, T)], column: u16) -> Option<T> {
    row.iter()
        .find(|(x, label, _)| {
            (usize::from(*x)..usize::from(*x) + width(label)).contains(&usize::from(column))
        })
        .map(|&(_, _, what)| what)
}

/// Previous, play or pause, and next from column `x`, each with the command that it runs.
pub(super) fn transport(
    x: u16,
    playing: bool,
    compact: bool,
) -> [(u16, &'static str, &'static str); 3] {
    let words = crate::settings::get().labels;
    let (previous, middle, next) = match (compact, playing) {
        (false, true) if words => (" prev ", "pause ", " next "),
        (false, false) if words => (" prev ", " play ", " next "),
        (true, true) if words => ("prev", "stop", "next"),
        (true, false) if words => ("prev", "play", "next"),
        (false, true) => ("  ◂◂  ", "  ▮▮  ", "  ▸▸  "),
        (false, false) => ("  ◂◂  ", "  ▸   ", "  ▸▸  "),
        (true, true) => (" ◂◂ ", " ▮▮ ", " ▸▸ "),
        (true, false) => (" ◂◂ ", " ▸  ", " ▸▸ "),
    };
    let step = if compact { 5 } else { 7 };
    let command = if playing { "pause" } else { "play" };
    [
        (x, previous, "previous"),
        (x + step, middle, command),
        (x + 2 * step, next, "next"),
    ]
}

/// Draws the buttons of `transport` that are allowed.
pub(super) fn draw_transport(
    frame: &mut Frame,
    indent: u16,
    y: u16,
    buttons: [(u16, &str, &str); 3],
    playback: &Playback,
) {
    for (x, label, command) in buttons {
        if allowed(playback, command) {
            let main = command == "play" || command == "pause";
            let style = if main { accent_fill() } else { quiet_fill() };
            frame.print_styled(indent + x, y, label, style);
        }
    }
}

/// A bar of `length` cells, at least one, with its knob where `at` is in `of`.
pub(super) fn bar_spans(at: u64, of: u64, length: u16) -> [Span; 2] {
    let length = usize::from(length);
    let knob = at.min(of) * (length as u64 - 1) / of.max(1);
    let knob = usize::try_from(knob).unwrap_or(0);
    [
        Span::styled("━".repeat(knob) + "●", Style::plain().fg(accent())),
        Span::styled("─".repeat(length - 1 - knob), Style::plain().dim()),
    ]
}

/// The time so far, a bar of `length` cells with a knob, and the whole time.
/// With `remaining`, what is left of it takes the place of the whole time.
pub(super) fn progress_spans(
    progress_ms: u64,
    duration_ms: u64,
    length: u16,
    remaining: bool,
) -> Vec<Span> {
    let dim = Style::plain().dim();
    let end = clock(duration_ms);
    // As wide as the whole time, so that the bar stays where it is.
    let so_far = format!("{:>1$} ", clock(progress_ms), end.len());
    let mut spans = vec![Span::styled(so_far, dim.clone())];
    if length > 0 {
        spans.extend(bar_spans(progress_ms, duration_ms, length));
    }
    let end = if remaining {
        format!("-{}", clock(duration_ms.saturating_sub(progress_ms)))
    } else {
        end
    };
    spans.push(Span::styled(format!(" {end}"), dim));
    spans
}

/// Prints `text` from `x`, cut off before column `end`.
pub(super) fn print_to(frame: &mut Frame, (x, y): (u16, u16), end: u16, text: &str, style: Style) {
    let room = usize::from(end.saturating_sub(x));
    frame.print_styled(x, y, truncate(text, room), style);
}

/// The buttons at the top right of a pane this wide, each with its column, label and key. The same
/// on every screen, so they go by what clears the tabs.
pub(super) fn corner(pane: u16) -> Vec<(u16, &'static str, &'static str)> {
    let cells = |label: &str| u16::try_from(width(label)).unwrap_or(0);
    let forms = if crate::settings::get().plain {
        WORDS
    } else {
        ICONS
    };
    forms
        .into_iter()
        .find_map(|(help, settings, between, after)| {
            let last = (pane + 1).checked_sub(cells(settings) + after)?;
            let first = last.checked_sub(cells(help) + between)?;
            (first >= after_tabs(pane)).then(|| vec![(first, help, "?"), (last, settings, ",")])
        })
        .unwrap_or_default()
}

/// The first column after the tabs and a gap.
fn after_tabs(pane: u16) -> u16 {
    let end = |(x, label, _): (u16, &str, &str)| x + u16::try_from(width(label)).unwrap_or(0);
    tabs(pane).last().map_or(1, end) + 1
}

/// Where the row of the tabs says where all this comes from, if it has room: before the buttons.
fn credit_column(pane: u16) -> Option<u16> {
    let right = corner(pane).first().map_or(pane, |button| button.0);
    let x = right.checked_sub(u16::try_from(width(CREDIT)).unwrap_or(0) + 1)?;
    (x >= after_tabs(pane)).then_some(x)
}

/// Whether the row of the tabs has room to say where all this comes from.
pub(super) fn credits_on_tabs(pane: u16) -> bool {
    credit_column(pane).is_some()
}

/// The tabs that fit whole, each with its column and key.
fn tabs(pane: u16) -> impl Iterator<Item = (u16, &'static str, &'static str)> {
    let mut x = 3;
    TABS.iter().map_while(move |&(name, short, key)| {
        let label = if pane < NARROW { short } else { name };
        // Without the space around them, all of them fit in a very narrow pane.
        let label = if pane < 41 { label.trim() } else { label };
        let at = x;
        // No label is near the limits of `u16`.
        x += u16::try_from(width(label)).unwrap_or(0) + 1;
        (x <= pane).then_some((at, label, key))
    })
}

impl Spotify {
    /// The tab that the view came from, by its key.
    fn current_tab(&self) -> &'static str {
        if self.screen.view != View::List {
            return "";
        }
        match self.screen.trail.first() {
            None | Some(Source::Search { .. }) => "/",
            Some(Source::Library) => "b",
            Some(Source::Queue) => "q",
            Some(Source::Recent) => "h",
            Some(_) => "",
        }
    }

    pub(super) fn draw_tabs(&self, frame: &mut Frame) {
        let current = self.current_tab();
        for (x, label, key) in tabs(frame.width) {
            let style = if key == current {
                accent_fill()
            } else {
                Style::plain().dim()
            };
            frame.print_styled(x, TAB_ROW, label, style);
        }
        for (x, label, _) in corner(frame.width) {
            frame.print_styled(x, TAB_ROW, label, Style::plain().fg(accent()));
        }
        if let Some(x) = credit_column(frame.width) {
            frame.print_styled(x, TAB_ROW, CREDIT, Style::plain().dim());
        }
    }

    /// Whether the first row has the tabs, rather than the header of a page.
    fn has_tabs(&self) -> bool {
        let screen = &self.screen;
        let edits = screen.view == View::List && matches!(screen.mode, Mode::Edit(_));
        let tabbed = matches!(screen.view, View::Player | View::List);
        !screen.help && screen.menu.is_none() && tabbed && !edits && !self.is_page()
    }

    /// The buttons at the top right of every screen. `false` if the click was on neither.
    pub(super) fn click_corner(&mut self, event: &MouseEvent) -> bool {
        if event.kind != MouseKind::Down || event.y != TAB_ROW {
            return false;
        }
        match clicked(&corner(self.body().0), event.x) {
            Some("?") => {
                self.screen.help = !self.screen.help;
                self.screen.help_top = 0;
            }
            Some(_) => {
                self.screen.help = false;
                self.screen.menu = None;
                self.open_settings();
            }
            None => return false,
        }
        true
    }

    /// Goes where the tab under the click says. `false` if the click was not on the tabs' row.
    pub(super) fn click_tabs(&mut self, event: &MouseEvent) -> bool {
        if !self.has_tabs() || event.kind != MouseKind::Down || event.y != TAB_ROW {
            return false;
        }
        let pane = self.body().0;
        match clicked(&tabs(pane).collect::<Vec<_>>(), event.x) {
            Some("") if self.screen.view != View::Player => {
                self.screen.trail.clear();
                self.show(View::Player);
            }
            Some("") | None => {}
            Some(key) => self.player_key(key),
        }
        true
    }

    /// How many rows the bar takes at the bottom, with the empty one that is left below.
    pub(super) fn bar_rows(&self, size: (u16, u16)) -> u16 {
        let Some(playback) = &self.report.playback else {
            return 0;
        };
        if size.1 < BAR_AT_ALL {
            0
        } else if slim(size) {
            2
        } else {
            3 + u16::from(quality(playback).is_some())
        }
    }

    /// The address of the small cover in the bar, where it has room for one.
    pub(super) fn bar_thumb(&self) -> Option<&str> {
        let wide = !slim(self.size) && self.bar_rows(self.size) > 0;
        let playback = self.report.playback.as_ref().filter(|_| wide)?;
        Some(playback.thumb.as_str()).filter(|url| !url.is_empty())
    }

    /// Previous, play or pause, and next, on the first row of the bar: in the middle of a wide
    /// pane, and at the right of a narrow one.
    fn bar_buttons(&self, pane: u16) -> [(u16, &'static str, &'static str); 3] {
        let x = if pane < NARROW {
            pane.saturating_sub(15)
        } else {
            pane.saturating_sub(14) / 2
        };
        transport(x, self.playing(), true)
    }

    /// Shuffle and repeat, on both sides of those, where the title keeps room. Each with its
    /// column, label, key and whether it is on.
    fn bar_modes(&self, size: (u16, u16)) -> Vec<(u16, &'static str, &'static str, bool)> {
        let pane = size.0;
        let playback = self.report.playback.as_ref();
        let Some(playback) = playback.filter(|_| !slim(size)) else {
            return Vec::new();
        };
        let settings = crate::settings::get();
        let words = settings.labels || settings.plain;
        let shuffle = if words { "shuf" } else { " ⇄ " };
        let repeat = match (playback.repeat.as_str(), words) {
            ("track", true) => "rep1",
            (_, true) => "rep ",
            ("track", false) => " ↻1",
            (_, false) => " ↻ ",
        };
        let middle = self.bar_buttons(pane)[0].0;
        let before = u16::try_from(width(shuffle)).unwrap_or(0) + 1;
        let Some(left) = middle.checked_sub(before) else {
            return Vec::new();
        };
        if left < BAR_TEXT + BAR_NAMES + 2 {
            return Vec::new();
        }
        let on = playback.repeat == "context" || playback.repeat == "track";
        let mut modes = Vec::with_capacity(2);
        if !disallows(playback, "toggling_shuffle") {
            modes.push((left, shuffle, "s", playback.shuffle));
        }
        if repeats(playback) {
            modes.push((middle + 15, repeat, "x", on));
        }
        modes
    }

    /// Where the progress bar under a list is, which only the wide one has: in the middle, under
    /// the buttons, between its two times.
    pub(super) fn now_bar_progress(&self, (pane, height): (u16, u16)) -> Option<Bar> {
        let rows = self.bar_rows((pane, height));
        let playback = self.report.playback.as_ref()?;
        if rows == 0 || slim((pane, height)) {
            return None;
        }
        let time = u16::try_from(width(&clock(playback.duration_ms))).unwrap_or(0);
        let around = 2 * (BAR_TEXT + BAR_NAMES + 1) + 2 * time + 2;
        let cells = (pane / 4).min(30).min(pane.saturating_sub(around)).max(5);
        Some(Bar {
            x: pane.saturating_sub(2 * time + cells + 2) / 2 + time + 1,
            y: height - rows + 2,
            cells,
        })
    }

    /// The words and the volume at the right of the second row, as many as fit beside the bar.
    fn bar_right(
        &self,
        size: (u16, u16),
    ) -> (Vec<(u16, &'static str, &'static str)>, Option<Slider>) {
        let Some(bar) = self.now_bar_progress(size) else {
            return (Vec::new(), None);
        };
        let playback = self.report.playback.as_ref();
        let time = playback.map_or(0, |now| width(&clock(now.duration_ms)));
        let from = bar.x + bar.cells + 1 + u16::try_from(time).unwrap_or(0) + 2;
        let edge = size.0.saturating_sub(1);
        let volume = playback.and_then(|now| now.volume);
        for (words, cells) in RIGHT {
            let mut slider = volume.map(|volume| Slider {
                x: 0,
                y: bar.y,
                cells,
                volume,
                buttons: true,
            });
            let named = words.iter().map(|&at| EXTRAS[at]);
            let mut all: u16 = named
                .clone()
                .map(|(name, _)| u16::try_from(name.len()).unwrap_or(0) + 2)
                .sum();
            all += slider.map_or(0, |slider| slider.width() + 2);
            // No gap after the last.
            let Some(mut x) = edge
                .checked_sub(all.saturating_sub(2))
                .filter(|&x| x >= from)
            else {
                continue;
            };
            let words = named
                .map(|(name, key)| {
                    let at = x;
                    x += u16::try_from(name.len()).unwrap_or(0) + 2;
                    (at, name, key)
                })
                .collect();
            if let Some(slider) = &mut slider {
                slider.x = x;
            }
            return (words, slider);
        }
        (Vec::new(), None)
    }

    /// The volume slider of the bar.
    pub(super) fn bar_slider(&self, size: (u16, u16)) -> Option<Slider> {
        self.bar_right(size).1
    }

    /// Where the title and the artist of the bar must end.
    fn bar_text_end(&self, size: (u16, u16), line: u16) -> u16 {
        let pane = size.0;
        if line == 0 {
            let first = self.bar_modes(size).first().map(|mode| mode.0);
            first
                .unwrap_or_else(|| self.bar_buttons(pane)[0].0)
                .saturating_sub(2)
        } else {
            let bar = self.now_bar_progress(size);
            let playback = self.report.playback.as_ref();
            let time = playback.map_or(0, |now| width(&clock(now.duration_ms)));
            let time = u16::try_from(time).unwrap_or(0);
            bar.map_or(pane, |bar| bar.x.saturating_sub(time + 3))
        }
    }

    /// The heart and the menu's button in the bar, after the title, or after the artist on the one
    /// line of a narrow pane.
    fn bar_marks(&self, size: (u16, u16)) -> Vec<(u16, &'static str, &'static str)> {
        let pane = size.0;
        let Some(playback) = &self.report.playback else {
            return Vec::new();
        };
        if !slim(size) {
            let end = self.bar_text_end(size, 0);
            return after(BAR_TEXT, &playback.title, end, self.liked());
        }
        let text = format!("{} · {}", playback.title, playback.artist);
        // Before the time so far, where there is room for one.
        let time = if pane >= super::columns::NARROW {
            width(&clock(playback.duration_ms)) + 1
        } else {
            0
        };
        let time = u16::try_from(time).unwrap_or(0);
        let end = self.bar_buttons(pane)[0].0.saturating_sub(time + 1);
        after(3, &text, end, self.liked())
    }

    /// Draws what is playing, above the last line of a list.
    pub(super) fn draw_now_bar(&self, frame: &mut Frame) {
        let rows = self.bar_rows((frame.width, frame.height));
        let Some(playback) = self.report.playback.as_ref().filter(|_| rows > 0) else {
            return;
        };
        let dim = Style::plain().dim();
        let bold = Style::plain().bold();
        let y = frame.height - rows + 1;
        let buttons = self.bar_buttons(frame.width);
        let start = buttons[0].0;
        draw_transport(frame, 0, y, buttons, playback);
        let progress = self.shown_progress();
        let accented = Style::plain().fg(accent());
        let size = (frame.width, frame.height);
        let marks = self.bar_marks(size);
        for &(x, label, _) in &marks {
            frame.print_styled(x, y, label, accented.clone());
        }
        let before = marks.first().map(|mark| mark.0 - 1);
        if slim((frame.width, frame.height)) {
            let mut end = start - 1;
            if frame.width >= super::columns::NARROW {
                let time = clock(progress);
                end = end.saturating_sub(u16::try_from(width(&time)).unwrap_or(0));
                print_to(frame, (end, y), start, &time, dim);
                end -= 1;
            }
            let text = format!("{} · {}", playback.title, playback.artist);
            print_to(frame, (3, y), before.unwrap_or(end).min(end), &text, bold);
            return;
        }
        let end = before.unwrap_or_else(|| self.bar_text_end(size, 0));
        print_to(frame, (BAR_TEXT, y), end, &playback.title, bold);
        for (x, label, _, on) in self.bar_modes(size) {
            let style = if on { accented.clone() } else { dim.clone() };
            frame.print_styled(x, y, label, style);
        }
        let end = self.bar_text_end(size, 1);
        print_to(frame, (BAR_TEXT, y + 1), end, &playback.artist, dim.clone());
        if let Some(bar) = self.now_bar_progress((frame.width, frame.height)) {
            // The time so far goes before the bar.
            let time = width(&clock(playback.duration_ms));
            let from = bar.x.saturating_sub(u16::try_from(time).unwrap_or(0) + 1);
            let left = self.screen.remaining;
            let spans = progress_spans(progress, playback.duration_ms, bar.cells, left);
            frame.print(from, bar.y, spans);
        }
        let (words, slider) = self.bar_right((frame.width, frame.height));
        for (x, name, _) in words {
            frame.print_styled(x, y + 1, name, dim.clone());
        }
        if let Some(slider) = slider {
            slider.draw(frame);
        }
        if let Some(quality) = quality(playback) {
            print_to(
                frame,
                (BAR_TEXT, y + 2),
                frame.width - 1,
                &quality,
                accented,
            );
        }
        let thumb = &playback.thumb;
        let drawn = !thumb.is_empty()
            && self
                .thumbs()
                .draw(frame, 3, y, thumb, self.marks_pictures());
        // Until then, the big cover made small.
        if !drawn && !playback.image.is_empty() {
            let cover = Cover::load();
            if cover.url == playback.image {
                cover.draw_tiny(frame, 3, y);
            }
        }
    }

    /// Takes a click on the bar, or below it. `false` if it was above.
    pub(super) fn click_now_bar(&mut self, event: &MouseEvent) -> bool {
        let top = self.footer_top();
        if self.bar_rows(self.size) == 0 || event.y < top {
            return false;
        }
        if event.kind != MouseKind::Down {
            return true;
        }
        // What it opens takes the place of what lies over the view.
        self.screen.help = false;
        self.screen.menu = None;
        let pane = self.size.0;
        let narrow = slim(self.size);
        let line = (event.y < self.size.1).then(|| event.y - top);
        let at = |x: u16, label: &str| {
            (usize::from(x)..usize::from(x) + width(label)).contains(&usize::from(event.x))
        };
        // The cover, in a pane that has one.
        if !narrow && line.is_some_and(|line| line < 2) && (3..7).contains(&event.x) {
            self.playing_menu(true);
            return true;
        }
        if line == Some(0) {
            if let Some(key) = clicked(&self.bar_marks(self.size), event.x) {
                self.player_key(key);
                return true;
            }
            if let Some(command) = clicked(&self.bar_buttons(pane), event.x) {
                self.command(command);
                return true;
            }
            let mode = self
                .bar_modes(self.size)
                .into_iter()
                .find(|mode| at(mode.0, mode.1));
            if let Some(key) = mode.map(|mode| mode.2) {
                self.player_key(key);
                return true;
            }
        }
        if line == Some(1) {
            let words = self.bar_right(self.size).0;
            if let Some(&(.., key)) = words.iter().find(|word| at(word.0, word.1)) {
                self.player_key(key);
                return true;
            }
        }
        // Names are only where they show.
        if !narrow && line.is_some_and(|line| event.x >= self.bar_text_end(self.size, line)) {
            return true;
        }
        self.click_bar_names(event.x, event.y);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ACCENT;
    use crate::{
        api::Found, soloist::Player, state::Listing, state::Report, testing,
        thumbs::tests as thumbs,
    };
    use rexkit_block::{DrawOp, RexBlock};

    const SIZES: [u16; 5] = [100, 80, 60, 44, 30];

    fn song() -> Playback {
        Playback {
            title: "A Fairly Long Song Title (Remastered)".to_owned(),
            artist: "Artist, Another Artist".to_owned(),
            album: "An Album With A Long Name".to_owned(),
            year: Some(1997),
            playing: true,
            progress_ms: 61_000,
            duration_ms: 215_000,
            device: "Speaker".to_owned(),
            uri: "spotify:track:1".to_owned(),
            image: "url".to_owned(),
            volume: Some(60),
            shuffle: true,
            repeat: "track".to_owned(),
            ..Playback::default()
        }
    }

    /// A pane that shows this song, without the time moving on, and its cover.
    fn playing() -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(song()),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        let cover = serde_json::json!({ "url": "url", "pixels": "A".repeat(32 * 32 * 4) });
        assert!(crate::store::write(&crate::store::path("cover.json"), &cover).is_ok());
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane
    }

    /// A list opened with `key`, with rows of which the second is playing.
    fn listed(key: &str) -> Spotify {
        let mut pane = playing();
        pane.on_key(testing::key(key));
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..40)
                .map(|i| Found {
                    kind: "song".to_owned(),
                    name: format!("Track {i}"),
                    uri: format!("spotify:track:{i}"),
                    ..Found::default()
                })
                .collect();
        });
        pane
    }

    fn frame(pane: &Spotify, columns: u16, height: u16) -> Frame {
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        frame
    }

    fn text(op: &DrawOp) -> String {
        op.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// The pane as a terminal shows it.
    fn dump(frame: &Frame) -> String {
        let mut cells = vec![vec![' '; usize::from(frame.width)]; usize::from(frame.height)];
        for op in &frame.ops {
            let row = &mut cells[usize::from(op.y - 1)];
            for (cell, c) in row
                .iter_mut()
                .skip(usize::from(op.x - 1))
                .zip(text(op).chars())
            {
                *cell = c;
            }
        }
        let rows: Vec<String> = cells.iter().map(|row| row.iter().collect()).collect();
        rows.join("\n")
    }

    /// Nothing is drawn over something else, or past the edge.
    fn assert_fits(frame: &Frame) {
        let mut taken = std::collections::BTreeSet::new();
        for op in &frame.ops {
            let cells = u16::try_from(width(&text(op))).unwrap_or(u16::MAX);
            let end = op.x.saturating_add(cells);
            let size = format!("{}x{}\n{}", frame.width, frame.height, dump(frame));
            assert!(end <= frame.width + 1, "{:?} at {size}", text(op));
            for x in op.x..end {
                assert!(taken.insert((x, op.y)), "{:?} at {size}", text(op));
            }
        }
    }

    #[test]
    fn nothing_overlaps_or_is_cut_at_any_size() {
        for key in ["w", "b"] {
            let mut pane = if key == "w" { playing() } else { listed(key) };
            for columns in SIZES {
                for height in [30, 22, 21, 20, 19, 15, 14, 13, 10] {
                    pane.on_resize(columns, height);
                    assert_fits(&frame(&pane, columns, height));
                    // Every button is drawn whole.
                    let drawn = frame(&pane, columns, height);
                    for op in &drawn.ops {
                        let label = text(op);
                        assert!(!label.contains('◂') || label.ends_with(' '), "{label}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_message_or_silence_covers_nothing_either() {
        let long = "Copy failed: https://open.spotify.com/track/4uLU6hMCjmi75M1A2tKUQC";
        for (mut pane, note) in [
            (playing(), Some("Oops.")),
            (playing(), Some(long)),
            (testing::pane(), None),
        ] {
            pane.report.note = note.map(str::to_owned);
            pane.on_key(testing::key("z"));
            pane.report.note = note.map(str::to_owned);
            for columns in SIZES {
                for height in 6..=30 {
                    assert_fits(&frame(&pane, columns, height));
                }
            }
        }
    }

    #[test]
    fn prints_the_screens() {
        let player = dump(&frame(&playing(), 100, 30));
        let mut pane = listed("b");
        pane.on_resize(100, 30);
        let list = dump(&frame(&pane, 100, 30));
        println!("{player}\n{}\n{list}", "-".repeat(100));
        for says in [
            "Content from Spotify",
            "An Album With A Long Name · 1997",
            "repeat one",
        ] {
            assert!(player.contains(says), "{says}");
        }
        assert!(list.contains("▸ ░░░░ Track 1") && list.contains("1:01 "));
    }

    #[test]
    fn the_tab_that_the_list_came_from_is_filled() {
        let current = |pane: &Spotify| {
            let drawn = frame(pane, 80, 24);
            let filled = drawn.ops.iter().filter(|op| op.y == TAB_ROW).find(|op| {
                let style = op.spans[0].style.as_ref();
                style.and_then(|style| style.bg.as_deref()) == Some(ACCENT)
            });
            filled.map(text).unwrap_or_default()
        };
        for (key, tab) in [
            ("w", " Now "),
            // Devices are no tab's screen.
            ("d", " ‹ back "),
            ("/", " Search "),
            ("b", " Library "),
            ("q", " Queue "),
        ] {
            let mut pane = playing();
            pane.on_key(testing::key(key));
            assert_eq!(current(&pane), tab, "{key}");
        }
        // An album opened from there is a page, with the way back in place of the tabs.
        let mut pane = listed("b");
        pane.open(Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "A".to_owned(),
        });
        assert_eq!(current(&pane), " ‹ back ");
    }

    #[test]
    fn clicked_tabs_do_what_their_keys_do() {
        for columns in SIZES {
            let mut pane = playing();
            pane.on_resize(columns, 24);
            for (x, label, key) in tabs(columns) {
                for column in [x, x + u16::try_from(width(label)).unwrap_or(0) - 1] {
                    pane.on_mouse(testing::mouse(MouseKind::Down, column, TAB_ROW));
                    assert_eq!(pane.current_tab(), key, "{columns} {label}");
                }
            }
            assert_eq!(tabs(columns).count(), 5);
            pane.on_mouse(testing::mouse(MouseKind::Down, 3, TAB_ROW));
            assert_eq!(pane.screen.view, View::Player);
        }
        assert_eq!(tabs(20).count(), 3);
        // Not on the lyrics or the form, which have none.
        let mut pane = playing();
        pane.on_key(testing::key("l"));
        assert!(!pane.click_tabs(&testing::mouse(MouseKind::Down, 10, TAB_ROW)));
    }

    #[test]
    fn the_bar_shows_under_a_list_when_there_is_room_and_music() {
        let pane = listed("b");
        assert_eq!(pane.bar_rows((100, 30)), 3);
        assert_eq!(pane.bar_rows((59, 30)), 2);
        assert_eq!(pane.bar_rows((100, 13)), 2);
        assert_eq!(pane.bar_rows((100, 7)), 0);
        for (columns, time) in [(100, true), (59, true), (44, true), (30, false)] {
            let text = dump(&frame(&pane, columns, 24));
            assert!(text.contains("A Fairly"), "{text}");
            assert_eq!(text.contains("1:01"), time, "{text}");
        }
        // The tiny cover only has room in the wide bar, and is never a real picture.
        assert!(dump(&frame(&pane, 80, 24)).contains("▀▀▀▀"));
        assert!(!dump(&frame(&pane, 50, 24)).contains('▀'));
        // A short pane has one line of it, and a tiny one none.
        assert!(dump(&frame(&pane, 80, 13)).contains("A Fairly"));
        assert!(!dump(&frame(&pane, 80, 7)).contains("A Fairly"));
        Report::default().save();
        assert_eq!(Spotify::load().bar_rows((100, 30)), 0);
    }

    #[test]
    fn the_bar_is_under_every_view_and_takes_its_clicks_there() {
        for (columns, height) in [(100, 30), (40, 30), (80, 10)] {
            for key in ["?", ",", "l", "g", "b", "h", "."] {
                crate::once::forget();
                let mut pane = playing();
                pane.on_resize(columns, height);
                pane.on_key(testing::key(key));
                let drawn = frame(&pane, columns, height);
                assert_fits(&drawn);
                let shown = dump(&drawn);
                let at = format!("{key} {columns}x{height}\n{shown}");
                assert!(!shown.contains("OPEN SPOTIFY"), "{at}");
                // The first line of the bar, with its buttons.
                let y = pane.body().1;
                let row = shown.lines().nth(usize::from(y - 1)).unwrap_or_default();
                assert!(row.contains("▸▸"), "{at}");
                // Nothing of the view is below it.
                let next = row.find("▸▸").map_or(0, |at| row[..at].chars().count());
                let before = testing::started().len();
                let x = u16::try_from(next + 1).unwrap_or(0);
                pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
                let started = testing::started().split_off(before);
                assert!(started.iter().any(|words| words == &["next"]), "{at}");
                assert!(pane.screen.menu.is_none() && !pane.screen.help, "{at}");
            }
        }
    }

    #[test]
    fn help_and_settings_are_at_the_top_right_of_every_screen() {
        for plain in [false, true] {
            assert!(crate::settings::update(|settings| settings.plain = plain).is_ok());
            for columns in [100, 80, 60, 44, 30] {
                for key in ["w", "b", ",", "?", "."] {
                    crate::once::forget();
                    let mut pane = playing();
                    pane.on_resize(columns, 24);
                    pane.on_key(testing::key(key));
                    let at = format!("{plain} {columns} {key}");
                    let buttons = corner(columns);
                    assert_eq!(buttons.len(), 2, "{at}");
                    let drawn = frame(&pane, columns, 24);
                    assert_fits(&drawn);
                    for &(x, label, _) in &buttons {
                        let shows = |op: &DrawOp| op.y == 1 && op.x == x;
                        assert!(drawn.ops.iter().any(shows), "{at} {label}");
                    }
                    let helped = pane.screen.help;
                    let click = |x| testing::mouse(MouseKind::Down, x, TAB_ROW);
                    pane.on_mouse(click(buttons[0].0));
                    assert_eq!(pane.screen.help, !helped, "{at}");
                    let settings = buttons[1];
                    let end = settings.0 + u16::try_from(width(settings.1)).unwrap_or(0) - 1;
                    pane.on_mouse(click(end));
                    assert_eq!(pane.screen.view, View::Settings, "{at}");
                    assert!(!pane.screen.help && pane.screen.menu.is_none(), "{at}");
                }
            }
        }
        assert_eq!(corner(3), []);
        // Said on the row of the tabs where there is room, and else on the last line.
        assert!(credits_on_tabs(100) && !credits_on_tabs(60));
    }

    #[test]
    fn the_list_pages_above_the_bar() {
        let mut pane = listed("b");
        pane.on_resize(80, 24);
        // Lines 5 to 19 have songs of two lines, then an empty row and the bar.
        assert_eq!(pane.page(), 8);
        let text = dump(&frame(&pane, 80, 24));
        assert!(
            text.contains("Track 7") && !text.contains("Track 8"),
            "{text}"
        );
        pane.on_key(testing::key("Pagedown"));
        assert_eq!(pane.screen.list.selected, 8);
        // A click on the empty row or the bar chooses no song.
        let before = testing::started().len();
        for y in 21..24 {
            pane.on_mouse(testing::mouse(MouseKind::Down, 1, y));
        }
        assert_eq!(testing::started().len(), before);
    }

    /// The same list, with a small cover for each row and for what plays, the first ones kept.
    fn covered(kept: usize) -> Spotify {
        let mut pane = listed("b");
        Listing::update(|listing| {
            for (number, row) in listing.rows.iter_mut().enumerate() {
                row.image = thumbs::url(number);
                row.by = "Some Band".to_owned();
                row.album = "Some Album".to_owned();
                row.year = Some(1999);
                row.duration_ms = 200_000;
            }
        });
        Report::update(|report| {
            if let Some(playback) = &mut report.playback {
                playback.thumb = thumbs::url(1);
            }
        });
        pane.report = Report::load();
        for number in 0..kept {
            thumbs::kept(&thumbs::url(number), true);
        }
        pane
    }

    fn asked() -> Vec<Vec<String>> {
        let started = testing::started().into_iter();
        started.filter(|words| words[0] == "thumbs").collect()
    }

    #[test]
    fn asks_only_for_the_covers_on_screen_and_only_once() {
        let mut pane = covered(2);
        for _ in 0..3 {
            pane.on_resize(100, 30);
        }
        // Ten rows and the bar, of which the first two and the bar's are kept.
        let wanted: Vec<String> = (2..11).map(thumbs::url).collect();
        assert_eq!(asked().len(), 1);
        assert_eq!(asked()[0][1..], wanted);
        // Scrolling asks for the new rows only.
        pane.on_key(testing::key("Pagedown"));
        pane.on_key(testing::key("Down"));
        pane.on_resize(100, 30);
        assert_eq!(asked()[1][1..], [thumbs::url(11), thumbs::url(12)]);
        // Another list asks again for what failed.
        Listing::update(|listing| listing.generation += 1);
        pane.on_resize(100, 30);
        assert_eq!(asked().len(), 3);
        // A narrow pane shows none, and help covers them.
        pane.on_resize(50, 30);
        pane.on_key(testing::key("?"));
        pane.on_resize(100, 30);
        assert_eq!(asked().len(), 3);
    }

    #[test]
    fn a_short_wide_pane_only_wants_the_cover_of_the_bar() {
        let mut pane = covered(0);
        pane.on_resize(80, 15);
        assert_eq!(pane.page(), 7);
        assert_eq!(asked()[0][1..], [thumbs::url(1)]);
    }

    #[test]
    fn asks_for_the_covers_of_up_next() {
        let mut pane = playing();
        let rows = (0..5)
            .map(|number| Found {
                kind: "song".to_owned(),
                image: thumbs::url(number),
                ..Found::default()
            })
            .collect();
        let after = "spotify:track:1".to_owned();
        crate::state::UpNext {
            after,
            rows,
            ..Default::default()
        }
        .save();
        pane.on_resize(100, 32);
        pane.on_resize(100, 32);
        assert_eq!(asked().len(), 1);
        // The song that plays is listed first, and has no cover here.
        assert_eq!(asked()[0].len(), 3);
        // One line each in a narrow pane.
        pane.on_resize(50, 30);
        assert_eq!(asked().len(), 1);
    }

    #[test]
    fn prints_a_list_with_covers() {
        let mut pane = covered(11);
        pane.shows_pictures = true;
        pane.on_resize(100, 30);
        let drawn = frame(&pane, 100, 30);
        let marks = drawn
            .ops
            .iter()
            .filter(|op| text(op).starts_with(crate::thumbs::MARKER));
        // Eleven rows and the bar.
        assert_eq!(marks.count(), 12);
        // Without pictures there are only the characters, and no mark shows.
        pane.shows_pictures = false;
        let drawn = frame(&pane, 100, 30);
        assert!(!drawn.ops.iter().any(|op| text(op).starts_with('\u{1}')));
        assert_fits(&drawn);
        let dumped = dump(&drawn);
        println!("{dumped}");
        assert!(dumped.contains("▀▀▀▀ Track 0"), "{dumped}");
        assert!(dumped.contains("Some Band · Some Album · 1999"), "{dumped}");
        assert!(!dumped.contains('░'), "{dumped}");
    }

    #[test]
    fn a_click_on_either_line_chooses_the_row() {
        for (y, chosen) in [(5, 0), (6, 0), (7, 1), (8, 1), (23, 9), (24, 9)] {
            crate::once::forget();
            let mut pane = covered(0);
            pane.on_resize(100, 30);
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, y));
            // A click plays the row.
            let played = testing::started().pop().unwrap_or_default();
            let uri = format!("spotify:track:{chosen}");
            assert_eq!(played.get(..2), Some(&["start".to_owned(), uri][..]), "{y}");
        }
        // The empty row above the bar is no song.
        let mut pane = covered(0);
        pane.on_resize(100, 31);
        let before = testing::started().len();
        pane.on_mouse(testing::mouse(MouseKind::Down, 4, 27));
        assert_eq!(testing::started().len(), before);
    }

    #[test]
    fn rows_of_two_lines_fit_and_select_both_lines() {
        let mut pane = covered(3);
        pane.shows_pictures = true;
        for columns in [100, 80, 60] {
            for height in 16..=34 {
                pane.on_resize(columns, height);
                let mut drawn = frame(&pane, columns, height);
                drawn.ops.retain(|op| !text(op).starts_with('\u{1}'));
                assert_fits(&drawn);
            }
        }
        pane.on_resize(100, 30);
        let filled: Vec<u16> = frame(&pane, 100, 30)
            .ops
            .iter()
            .filter(|op| op.x == 8 && op.y >= 5)
            .filter(|op| {
                let style = op.spans[0].style.as_ref();
                style.and_then(|style| style.bg.as_deref()) == Some(ACCENT)
            })
            .map(|op| op.y)
            .collect();
        assert_eq!(filled, [5, 6]);
    }

    #[test]
    fn the_buttons_of_the_bar_can_be_clicked() {
        for (columns, row) in [(100, 22), (44, 23)] {
            let mut pane = listed("b");
            pane.on_resize(columns, 24);
            let before = testing::started().len();
            for (x, _, _) in pane.bar_buttons(columns) {
                pane.on_mouse(testing::mouse(MouseKind::Down, x + 1, row));
            }
            let started = testing::started()[before..].to_vec();
            assert!(
                started.iter().any(|words| words == &["next"]),
                "{started:?}"
            );
            assert!(started.iter().any(|words| words == &["previous"]));
            assert!(!pane.playing());
            assert_eq!(pane.screen.view, View::List);
        }
    }
}

#[cfg(test)]
mod bar_tests {
    use super::*;
    use crate::{
        api::{Quality, Source},
        state::Report,
        testing,
    };
    use rexkit_block::{MouseKind, RexBlock};

    fn playing(columns: u16, quality: bool, duration_ms: u64) -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "A Very Long Song Title That Goes On And On (Remastered 2011)".to_owned(),
                artist: "An Artist With A Rather Long Name, And Another One".to_owned(),
                playing: true,
                uri: "spotify:track:t".to_owned(),
                duration_ms,
                progress_ms: 158_000,
                volume: Some(43),
                device: "Rex".to_owned(),
                quality: quality.then(|| Quality {
                    tier: "LOSSLESS".to_owned(),
                    bit_depth: Some(24),
                }),
                ..Playback::default()
            });
            report.saved = Some(("spotify:track:t".to_owned(), true));
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(columns, 30);
        pane.on_key(testing::key("b"));
        pane
    }

    /// The rows of the bar as they would show.
    fn bar(pane: &Spotify) -> Vec<String> {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let from = height - pane.bar_rows(pane.size) + 1;
        let mut rows = vec![vec![' '; usize::from(columns)]; usize::from(height - from)];
        for op in frame.ops.iter().filter(|op| (from..height).contains(&op.y)) {
            let letters = op.spans.iter().flat_map(|span| span.text.chars());
            for (x, c) in (usize::from(op.x)..).zip(letters) {
                let row = &mut rows[usize::from(op.y - from)];
                assert!(x < row.len(), "{columns}: past the edge at {}", op.y);
                // The cover is drawn on its own.
                let free = row[x] == ' ' || c == ' ' || op.x < BAR_TEXT;
                assert!(free, "{columns}: overlap at column {x} of {}", op.y - from);
                if c != ' ' {
                    row[x] = c;
                }
            }
        }
        rows.into_iter().map(String::from_iter).collect()
    }

    fn column(row: &str, part: &str) -> Option<u16> {
        let at = row.find(part)?;
        u16::try_from(row[..at].chars().count()).ok()
    }

    #[test]
    fn nothing_in_the_bar_overlaps_at_any_width() {
        for columns in 30..=200 {
            for duration in [198_000, 4_000_000] {
                for quality in [false, true] {
                    let pane = playing(columns, quality, duration);
                    let rows = bar(&pane);
                    let lines = if columns < 60 {
                        1
                    } else {
                        2 + usize::from(quality)
                    };
                    assert_eq!(rows.len(), lines, "{columns}");
                }
            }
        }
    }

    #[test]
    fn centres_the_buttons_over_the_bar_and_ends_the_right_side_at_the_edge() {
        for columns in [80, 100, 120, 160] {
            let pane = playing(columns, true, 434_000);
            let rows = bar(&pane);
            let play = column(&rows[0], "▮▮").unwrap_or(0);
            assert_eq!(play + 1, columns / 2, "{columns}: {}", rows[0]);
            let start = column(&rows[1], "2:38").unwrap_or(0);
            let end = column(&rows[1], "7:14").unwrap_or(0) + 4;
            assert!(
                (start + end).abs_diff(columns) <= 1,
                "{columns}: {}",
                rows[1]
            );
            let shown = rows[1].trim_end().chars().count();
            assert_eq!(shown, usize::from(columns) - 1, "{columns}: {}", rows[1]);
            assert!(rows[2].contains("lossless 24-bit"));
            assert!(rows[0].contains('♥') && rows[0].contains('⇄') && rows[0].contains('↻'));
        }
        // The right side goes first, then shuffle and repeat.
        let wide = bar(&playing(160, false, 434_000))[1].clone();
        for word in ["lyrics", "queue", "devices", "♪", "43%"] {
            assert!(wide.contains(word), "{wide}");
        }
        let medium = bar(&playing(100, false, 434_000))[1].clone();
        assert!(
            !medium.contains("lyrics") && medium.contains('♪'),
            "{medium}"
        );
        let small = bar(&playing(60, false, 434_000));
        assert!(
            !small[1].contains("devices") && !small[0].contains('⇄'),
            "{small:?}"
        );
    }

    #[test]
    fn every_part_of_the_bar_is_where_it_is_clicked() {
        for columns in [80, 120, 160] {
            let probe = playing(columns, false, 434_000);
            let rows = bar(&probe);
            let y = probe.size.1 - probe.bar_rows(probe.size) + 1;
            let click = |line: u16, part: &str| {
                let x = column(&rows[usize::from(line)], part)?;
                crate::once::forget();
                let mut pane = playing(columns, false, 434_000);
                while crate::state::Queue::pop().is_some() {}
                let before = testing::started().len();
                pane.on_mouse(testing::mouse(MouseKind::Down, x, y + line));
                let queued = crate::state::Queue::pop().map(|words| words[0].clone());
                let started = testing::started().split_off(before);
                let started = started.first().map(|words| words[0].clone());
                Some((pane, queued.or(started)))
            };
            let said = |line, part| click(line, part).and_then(|(_, said)| said);
            assert_eq!(said(0, "⇄").as_deref(), Some("shuffle"), "{columns}");
            assert_eq!(said(0, "↻").as_deref(), Some("repeat"), "{columns}");
            assert_eq!(said(0, "▮▮").as_deref(), Some("pause"), "{columns}");
            assert_eq!(said(0, "◂◂").as_deref(), Some("previous"), "{columns}");
            assert_eq!(said(0, "♥").as_deref(), Some("save"), "{columns}");
            if let Some((pane, _)) = click(1, "queue") {
                assert_eq!(pane.screen.trail, [Source::Queue], "{columns}");
            }
            if let Some((pane, _)) = click(1, "devices") {
                assert_eq!(pane.screen.trail, [Source::Devices], "{columns}");
            }
            if let Some((pane, _)) = click(1, "lyrics") {
                assert_eq!(pane.screen.view, View::Lyrics, "{columns}");
            }
            // The wheel and a press on the slider.
            let mut pane = playing(columns, false, 434_000);
            let slider = pane.bar_slider(pane.size);
            let (x, row, cells) = slider.map_or((0, 0, 0), |s| (s.x, s.y, s.cells));
            assert_eq!(row, y + 1);
            pane.on_mouse(testing::mouse(MouseKind::ScrollUp, x + 1, row));
            assert_eq!(
                pane.report.playback.as_ref().and_then(|now| now.volume),
                Some(48)
            );
            pane.on_mouse(testing::mouse(MouseKind::Down, x + 2 + cells - 1, row));
            assert_eq!(
                pane.report.playback.as_ref().and_then(|now| now.volume),
                Some(100)
            );
            // The end time shows what is left, and back.
            let end = pane.now_bar_progress(pane.size);
            let (x, row) = end.map_or((0, 0), |bar| (bar.x + bar.cells + 1, bar.y));
            pane.on_mouse(testing::mouse(MouseKind::Down, x, row));
            let shown = self::bar(&pane)[1].clone();
            assert!(shown.contains("-4:3") || shown.contains("-4:36"), "{shown}");
            pane.on_mouse(testing::mouse(MouseKind::Down, x, row));
            assert!(self::bar(&pane)[1].contains("7:14"));
            // And on the progress bar.
            let found = pane.now_bar_progress(pane.size);
            let (x, row) = found.map_or((0, 0), |found| (found.x, found.y));
            while crate::state::Queue::pop().is_some() {}
            pane.on_mouse(testing::mouse(MouseKind::Down, x, row));
            pane.on_mouse(testing::mouse(MouseKind::Up, x, row));
            let sought = crate::state::Queue::pop().map(|words| words[0].clone());
            assert_eq!(sought.as_deref(), Some("seek"), "{columns}");
        }
    }

    #[test]
    fn prints_the_bar() {
        for columns in [160, 100, 80, 60] {
            println!(
                "== {columns}\n{}",
                bar(&playing(columns, true, 434_000)).join("\n")
            );
        }
    }
}

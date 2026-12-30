//! Seeking with the mouse, on the player's progress bar and the one under a list. A press and a drag
//! only move what is shown. Letting go seeks, once. A press on the end time, after either bar, turns
//! it into the time left and back.

use super::{player::clock, Spotify, View};
use crate::store::now_ms;
use rexkit_block::{MouseEvent, MouseKind};
use serde::{Deserialize, Serialize};

/// A drag that hasn't been heard of for this long has lost its release.
const LOST_MS: u64 = 10_000;

/// Where the mouse has taken the knob, while its button is held.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Scrub {
    /// The song, so that the knob of the next one stays where it is.
    uri: String,
    /// Whether it is the bar at the bottom.
    #[serde(default)]
    foot: bool,
    to_ms: u64,
    at_ms: u64,
}

/// The cells of a progress bar.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bar {
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) cells: u16,
}

impl Bar {
    /// The place in a song of this length at `column`, or at the nearest end. Rounded up, so that
    /// the knob lands on that cell.
    fn at(self, column: u16, duration_ms: u64) -> u64 {
        let last = self.cells.saturating_sub(1).max(1);
        let cell = column.saturating_sub(self.x).min(last);
        (duration_ms * u64::from(cell)).div_ceil(u64::from(last))
    }
}

impl Spotify {
    fn scrubbed(&self) -> Option<&Scrub> {
        let fresh = |scrub: &&Scrub| scrub.uri == self.uri() && now_ms() < scrub.at_ms + LOST_MS;
        self.screen.scrub.as_ref().filter(fresh)
    }

    /// How far into the song the bar and its time show.
    pub(super) fn shown_progress(&self) -> u64 {
        self.scrubbed()
            .map_or_else(|| self.report.progress_ms(now_ms()), |scrub| scrub.to_ms)
    }

    /// The bar that can be seeked on: the one at the bottom with `foot`, else the player's.
    pub(super) fn seek_bar(&self, foot: bool) -> Option<Bar> {
        self.shown_bar(foot)
            .filter(|bar| bar.cells > 0 && self.can_seek())
    }

    /// The progress bar there, whether or not it may seek.
    fn shown_bar(&self, foot: bool) -> Option<Bar> {
        let covered = self.screen.help || self.screen.menu.is_some() || self.view_hidden();
        match self.screen.view {
            _ if foot => self.now_bar_progress(self.size),
            View::Player if !covered => self.player_bar(self.body()),
            _ => None,
        }
    }

    /// Whether `column` and `row` are on the time after the bar, with its sign.
    fn over_end_time(&self, foot: bool, (column, row): (u16, u16)) -> bool {
        let Some(playback) = &self.report.playback else {
            return false;
        };
        let cells = u16::try_from(clock(playback.duration_ms).len()).unwrap_or(0) + 1;
        self.shown_bar(foot).is_some_and(|bar| {
            let from = bar.x + bar.cells + 1;
            row == bar.y && (from..from + cells).contains(&column)
        })
    }

    /// Takes a press on the bar and what follows of that drag. `false` if the event is neither.
    pub(super) fn seek_mouse(&mut self, event: &MouseEvent) -> bool {
        if !matches!(
            event.kind,
            MouseKind::Down | MouseKind::Drag | MouseKind::Up
        ) {
            return false;
        }
        let held = self.scrubbed().map(|scrub| scrub.foot);
        // Any other press, or a release, ends a drag.
        self.screen.scrub = None;
        let Some(playback) = &self.report.playback else {
            return false;
        };
        let (duration, uri) = (playback.duration_ms, playback.uri.clone());
        let foot = held.unwrap_or_else(|| event.y >= self.footer_top());
        let held = held.is_some();
        if event.kind == MouseKind::Down && self.over_end_time(foot, (event.x, event.y)) {
            self.screen.remaining = !self.screen.remaining;
            return true;
        }
        let Some(bar) = self.seek_bar(foot) else {
            return false;
        };
        let to_ms = bar.at(event.x, duration);
        let on_bar = event.y == bar.y && (bar.x..bar.x + bar.cells).contains(&event.x);
        match event.kind {
            MouseKind::Down if on_bar => {}
            MouseKind::Drag if held => {}
            MouseKind::Up if held => {
                self.seek(to_ms);
                return true;
            }
            _ => return false,
        }
        let at_ms = now_ms();
        self.screen.scrub = Some(Scrub {
            uri,
            foot,
            to_ms,
            at_ms,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Playback,
        soloist::Player,
        state::{Queue, Report},
        testing,
    };
    use rexkit_block::{Frame, RexBlock};

    fn pane(view: &str, columns: u16) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                title: "Song".to_owned(),
                uri: "spotify:track:1".to_owned(),
                duration_ms: 200_000,
                progress_ms: 20_000,
                volume: Some(50),
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane.on_resize(columns, 24);
        pane.on_key(testing::key(view));
        testing::started();
        pane
    }

    fn mouse(pane: &mut Spotify, kind: MouseKind, x: u16, y: u16) {
        pane.on_mouse(testing::mouse(kind, x, y));
    }

    fn seeks() -> Vec<String> {
        std::iter::from_fn(Queue::pop)
            .filter(|words| words[0] == "seek")
            .map(|words| words.join(" "))
            .collect()
    }

    /// The row of the bar, as drawn.
    fn row(pane: &Spotify, y: u16) -> String {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        frame
            .ops
            .iter()
            .filter(|op| op.y == y)
            .flat_map(|op| op.spans.iter().map(|span| span.text.as_str()))
            .collect()
    }

    fn bar(pane: &Spotify) -> Bar {
        let bar = pane.seek_bar(pane.screen.view != View::Player);
        assert!(bar.is_some());
        bar.unwrap_or(Bar {
            x: 0,
            y: 0,
            cells: 0,
        })
    }

    #[test]
    fn a_drag_moves_the_knob_and_seeks_once_where_it_is_let_go() {
        for (view, columns) in [("w", 80), ("w", 40), ("b", 80), ("b", 60)] {
            let mut pane = pane(view, columns);
            let bar = bar(&pane);
            let end = bar.x + bar.cells - 1;
            // The knob is drawn where the bar is said to be.
            let drawn = row(&pane, bar.y);
            assert!(drawn.contains('●'), "{view} {columns}");
            mouse(&mut pane, MouseKind::Down, end, bar.y);
            assert!(row(&pane, bar.y).contains("━● 3:20"), "{view} {columns}");
            mouse(&mut pane, MouseKind::Drag, bar.x, bar.y - 2);
            assert!(row(&pane, bar.y).contains("0:00 ●"), "{view} {columns}");
            assert_eq!(seeks(), Vec::<String>::new());
            // Let go off the row and past the end.
            mouse(&mut pane, MouseKind::Up, end + 40, bar.y - 1);
            assert_eq!(seeks(), ["seek 199000"]);
            // A plain click.
            mouse(&mut pane, MouseKind::Down, bar.x, bar.y);
            mouse(&mut pane, MouseKind::Up, bar.x, bar.y);
            assert_eq!(seeks(), ["seek 0"]);
        }
    }

    #[test]
    fn only_a_drag_that_began_on_the_bar_seeks() {
        let mut pane = pane("w", 80);
        let bar = bar(&pane);
        for (x, y) in [(bar.x - 1, bar.y), (bar.x, bar.y - 1)] {
            mouse(&mut pane, MouseKind::Down, x, y);
            mouse(&mut pane, MouseKind::Drag, bar.x + 3, bar.y);
            mouse(&mut pane, MouseKind::Up, bar.x + 3, bar.y);
        }
        mouse(&mut pane, MouseKind::Up, bar.x + 3, bar.y);
        assert_eq!(seeks(), Vec::<String>::new());
        // A lost release: the next press, a key, another song and time each end the drag.
        let press = |pane: &mut Spotify| {
            mouse(pane, MouseKind::Down, bar.x + bar.cells - 1, bar.y);
            assert!(row(pane, bar.y).contains("━●"));
        };
        let over = |pane: &mut Spotify| {
            assert!(!row(pane, bar.y).contains("━● 3:20"));
            mouse(pane, MouseKind::Up, bar.x + 3, bar.y);
            assert_eq!(seeks(), Vec::<String>::new());
        };
        press(&mut pane);
        mouse(&mut pane, MouseKind::Down, 1, 1);
        over(&mut pane);
        press(&mut pane);
        pane.on_key(testing::key("v"));
        over(&mut pane);
        press(&mut pane);
        if let Some(scrub) = &mut pane.screen.scrub {
            scrub.at_ms -= LOST_MS;
        }
        over(&mut pane);
        press(&mut pane);
        if let Some(now) = &mut pane.report.playback {
            now.uri = "spotify:track:2".to_owned();
        }
        over(&mut pane);
        // The wheel doesn't end a drag.
        press(&mut pane);
        mouse(&mut pane, MouseKind::ScrollUp, 1, 1);
        assert!(row(&pane, bar.y).contains("━● 3:20"));
    }

    #[test]
    fn a_click_on_the_end_time_shows_what_is_left() {
        for (view, columns) in [("w", 80), ("w", 30), ("b", 80)] {
            let mut pane = pane(view, columns);
            if let Some(now) = &mut pane.report.playback {
                now.disallows = vec!["seeking".to_owned()];
            }
            let found = pane.shown_bar(view == "b");
            assert!(found.is_some(), "{view} {columns}");
            let (x, y) = found.map_or((0, 0), |bar| (bar.x + bar.cells + 1, bar.y));
            assert!(row(&pane, y).contains(" 3:20"), "{view} {columns}");
            mouse(&mut pane, MouseKind::Down, x, y);
            mouse(&mut pane, MouseKind::Up, x, y);
            assert!(row(&pane, y).contains("-3:00"), "{}", row(&pane, y));
            // On its last column, the sign's included.
            mouse(&mut pane, MouseKind::Down, x + 4, y);
            assert!(!row(&pane, y).contains("-3:00"), "{view} {columns}");
            mouse(&mut pane, MouseKind::Down, x + 5, y);
            assert!(!pane.screen.remaining);
            assert_eq!(seeks(), Vec::<String>::new());
            pane.report.playback = None;
            assert!(!pane.over_end_time(view == "b", (x, y)));
        }
    }

    #[test]
    fn what_may_not_seek_has_no_drag() {
        let mut pane = pane("w", 80);
        let bar = bar(&pane);
        if let Some(now) = &mut pane.report.playback {
            now.disallows = vec!["seeking".to_owned()];
        }
        mouse(&mut pane, MouseKind::Down, bar.x + 5, bar.y);
        mouse(&mut pane, MouseKind::Up, bar.x + 5, bar.y);
        assert_eq!(seeks(), Vec::<String>::new());
        pane.report.playback = None;
        mouse(&mut pane, MouseKind::Down, bar.x + 5, bar.y);
        assert!(pane.screen.scrub.is_none());
    }
}

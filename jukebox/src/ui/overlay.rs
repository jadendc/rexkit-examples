//! The lyrics over the views: whether they are open, and what they take of the keys and the mouse.
//! `layout` says where they go, and `lyrics` draws them.

use super::{nav::over_back_in, Mode, Spotify, View};
use rexkit_block::{KeyEvent, MouseEvent, MouseKind};

impl Spotify {
    pub(super) fn toggle_overlay(&mut self) {
        self.screen.lyrics_open = !self.screen.lyrics_open;
        self.screen.lyrics_top = 0;
        if self.screen.lyrics_open {
            self.want_lyrics();
        }
    }

    pub(super) const fn close_overlay(&mut self) {
        self.screen.lyrics_open = false;
    }

    /// Closes lyrics that take all, so that what was asked for doesn't open out of sight.
    pub(super) fn uncover(&mut self) {
        if self.view_hidden() {
            self.close_overlay();
        }
    }

    /// Whether the keys are being typed into a box.
    fn typing(&self) -> bool {
        self.screen.view == View::List && !matches!(self.screen.mode, Mode::Browse)
    }

    /// `l` opens and closes them on every screen. `true` if the key did.
    pub(super) fn lyrics_toggle_key(&mut self, event: &KeyEvent) -> bool {
        if event.key != "l" || event.ctrl || event.alt || self.typing() {
            return false;
        }
        // What lies over the view hides them, so it goes, and they show.
        if self.screen.help || self.screen.menu.is_some() {
            self.screen.help = false;
            self.screen.menu = None;
            self.close_overlay();
        }
        self.toggle_overlay();
        true
    }

    /// Moves words that have no times by `by` lines, or by pages of them.
    fn scroll_lyrics(&mut self, by: isize, pages: bool) {
        let area = self.areas_for(self.size).overlay;
        let Some(page) = area.and_then(|area| self.lyric_page(area)) else {
            return;
        };
        let top = self.lyric_top().min(page.last_top());
        let step = if pages { page.shown(top) } else { 1 };
        let by = by.saturating_mul(isize::try_from(step).unwrap_or(1));
        self.screen.lyrics_top = top.saturating_add_signed(by).min(page.last_top());
        let song = self.uri().to_owned();
        self.screen.lyrics_of = song;
    }

    /// `true` if the key was for the lyrics, or would act on a view that they hide.
    pub(super) fn overlay_key(&mut self, event: &KeyEvent) -> bool {
        if !self.screen.lyrics_open || self.typing() {
            return false;
        }
        if event.key == "Esc" {
            self.close_overlay();
            return true;
        }
        if !self.view_hidden() {
            return false;
        }
        match event.key.as_str() {
            "Space" | " " => self.toggle(),
            "Up" => self.scroll_lyrics(-1, false),
            "Down" => self.scroll_lyrics(1, false),
            "Pageup" => self.scroll_lyrics(-1, true),
            "Pagedown" => self.scroll_lyrics(1, true),
            // These open something, which closes the lyrics.
            "," | "g" | "w" | "?" => return false,
            _ => {}
        }
        true
    }

    /// `true` if the event is over the lyrics, so that no view gets it.
    pub(super) fn overlay_mouse(&mut self, event: &MouseEvent) -> bool {
        let area = self.areas_for(self.size).overlay;
        let Some(area) = area.filter(|area| area.contains(event.x, event.y)) else {
            return false;
        };
        match event.kind {
            MouseKind::ScrollUp => self.scroll_lyrics(-1, false),
            MouseKind::ScrollDown => self.scroll_lyrics(1, false),
            _ if over_back_in(event, (area.x, area.y)) => self.close_overlay(),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback, Source},
        settings::{self, LyricMode},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{widgets::width, Frame, MouseKind, RexBlock};

    fn pane(mode: LyricMode, size: (u16, u16)) -> Spotify {
        let mut pane = testing::pane();
        assert!(settings::update(|settings| settings.lyric_look.mode = mode).is_ok());
        Report {
            playback: Some(Playback {
                title: "A Fairly Long Song Title (Remastered)".to_owned(),
                artist: "Artist, Another Artist".to_owned(),
                album: "An Album With A Long Name".to_owned(),
                uri: "spotify:track:1".to_owned(),
                duration_ms: 215_000,
                volume: Some(60),
                ..Playback::default()
            }),
            fetched_at_ms: u64::MAX,
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.on_resize(size.0, size.1);
        pane
    }

    fn fill() {
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..40)
                .map(|at| Found {
                    kind: "song".to_owned(),
                    name: format!("A song with a very long name, number {at}"),
                    uri: format!("spotify:track:{at}"),
                    by: "Somebody with a long name too".to_owned(),
                    ..Found::default()
                })
                .collect();
        });
    }

    fn places(frame: &Frame) -> Vec<(u16, u16, String)> {
        let ops = frame.ops.iter();
        ops.map(|op| {
            let text = op.spans.iter().map(|span| span.text.as_str());
            (op.x, op.y, text.collect())
        })
        .collect()
    }

    /// The lyrics stay in their part, and everything else stays out of it.
    fn assert_keeps_out(pane: &Spotify) {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let Some(area) = pane.areas_for(pane.size).overlay else {
            panic!("no lyrics");
        };
        let mut theirs = Frame::new(columns, height);
        pane.draw_overlay(&mut theirs, area);
        let theirs = places(&theirs);
        let span = |x: u16, text: &str| {
            let cells = u16::try_from(width(text)).unwrap_or(u16::MAX);
            x..x.saturating_add(cells)
        };
        for (x, y, text) in &theirs {
            let inside = span(*x, text).all(|x| area.contains(x, *y));
            assert!(inside, "{text:?} at {x},{y} in {columns}x{height}");
        }
        for (x, y, text) in places(&frame) {
            if theirs.contains(&(x, y, text.clone())) {
                continue;
            }
            let over = span(x, &text).any(|x| area.contains(x, y));
            assert!(!over, "{text:?} at {x},{y} in {columns}x{height}");
        }
    }

    #[test]
    fn no_view_draws_under_the_lyrics() {
        for mode in [LyricMode::Side, LyricMode::Strip, LyricMode::Full] {
            for size in [(100, 30), (80, 24), (50, 16)] {
                let mut pane = pane(mode, size);
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open(Source::Liked);
                fill();
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open_settings();
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
                pane.open_info("spotify:track:1");
                pane.screen.lyrics_open = true;
                assert_keeps_out(&pane);
            }
        }
    }

    #[test]
    fn the_mouse_over_them_reaches_no_view() {
        let mut pane = pane(LyricMode::Side, (100, 30));
        pane.open(Source::Liked);
        fill();
        pane.toggle_overlay();
        assert_eq!(pane.body(), (66, pane.footer_top()));
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 90, 8));
        pane.on_mouse(testing::mouse(MouseKind::Down, 90, 9));
        assert_eq!(pane.screen.list.selected, 0);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 10, 8));
        // A turn of the wheel moves three rows.
        assert_eq!(pane.screen.list.selected, 3);
        // Help takes the whole width, and gives it back.
        pane.on_key(testing::key("?"));
        assert_eq!(pane.body().0, 100);
        pane.on_key(testing::key("Esc"));
        pane.on_key(testing::key("Esc"));
        assert!(!pane.screen.lyrics_open);
        assert_eq!(pane.screen.view, View::List);
    }

    #[test]
    fn what_they_hide_takes_no_keys_and_opening_something_closes_them() {
        let mut pane = pane(LyricMode::Full, (80, 24));
        pane.open(Source::Liked);
        fill();
        pane.toggle_overlay();
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Enter"));
        assert_eq!(pane.screen.list.selected, 0);
        pane.on_key(testing::key(","));
        assert_eq!(
            (pane.screen.view, pane.screen.lyrics_open),
            (View::Settings, false)
        );
    }

    #[test]
    fn l_opens_and_closes_them_on_every_screen() {
        let mut pane = pane(LyricMode::Side, (100, 30));
        fill();
        for keys in [&[][..], &["b"], &[","], &["g"]] {
            for key in keys {
                pane.on_key(testing::key(key));
            }
            for open in [true, false] {
                pane.on_key(testing::key("l"));
                assert_eq!(pane.screen.lyrics_open, open, "{keys:?}");
            }
            pane.on_key(testing::key("Esc"));
        }
        // What lies over the view goes, and they show, whether or not they were open under it.
        for key in ["?", ".", "?"] {
            pane.on_key(testing::key(key));
            pane.on_key(testing::key("l"));
            assert!(pane.screen.lyrics_open && !pane.screen.help, "{key}");
            assert!(pane.screen.menu.is_none());
        }
        // A box takes the letter.
        pane.on_key(testing::key("/"));
        pane.on_key(testing::key("l"));
        assert_eq!(pane.screen.input.text(), "l");
    }

    #[test]
    fn the_wheel_scrolls_words_without_times_and_nothing_else() {
        let mut pane = pane(LyricMode::Side, (100, 12));
        assert!(crate::lyrics::set_enabled(true).is_ok());
        let lyrics = crate::lyrics::Lyrics {
            uri: "spotify:track:1".to_owned(),
            lines: (0..30).map(|at| (None, format!("line {at}"))).collect(),
            problem: None,
        };
        let path = crate::store::path("lyrics.json");
        assert!(crate::store::write(&path, &lyrics).is_ok());
        pane.toggle_overlay();
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 90, 5));
        assert_eq!(pane.screen.lyrics_top, 1);
        assert!(!testing::screen_of(&pane, 100, 12).contains("line 0\n"));
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 90, 5));
        pane.on_mouse(testing::mouse(MouseKind::Up, 90, 5));
        assert_eq!((pane.screen.lyrics_top, pane.screen.lyrics_open), (0, true));
    }
}

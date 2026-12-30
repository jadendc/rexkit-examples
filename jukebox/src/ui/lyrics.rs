//! The words of the song that is playing.

use super::{accent, line, nav::draw_page_header, Spotify};
use crate::{
    lyrics,
    store::{self, now_ms},
};
use rexkit_block::{Frame, Style};

/// The first row of the words.
const WORDS_ROW: u16 = 4;
/// Time before looking up the same song again.
const RETRY_MS: u64 = 30_000;

/// How many lines of words fit.
fn rows(height: u16) -> usize {
    usize::from(height.saturating_sub(WORDS_ROW - 1)).max(1)
}

impl Spotify {
    /// Looks up the words of the song that is playing, if they aren't here yet.
    pub(super) fn want_lyrics(&mut self) {
        let Some(song) = &self.report.playback else {
            return;
        };
        if !lyrics::enabled() || self.lyrics().has(&song.uri) {
            return;
        }
        let stamp = store::path("lyrics-asked.json");
        let now = now_ms();
        let asked: Option<(String, u64)> = store::read(&stamp);
        if asked.is_some_and(|(uri, at)| uri == song.uri && now < at + RETRY_MS) {
            return;
        }
        if store::write(&stamp, &(song.uri.clone(), now)).is_ok() {
            self.start(&["lyrics-fetch"]);
        }
    }

    pub(super) fn draw_lyrics(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        if !lyrics::enabled() {
            draw_page_header(frame, "Lyrics are off.", "esc back");
            let why = [
                "They come from lrclib.net, which then learns what you play.",
                "Spotify's Developer Policy doesn't allow them: it may",
                "end your app's access. To turn them on anyway:",
            ];
            for (row, text) in (3..).zip(why) {
                line(frame, 3, row, text, dim.clone());
            }
            let how = "Press , for the settings.";
            line(frame, 3, 6, how, Style::plain().fg(accent()));
            return;
        }
        let Some(song) = &self.report.playback else {
            draw_page_header(frame, "Nothing is playing.", "esc back");
            return;
        };
        let title = format!("{} · {}", song.title, song.artist);
        draw_page_header(frame, &title, "esc back · lyrics from lrclib.net");
        let lyrics = self.lyrics();
        if lyrics.uri != song.uri {
            line(frame, 3, WORDS_ROW, "looking…", dim);
            return;
        }
        if lyrics.lines.is_empty() {
            let why = lyrics.problem.as_deref().unwrap_or("No lyrics found.");
            line(frame, 3, WORDS_ROW, why, dim);
            return;
        }

        let rows = rows(frame.height);
        let current = lyrics.current(self.report.progress_ms(now_ms()));
        // Timed lines follow the music. Others scroll with the arrows.
        let timed = lyrics.lines.iter().any(|(at, _)| at.is_some());
        let first = if timed {
            current.unwrap_or(0).saturating_sub(rows / 2)
        } else {
            self.screen.list.selected
        }
        .min(lyrics.lines.len().saturating_sub(rows));
        let shown = lyrics.lines.iter().enumerate().skip(first).take(rows);
        for (row, (index, (_, words))) in (WORDS_ROW..).zip(shown) {
            let style = if current == Some(index) {
                Style::plain().fg(accent()).bold()
            } else if timed {
                dim.clone()
            } else {
                Style::plain()
            };
            line(frame, 3, row, words, style);
        }
    }

    pub(super) fn lyrics_key(&mut self, key: &str) {
        let selected = self.screen.list.selected;
        match key {
            "Esc" | "l" => self.go_back(),
            "Up" => self.screen.list.selected = selected.saturating_sub(1),
            "Down" => {
                let last = self.lyrics().lines.len().saturating_sub(1);
                self.screen.list.selected = (selected + 1).min(last);
            }
            "Pageup" | "Pagedown" => {
                let page = rows(self.body().1);
                // The top line of the last page, so that paging back moves at once.
                let last = self.lyrics().lines.len().saturating_sub(page);
                let top = selected.min(last);
                self.screen.list.selected = if key == "Pageup" {
                    top.saturating_sub(page)
                } else {
                    (top + page).min(last)
                };
            }
            "Space" | " " => self.toggle(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::View;
    use super::*;
    use crate::settings::ACCENT;
    use crate::{api::Playback, lyrics::Lyrics, state::Report, testing};
    use rexkit_block::RexBlock;

    fn playing(uri: &str) {
        let playback = Playback {
            title: "Title".to_owned(),
            artist: "Artist".to_owned(),
            uri: uri.to_owned(),
            duration_ms: 100_000,
            ..Playback::default()
        };
        Report {
            playback: Some(playback),
            ..Report::default()
        }
        .save();
    }

    fn words(uri: &str, lines: &[(Option<u64>, &str)], problem: Option<&str>) {
        let lyrics = Lyrics {
            uri: uri.to_owned(),
            lines: lines.iter().map(|&(at, l)| (at, l.to_owned())).collect(),
            problem: problem.map(str::to_owned),
        };
        assert!(store::write(&store::path("lyrics.json"), &lyrics).is_ok());
    }

    /// A pane that shows the lyrics.
    fn open() -> Spotify {
        let mut pane = testing::pane();
        pane.on_key(testing::key("l"));
        pane
    }

    /// The words drawn, each with whether it is highlighted and whether it is dim.
    fn drawn(pane: &Spotify, height: u16) -> Vec<(String, bool, bool)> {
        let mut frame = Frame::new(80, height);
        pane.draw_lyrics(&mut frame);
        let accent = Style::plain().fg(ACCENT).bold();
        let dim = Style::plain().dim();
        frame
            .ops
            .iter()
            .filter(|op| op.y > 2)
            .flat_map(|op| &op.spans)
            .map(|span| {
                let is =
                    |style: &Style| format!("{:?}", span.style) == format!("{:?}", Some(style));
                (span.text.clone(), is(&accent), is(&dim))
            })
            .collect()
    }

    fn texts(pane: &Spotify, height: u16) -> Vec<String> {
        drawn(pane, height).into_iter().map(|line| line.0).collect()
    }

    #[test]
    fn says_how_to_turn_them_on() {
        playing("song");
        let pane = open();
        let screen = testing::screen(&pane);
        assert!(screen.contains("Lyrics are off."));
        assert!(screen.contains("Press , for the settings."));
        assert_eq!(testing::started(), Vec::<Vec<String>>::new());
    }

    #[test]
    fn asks_for_the_words_of_the_song_once_in_a_while() {
        assert!(lyrics::set_enabled(true).is_ok());
        let mut pane = open();
        assert!(testing::screen(&pane).contains("Nothing is playing."));
        assert_eq!(testing::started(), Vec::<Vec<String>>::new());

        playing("song");
        pane = open();
        assert!(testing::screen(&pane).contains("Title · Artist"));
        assert!(testing::screen(&pane).contains("looking…"));
        pane.want_lyrics();
        assert_eq!(testing::started(), [["lyrics-fetch"]]);

        // Asked long enough ago.
        let stamp = store::path("lyrics-asked.json");
        assert!(store::write(&stamp, &("song", now_ms() - RETRY_MS)).is_ok());
        pane.on_tick(1000);
        // And not once they are here.
        words("song", &[], None);
        assert!(store::write(&stamp, &("song", 0)).is_ok());
        pane.want_lyrics();
        let fetches = testing::started()
            .into_iter()
            .filter(|words| words == &["lyrics-fetch"]);
        assert_eq!(fetches.count(), 2);
    }

    #[test]
    fn says_why_there_are_no_words() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        words("song", &[], None);
        let pane = open();
        assert!(testing::screen(&pane).contains("No lyrics found."));
        words("song", &[], Some("LRCLIB: HTTP 500"));
        assert!(testing::screen(&pane).contains("LRCLIB: HTTP 500"));
    }

    #[test]
    fn timed_words_follow_the_music() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        let lines = [
            (Some(0), "a"),
            (Some(0), "b"),
            (Some(0), "c"),
            (Some(90_000), "d"),
        ];
        words("song", &lines, None);
        let pane = open();
        let line = |text: &str, sung, dim| (text.to_owned(), sung, dim);
        assert_eq!(
            drawn(&pane, 24),
            [
                line("a", false, true),
                line("b", false, true),
                line("c", true, false),
                line("d", false, true),
            ]
        );
        // Two rows, with the line being sung in the middle.
        assert_eq!(texts(&pane, 5), ["b", "c"]);
    }

    #[test]
    fn words_without_times_scroll_with_the_arrows() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        words("song", &[(None, "a"), (None, "b"), (None, "c")], None);
        let mut pane = open();
        assert_eq!(drawn(&pane, 24)[0], ("a".to_owned(), false, false));
        pane.on_key(testing::key("Down"));
        assert_eq!(texts(&pane, 5), ["b", "c"]);
        for _ in 0..5 {
            pane.on_key(testing::key("Down"));
        }
        assert_eq!(pane.screen.list.selected, 2);
        for _ in 0..5 {
            pane.on_key(testing::key("Up"));
        }
        assert_eq!(texts(&pane, 5), ["a", "b"]);
    }

    #[test]
    fn words_without_times_turn_by_the_page() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        let lines = ["a", "b", "c", "d", "e"].map(|line| (None, line));
        words("song", &lines, None);
        let mut pane = open();
        // Two lines fit.
        pane.on_resize(80, 5);
        let mut press = |key: &str| {
            pane.on_key(testing::key(key));
            texts(&pane, 5)
        };
        assert_eq!(press("Pagedown"), ["c", "d"]);
        assert_eq!(press("Pagedown"), ["d", "e"]);
        assert_eq!(press("Pagedown"), ["d", "e"]);
        assert_eq!(press("Pageup"), ["b", "c"]);
        assert_eq!(press("Pageup"), ["a", "b"]);
    }

    #[test]
    fn keys_play_and_go_back() {
        playing("song");
        for back in ["Esc", "l"] {
            let mut pane = open();
            pane.on_key(testing::key("x"));
            assert_eq!(pane.screen.view, View::Lyrics);
            pane.on_key(testing::key(back));
            assert_eq!(pane.screen.view, View::Player);
        }
        let mut pane = open();
        pane.screen.player = Some(crate::soloist::Player::App);
        pane.on_key(testing::key("Space"));
        assert!(pane.playing());
        pane.on_key(testing::key(" "));
        assert!(!pane.playing());
        // Sent in order, and only the last is left to send.
        assert_eq!(testing::started(), [["queued"], ["queued"]]);
        let waiting = crate::state::Queue::pop();
        assert_eq!(waiting.as_deref(), Some(&["pause".to_owned()][..]));
        assert!(crate::state::Queue::is_empty());
    }
}

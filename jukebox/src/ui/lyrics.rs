//! The words of the song that is playing: looking them up, and drawing them in the part of the pane
//! that `layout` gives the overlay.

use super::{accent, big, info::lines_by, layout::Rect, nav::draw_header_in, Spotify};
use crate::{
    lyrics::{self, Lyrics},
    settings::{self, Align, LyricLook},
    store::{self, now_ms},
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, Style,
};

/// Time before looking up the same song again.
const RETRY_MS: u64 = 30_000;
/// What opacity fades to where no background is chosen, as the pane's own color isn't told.
const PANE: &str = "#000000";
/// What fades in place of dim and of plain text, whose colors aren't told either.
const DIM: &str = "#808080";
const TEXT: &str = "#d0d0d0";
const SOURCE: &str = "lyrics from lrclib.net";

/// `color` at `percent` over `under`. Both are `#rrggbb`.
fn fade(color: &str, under: &str, percent: u8) -> String {
    let part = |hex: &str, at: usize| {
        let digits = hex.get(at..at + 2).unwrap_or_default();
        u32::from_str_radix(digits, 16).unwrap_or(0)
    };
    let percent = u32::from(percent);
    let mix = |at| (part(color, at) * percent + part(under, at) * (100 - percent)) / 100;
    format!("#{:02x}{:02x}{:02x}", mix(1), mix(3), mix(5))
}

/// The rows of one line of words, wrapped to `room` columns.
fn block(words: &str, room: usize, large: bool) -> Vec<String> {
    // The widest letter has to fit.
    if large && room >= 5 && big::draws(words) {
        // A space is a column, with one at each side.
        let parts = lines_by(words, room, 3, big::width);
        return parts.iter().flat_map(|part| big::rows(part)).collect();
    }
    lines_by(words, room, 1, width)
}

/// The lines of words as they are drawn in a part of the pane.
pub(super) struct Page {
    blocks: Vec<Vec<String>>,
    /// The rows for them, and the empty ones between two.
    rows: usize,
    gap: usize,
}

impl Page {
    fn new(lyrics: &Lyrics, area: Rect, look: &LyricLook) -> Self {
        let large = look.large && !settings::get().plain;
        let room = usize::from(area.width.saturating_sub(4)).max(1);
        let lines = lyrics.lines.iter();
        Self {
            blocks: lines.map(|(_, words)| block(words, room, large)).collect(),
            rows: usize::from((area.y + area.height).saturating_sub(words_row(area))).max(1),
            gap: usize::from(look.spacing()),
        }
    }

    /// The first line of the last page.
    pub(super) fn last_top(&self) -> usize {
        let mut used = 0;
        let fits = self.blocks.iter().rev().take_while(|block| {
            used += block.len() + self.gap;
            used <= self.rows + self.gap
        });
        let count = fits.count().max(1);
        self.blocks.len().saturating_sub(count)
    }

    /// How many lines show from line `top`.
    pub(super) fn shown(&self, top: usize) -> usize {
        let mut used = 0;
        let fits = self.blocks.iter().skip(top).take_while(|block| {
            used += block.len() + self.gap;
            used <= self.rows + self.gap
        });
        fits.count().max(1)
    }

    /// The first line to show, so that line `current` is in the middle.
    fn around(&self, current: usize) -> usize {
        let height = |at: usize| self.blocks.get(at).map_or(0, Vec::len);
        let above = self.rows.saturating_sub(height(current)).div_ceil(2);
        let (mut first, mut used) = (current, 0);
        while first > 0 && used + height(first - 1) + self.gap <= above {
            first -= 1;
            used += height(first) + self.gap;
        }
        first.min(self.last_top())
    }
}

/// The first row of the words: under the header, which has a line of keys where there is room. A
/// strip, which doesn't start at the top, has none.
const fn words_row(area: Rect) -> u16 {
    area.y + if area.y > 1 { 1 } else { 3 }
}

/// Prints `text` within `area`, cut off where it ends.
fn put(frame: &mut Frame, area: Rect, y: u16, text: &str, align: Align, style: Style) {
    let room = usize::from(area.width.saturating_sub(4)).max(1);
    let text = truncate(text, room);
    let spare = room.saturating_sub(width(&text));
    let shift = match align {
        Align::Left => 0,
        Align::Center => spare / 2,
        Align::Right => spare,
    };
    let x = area.x + 2 + u16::try_from(shift).unwrap_or(0);
    if y < area.y + area.height {
        frame.print_styled(x, y, text, style);
    }
}

/// A message in place of the words, wrapped.
fn say(frame: &mut Frame, area: Rect, text: &str, style: &Style) {
    let room = usize::from(area.width.saturating_sub(4));
    for (y, part) in (words_row(area)..).zip(lines_by(text, room, 1, width)) {
        put(frame, area, y, &part, Align::Left, style.clone());
    }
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

    /// The words of the song that plays, as `area` has them. `None` until there are some.
    pub(super) fn lyric_page(&self, area: Rect) -> Option<Page> {
        let lyrics = self.lyrics();
        let here = lyrics::enabled() && lyrics.uri == self.uri() && !lyrics.lines.is_empty();
        here.then(|| Page::new(&lyrics, area, &settings::get().lyric_look))
    }

    /// The first line chosen by scrolling words that have no times. It is of one song only.
    pub(super) fn lyric_top(&self) -> usize {
        let same = self.screen.lyrics_of == self.uri();
        if same {
            self.screen.lyrics_top
        } else {
            0
        }
    }

    pub(super) fn draw_overlay(&self, frame: &mut Frame, area: Rect) {
        let look = settings::get().lyric_look.clone();
        let panel = look.background();
        let panel = panel.map(|color| fade(&color, PANE, look.opacity()));
        let from = frame.ops.len();
        if panel.is_some() {
            let blank = " ".repeat(usize::from(area.width));
            for y in area.y..area.y + area.height {
                frame.print_styled(area.x, y, blank.clone(), Style::plain());
            }
        }
        self.draw_words(frame, area, &look, panel.as_deref().unwrap_or(PANE));
        // Whatever has no background of its own is on the panel.
        if let Some(panel) = panel {
            for span in frame.ops[from..].iter_mut().flat_map(|op| &mut op.spans) {
                let style = span.style.get_or_insert_with(Style::plain);
                style.bg.get_or_insert_with(|| panel.clone());
            }
        }
    }

    fn draw_words(&self, frame: &mut Frame, area: Rect, look: &LyricLook, under: &str) {
        let dim = Style::plain().dim();
        let strip = area.y > 1;
        let header = |frame: &mut Frame, title: &str| {
            let keys = if strip { "" } else { "esc back" };
            draw_header_in(frame, area, title, keys);
        };
        if !lyrics::enabled() {
            header(frame, "Lyrics are off.");
            let why = "They come from lrclib.net, which then learns what you play. Spotify's \
                       Developer Policy doesn't allow them: it may end your app's access. To turn \
                       them on anyway, press , for the settings.";
            return say(frame, area, why, &dim);
        }
        let Some(song) = &self.report.playback else {
            return header(frame, "Nothing is playing.");
        };
        // The source stays where it was, whatever is cut off.
        if strip {
            let title = format!("{SOURCE} · {}", song.title);
            draw_header_in(frame, area, &title, "");
        } else {
            let title = format!("{} · {}", song.title, song.artist);
            draw_header_in(frame, area, &title, &format!("{SOURCE} · esc back"));
        }
        let lyrics = self.lyrics();
        if lyrics.uri != song.uri {
            return say(frame, area, "looking…", &dim);
        }
        if lyrics.lines.is_empty() {
            let why = lyrics.problem.as_deref().unwrap_or("No lyrics found.");
            return say(frame, area, why, &dim);
        }

        let page = Page::new(&lyrics, area, look);
        let current = lyrics.current(self.report.progress_ms(now_ms()));
        // Timed lines follow the music. Others are scrolled.
        let timed = lyrics.lines.iter().any(|(at, _)| at.is_some());
        let first = if timed {
            page.around(current.unwrap_or(0))
        } else {
            self.lyric_top().min(page.last_top())
        };
        let opacity = look.opacity();
        let styled = |color: Option<String>, stands_in: &str, plain: Style| {
            let color = color.or_else(|| (opacity < 100).then(|| stands_in.to_owned()));
            let style = color.map_or(plain, |color| {
                let color = if opacity < 100 {
                    fade(&color, under, opacity)
                } else {
                    color
                };
                Style::plain().fg(color)
            });
            let style = if look.italic { style.italic() } else { style };
            if look.bold {
                style.bold()
            } else {
                style
            }
        };
        let marked = look.current_color().unwrap_or_else(accent);
        let marked = styled(Some(marked), TEXT, Style::plain()).bold();
        let (stands_in, plain) = if timed {
            (DIM, dim)
        } else {
            (TEXT, Style::plain())
        };
        let other = styled(look.other_color(), stands_in, plain);
        let mut y = words_row(area);
        let shown = page.blocks.iter().enumerate().skip(first);
        for (at, block) in shown.take(page.shown(first)) {
            let style = if current == Some(at) { &marked } else { &other };
            for row in block {
                put(frame, area, y, row, look.align, style.clone());
                y += 1;
            }
            y += u16::from(look.spacing());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, settings::LyricMode, settings::ACCENT, state::Report, testing};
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

    fn look(change: impl FnOnce(&mut LyricLook)) {
        assert!(settings::update(|settings| change(&mut settings.lyric_look)).is_ok());
    }

    /// A pane that shows the lyrics.
    fn open() -> Spotify {
        let mut pane = testing::pane();
        pane.on_key(testing::key("l"));
        pane
    }

    /// The overlay alone, in a part of the pane `width` wide and `height` high.
    fn frame(pane: &Spotify, width: u16, height: u16) -> Frame {
        let area = Rect {
            x: 1,
            y: 1,
            width,
            height,
        };
        let mut frame = Frame::new(width, height);
        pane.draw_overlay(&mut frame, area);
        frame
    }

    /// The words drawn, each with its column, row and style.
    fn drawn(pane: &Spotify, width: u16, height: u16) -> Vec<(u16, u16, String, Style)> {
        let ops = frame(pane, width, height).ops.into_iter();
        ops.filter(|op| op.y >= 4)
            .flat_map(|op| {
                op.spans.into_iter().map(move |span| {
                    let style = span.style.unwrap_or_default();
                    (op.x, op.y, span.text, style)
                })
            })
            .collect()
    }

    fn texts(pane: &Spotify, height: u16) -> Vec<String> {
        drawn(pane, 80, height)
            .into_iter()
            .map(|line| line.2)
            .collect()
    }

    fn same(one: &Style, other: &Style) -> bool {
        format!("{one:?}") == format!("{other:?}")
    }

    #[test]
    fn says_how_to_turn_them_on() {
        playing("song");
        let pane = open();
        let screen = testing::screen(&pane);
        assert!(screen.contains("Lyrics are off."));
        assert!(screen.contains("for the settings."), "{screen}");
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
        assert!(testing::screen(&pane).contains("lyrics from lrclib.net"));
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
        let styles: Vec<_> = drawn(&pane, 80, 24)
            .into_iter()
            .map(|line| line.3)
            .collect();
        let sung = Style::plain().fg(ACCENT).bold();
        let dim = Style::plain().dim();
        for (style, want) in styles.iter().zip([&dim, &dim, &sung, &dim]) {
            assert!(same(style, want), "{style:?}");
        }
        // Two rows, with the line being sung in them.
        assert_eq!(texts(&pane, 5), ["b", "c"]);
    }

    #[test]
    fn words_without_times_are_scrolled_where_they_take_all() {
        assert!(lyrics::set_enabled(true).is_ok());
        look(|look| look.mode = LyricMode::Full);
        playing("song");
        words("song", &["a", "b", "c", "d", "e"].map(|l| (None, l)), None);
        let mut pane = open();
        // Two lines fit above the bar.
        pane.on_resize(80, 6);
        let rows = pane.footer_top() - 4;
        assert_eq!(rows, 2);
        let mut press = |key: &str| {
            pane.on_key(testing::key(key));
            texts(&pane, rows + 3)
        };
        assert_eq!(press("Down"), ["b", "c"]);
        assert_eq!(press("Up"), ["a", "b"]);
        assert_eq!(press("Pagedown"), ["c", "d"]);
        assert_eq!(press("Pagedown"), ["d", "e"]);
        assert_eq!(press("Pagedown"), ["d", "e"]);
        assert_eq!(press("Pageup"), ["b", "c"]);
        // Another song starts at its top.
        playing("other");
        words("other", &["x", "y", "z"].map(|l| (None, l)), None);
        pane.report = Report::load();
        assert_eq!(texts(&pane, 5), ["x", "y"]);
    }

    #[test]
    fn long_lines_wrap_and_are_aligned() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        words(
            "song",
            &[(None, "one two three four five"), (None, "six")],
            None,
        );
        let pane = open();
        let at = |pane: &Spotify| -> Vec<(u16, u16, String)> {
            let lines = drawn(pane, 17, 12).into_iter();
            lines.map(|(x, y, text, _)| (x, y, text)).collect()
        };
        let line = |x, y, text: &str| (x, y, text.to_owned());
        look(|look| look.set_spacing(1));
        assert_eq!(
            at(&pane),
            [
                line(3, 4, "one two three"),
                line(3, 5, "four five"),
                line(3, 7, "six"),
            ]
        );
        look(|look| look.align = Align::Right);
        assert_eq!(at(&pane)[2], line(13, 7, "six"));
        look(|look| look.align = Align::Center);
        assert_eq!(at(&pane)[2], line(8, 7, "six"));
    }

    #[test]
    fn large_letters_are_only_for_what_they_can_draw() {
        assert!(lyrics::set_enabled(true).is_ok());
        look(|look| look.large = true);
        playing("song");
        words("song", &[(None, "Hi"), (None, "日本"), (None, "")], None);
        let pane = open();
        assert_eq!(
            texts(&pane, 24),
            ["█ █ ▀█▀", "█▀█  █ ", "▀ ▀ ▀▀▀", "日本", "", "", ""]
        );
        // Too narrow, or plain symbols: normal letters.
        assert_eq!(block("Hi", 4, true), ["Hi"]);
        assert!(settings::update(|now| now.plain = true).is_ok());
        assert_eq!(texts(&pane, 24), ["Hi", "日本", ""]);
    }

    #[test]
    fn styles_colors_and_opacity_are_as_chosen() {
        assert!(lyrics::set_enabled(true).is_ok());
        playing("song");
        words("song", &[(Some(0), "a"), (Some(90_000), "b")], None);
        let pane = open();
        look(|look| {
            look.bold = true;
            look.italic = true;
            look.set_current_color("#ff0000");
            look.set_other_color("#00ff00");
        });
        let styles = |pane: &Spotify| -> Vec<Style> {
            drawn(pane, 40, 10).into_iter().map(|line| line.3).collect()
        };
        let chosen = |color: &str| Style::plain().fg(color).italic().bold();
        for (style, color) in styles(&pane).iter().zip(["#ff0000", "#00ff00"]) {
            assert!(same(style, &chosen(color)), "{style:?}");
        }
        // Half of each, over half of the background.
        look(|look| {
            look.set_opacity(50);
            look.set_background("#204060");
        });
        let on_panel = |style: &Style| style.bg.as_deref() == Some("#102030");
        let ops = frame(&pane, 40, 10).ops;
        let spans: Vec<_> = ops.iter().flat_map(|op| &op.spans).collect();
        // The back button keeps its own.
        let other = spans.iter().filter(|span| {
            let style = span.style.as_ref();
            !style.is_some_and(on_panel)
        });
        assert_eq!(other.count(), 1);
        let text = spans.iter().find(|span| span.text == "b");
        let fg = text.and_then(|span| span.style.as_ref()?.fg.clone());
        assert_eq!(fg.as_deref(), Some("#088f18"));
        // Dim fades as gray does.
        look(|look| {
            look.set_other_color("");
            look.set_background("");
        });
        assert_eq!(styles(&pane)[1].fg.as_deref(), Some("#404040"));
    }

    #[test]
    fn a_strip_names_the_source_in_its_title() {
        assert!(lyrics::set_enabled(true).is_ok());
        look(|look| look.mode = LyricMode::Strip);
        playing("song");
        words("song", &[(Some(0), "a")], None);
        let pane = open();
        let screen = testing::screen(&pane);
        assert!(
            screen.contains("lyrics from lrclib.net · Title"),
            "{screen}"
        );
        assert!(!screen.contains("esc back"));
    }
}

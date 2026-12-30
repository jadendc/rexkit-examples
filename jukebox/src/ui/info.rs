//! The page of a song or an artist, opened by its name, and the clicks on those names.
//!
//! Facts are on the left and the biography on the right, or one after the other in a narrow pane.
//! Addresses are written out, and wrap over as many lines as they need, each of them a link.

use super::{
    accent, line,
    nav::{draw_page_header, over_back},
    Spotify, View,
};
use crate::{
    api::Source,
    cover::{self, Cover},
    desktop,
    info::{self, Info as Page},
};
use rexkit_block::{
    widgets::{truncate, width},
    Frame, MouseEvent, MouseKind, Style,
};

/// The first row under the title and the keys.
const TOP: u16 = 3;
/// From this width, the biography is beside the facts.
const TWO_COLUMNS: u16 = 80;
const LEFT: u16 = 36;
/// Columns for the name of a fact, where it shares the line of its value.
const LABEL: usize = 12;
/// Lines of the photo and the empty one under it.
const PHOTO: usize = cover::COLUMNS as usize / 2 + 1;
/// Lines scrolled by one turn of the wheel.
const WHEEL: isize = 3;

struct Piece {
    x: u16,
    text: String,
    style: Style,
    link: Option<usize>,
}

struct Layout {
    title: String,
    lines: Vec<Vec<Piece>>,
    /// Where each link goes, and the name of what it goes to.
    links: Vec<(String, String)>,
    photo: Option<Cover>,
}

/// Splits `text` into lines of at most `room` columns, between words where it can.
pub(super) fn lines(text: &str, room: usize) -> Vec<String> {
    lines_by(text, room, 1, width)
}

/// The same for letters that `measure` gives the width of, with `gap` columns for a space.
pub(super) fn lines_by(
    text: &str,
    room: usize,
    gap: usize,
    measure: fn(&str) -> usize,
) -> Vec<String> {
    let room = room.max(1);
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().filter(|line| !line.is_empty());
        if let Some(line) = line {
            if measure(line) + gap + measure(word) <= room {
                line.push(' ');
                line.push_str(word);
                continue;
            }
            lines.push(String::new());
        }
        // What is too long for a line, such as an address, goes over several.
        for letter in word.chars() {
            let line = lines
                .last_mut()
                .filter(|line| line.is_empty() || measure(&format!("{line}{letter}")) <= room);
            match line {
                Some(line) => line.push(letter),
                None => lines.push(letter.to_string()),
            }
        }
    }
    lines
}

/// Writes one column of a page, from the top down.
struct Column<'a> {
    page: &'a mut Layout,
    x: u16,
    room: usize,
    at: usize,
}

impl Column<'_> {
    fn piece(&mut self, x: usize, text: String, style: Style, link: Option<usize>) {
        if self.page.lines.len() <= self.at {
            self.page.lines.resize_with(self.at + 1, Vec::new);
        }
        let x = self.x + u16::try_from(x).unwrap_or(0);
        self.page.lines[self.at].push(Piece {
            x,
            text,
            style,
            link,
        });
    }

    fn text(&mut self, indent: usize, text: &str, style: &Style, link: Option<usize>) {
        for part in lines(text, self.room.saturating_sub(indent)) {
            self.piece(indent, part, style.clone(), link);
            self.at += 1;
        }
    }

    fn link(&mut self, indent: usize, text: &str, uri: &str, name: &str) {
        let link = self.page.links.len();
        self.page.links.push((uri.to_owned(), name.to_owned()));
        self.text(indent, text, &Style::plain().fg(accent()), Some(link));
    }

    fn fact(&mut self, label: &str, value: &str, uri: &str) {
        let dim = Style::plain().dim();
        if value.is_empty() {
            self.at += 1;
            self.text(0, label, &Style::plain().bold(), None);
            return;
        }
        let indent = if self.room >= 30 {
            self.piece(0, label.to_owned(), dim, None);
            LABEL
        } else {
            self.text(0, label, &dim, None);
            2
        };
        if uri.is_empty() {
            self.text(indent, value, &Style::plain(), None);
        } else {
            self.link(indent, value, uri, value);
        }
    }

    /// The page on Spotify, under what it is.
    fn spotify(&mut self, says: &str, uri: &str) {
        if let Some(url) = desktop::link(uri) {
            self.at += 1;
            self.text(0, says, &Style::plain(), None);
            self.link(0, &url, &format!("open:{uri}"), "");
        }
    }
}

/// What the page of `uri` says, in a pane of this size.
fn layout(uri: &str, kept: Option<Page>, (columns, height): (u16, u16)) -> Layout {
    let asked = kept.is_some();
    let page = kept.unwrap_or_default();
    let artist = uri.starts_with("spotify:artist:");
    let mut layout = Layout {
        title: page.title.clone(),
        lines: Vec::new(),
        links: Vec::new(),
        photo: None,
    };
    let wide_enough = columns >= cover::COLUMNS + 6 && height >= 22;
    if wide_enough && !page.image.is_empty() {
        let photo = Cover::load_as(true);
        if photo.url == page.image {
            layout.photo = Some(photo);
            layout.lines.resize_with(PHOTO, Vec::new);
        }
    }
    let beside = artist && columns >= TWO_COLUMNS;
    let all = usize::from(columns.saturating_sub(4));
    let top = layout.lines.len();
    let mut facts = Column {
        page: &mut layout,
        x: 3,
        room: if beside { usize::from(LEFT) } else { all },
        at: top,
    };
    for fact in &page.facts {
        facts.fact(&fact.label, &fact.value, &fact.uri);
    }
    let looking = !asked || !page.whole && page.problem.is_empty();
    if looking {
        facts.text(0, "looking…", &Style::plain().dim(), None);
    }
    if !page.problem.is_empty() {
        facts.at += 1;
        facts.text(0, &page.problem, &Style::plain().bold(), None);
        facts.link(0, "retry (r)", "retry:", "");
    }
    if !artist {
        facts.spotify("On Spotify:", uri);
        return layout;
    }
    let after = facts.at + 1;
    let mut bio = Column {
        x: if beside { LEFT + 6 } else { 3 },
        room: if beside {
            all.saturating_sub(usize::from(LEFT) + 3)
        } else {
            all
        },
        at: if beside { top } else { after },
        page: &mut layout,
    };
    bio.text(0, "Biography", &Style::plain().bold(), None);
    if !info::may_ask().1 {
        let how = "Off: press , and turn on MusicBrainz and Wikipedia.";
        bio.text(0, how, &Style::plain().dim(), None);
    } else if !page.bio.is_empty() {
        bio.text(0, &page.bio, &Style::plain(), None);
        bio.at += 1;
        let says = "Source: Wikipedia (CC BY-SA)";
        bio.text(0, says, &Style::plain().dim(), None);
        bio.link(0, &page.source, &page.source, "");
        // Addresses in the text open too.
        let words = page.bio.split_whitespace();
        for url in words.map(|word| word.trim_end_matches(['.', ',', ')', ';'])) {
            if desktop::safe(url) {
                bio.link(0, url, url, "");
            }
        }
    } else if !looking {
        bio.text(0, "No biography found.", &Style::plain().dim(), None);
    }
    bio.spotify("Full bio on Spotify:", uri);
    layout
}

impl Spotify {
    pub(super) fn page_uri(&self) -> &str {
        self.screen.pages.last().map_or("", String::as_str)
    }

    fn page_layout(&self) -> Layout {
        let uri = self.page_uri();
        layout(uri, info::load(uri), self.body())
    }

    /// Opens the page of a song or an artist, and asks for what is not kept of it.
    pub(super) fn open_info(&mut self, uri: &str) {
        let known = uri.starts_with("spotify:track:") || uri.starts_with("spotify:artist:");
        if !known || self.screen.view == View::Info && self.page_uri() == uri {
            return;
        }
        self.forget_note();
        self.remember();
        self.screen.view = View::Info;
        self.uncover();
        self.screen.pages = vec![uri.to_owned()];
        self.screen.page_top = 0;
        self.screen.picked = 0;
        self.want_info();
    }

    /// Asks for the page that shows, unless all of it is kept, and was asked with what is on now.
    pub(super) fn want_info(&mut self) {
        let uri = self.page_uri().to_owned();
        let kept = info::load(&uri);
        if !uri.is_empty() && !kept.is_some_and(|page| page.whole && page.asked == info::may_ask())
        {
            self.start(&["info", &uri]);
        }
    }

    /// The page of the song that plays.
    pub(super) fn song_page(&mut self) {
        let uri = self.uri().to_owned();
        self.open_info(&uri);
    }

    /// The page of its artist. With several, the page of the song, which lists each.
    pub(super) fn artist_page(&mut self) {
        let Some(playback) = &self.report.playback else {
            return;
        };
        if playback.artists.len() > 1 {
            return self.song_page();
        }
        let uri = playback.artist_uri.clone();
        self.open_info(&uri);
    }

    /// Takes a click on the title or an artist in the player. `column` is of the text there.
    pub(super) fn click_names(&mut self, column: u16, line: Option<u16>) -> bool {
        let Some(playback) = &self.report.playback else {
            return false;
        };
        let Some(column) = usize::from(column).checked_sub(3) else {
            return false;
        };
        match line {
            Some(0) if column < width(&playback.title) => self.song_page(),
            Some(1) if column < width(&playback.artist) => {
                let mut start = 0;
                let one = playback.artists.iter().find(|(name, _)| {
                    let here = (start..start + width(name)).contains(&column);
                    start += width(name) + 2;
                    here
                });
                match one.map(|(_, uri)| uri.clone()) {
                    Some(uri) => self.open_info(&uri),
                    None if playback.artists.is_empty() => self.artist_page(),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }

    /// The same for the bar under a list, at column `x` of row `y`.
    pub(super) fn click_bar_names(&mut self, x: u16, y: u16) {
        let rows = self.bar_rows(self.size);
        let Some(playback) = self.report.playback.as_ref().filter(|_| rows > 0) else {
            return;
        };
        let line = y.checked_sub(self.footer_top());
        let title = width(&playback.title);
        if super::chrome::slim(self.size) {
            // The title, a dot and the artist, on one line.
            let column = usize::from(x.saturating_sub(3));
            if line == Some(0) && x >= 3 {
                if column < title {
                    self.song_page();
                } else if (title + 3..title + 3 + width(&playback.artist)).contains(&column) {
                    self.artist_page();
                }
            }
        } else if let Some(column) = x.checked_sub(super::chrome::BAR_TEXT) {
            self.click_names(column + 3, line);
        }
    }

    fn follow(&mut self, page: &Layout, link: usize) {
        let Some((uri, name)) = page.links.get(link) else {
            return;
        };
        if uri == "retry:" {
            self.want_info();
        } else if let Some(uri) = uri.strip_prefix("open:") {
            if let Some(url) = desktop::link(uri) {
                self.browse(&url);
            }
        } else if uri.starts_with("https://") {
            let url = uri.clone();
            self.browse(&url);
        } else if uri.starts_with("spotify:album:") {
            self.open_from(Source::Album {
                uri: uri.clone(),
                name: name.clone(),
            });
        } else if let Some(uri) = uri.strip_prefix("albums:") {
            self.open_from(Source::Artist {
                uri: uri.to_owned(),
                name: page.title.clone(),
            });
        } else {
            self.open_info(uri);
        }
    }

    /// Has a link opened in the browser, or says why it can't be.
    fn browse(&mut self, url: &str) {
        self.start(&["open-url", url]);
    }

    /// Scrolls by `by` lines, and over the photo at once.
    fn scroll_page(&mut self, page: &Layout, by: isize) {
        let room = usize::from(self.body().1.saturating_sub(TOP + 1));
        let most = page.lines.len().saturating_sub(room);
        let top = usize::from(self.screen.page_top);
        let mut to = top.saturating_add_signed(by);
        if page.photo.is_some() && to < PHOTO {
            to = if by > 0 { PHOTO } else { 0 };
        }
        self.screen.page_top = u16::try_from(to.min(most)).unwrap_or(u16::MAX);
    }

    /// Picks the link `by` places on, and scrolls to it.
    fn pick(&mut self, page: &Layout, by: isize) {
        let count = page.links.len();
        if count == 0 {
            return;
        }
        let by = by.rem_euclid(isize::try_from(count).unwrap_or(1));
        let picked = (self.screen.picked + by.unsigned_abs()) % count;
        self.screen.picked = picked;
        let of = |pieces: &Vec<Piece>| pieces.iter().any(|piece| piece.link == Some(picked));
        let Some(at) = page.lines.iter().position(of) else {
            return;
        };
        let room = usize::from(self.body().1.saturating_sub(TOP + 1)).max(1);
        let top = usize::from(self.screen.page_top);
        if at < top || at >= top + room {
            let to = at.saturating_sub(room / 2);
            self.screen.page_top = u16::try_from(to).unwrap_or(u16::MAX);
        }
    }

    /// The address that `y` copies: of the picked link, or else of the page itself.
    fn picked_address(&self, page: &Layout) -> Option<String> {
        let picked = page.links.get(self.screen.picked);
        let picked = picked.and_then(|(uri, _)| {
            if uri.starts_with("https://") {
                Some(uri.clone())
            } else {
                desktop::link(uri.strip_prefix("open:").unwrap_or(uri))
            }
        });
        picked.or_else(|| desktop::link(self.page_uri()))
    }

    pub(super) fn info_key(&mut self, key: &str) {
        self.forget_note();
        let page = self.page_layout();
        match key {
            "Esc" | "Backspace" => self.go_back(),
            "Up" => self.scroll_page(&page, -1),
            "Down" => self.scroll_page(&page, 1),
            "Tab" | "Right" => self.pick(&page, 1),
            "Left" => self.pick(&page, -1),
            "Enter" => self.follow(&page, self.screen.picked),
            "y" => {
                if let Some(url) = self.picked_address(&page) {
                    self.start(&["copy", &url]);
                }
            }
            "r" => self.want_info(),
            "o" => {
                let done = desktop::open(self.page_uri(), self.installed());
                self.opened(done);
            }
            "a" => {
                let article = |(uri, _): &(String, String)| uri.starts_with("https://");
                if let Some(at) = page.links.iter().position(article) {
                    self.follow(&page, at);
                }
            }
            _ => {}
        }
    }

    pub(super) fn info_mouse(&mut self, event: &MouseEvent) {
        let page = self.page_layout();
        match event.kind {
            MouseKind::ScrollUp => self.scroll_page(&page, -WHEEL),
            MouseKind::ScrollDown => self.scroll_page(&page, WHEEL),
            MouseKind::Down if over_back(event) => self.go_back(),
            MouseKind::Down => {
                let Some(row) = event.y.checked_sub(TOP) else {
                    return;
                };
                let at = usize::from(self.screen.page_top) + usize::from(row);
                let hit = |piece: &&Piece| {
                    let end = usize::from(piece.x) + width(&piece.text);
                    (usize::from(piece.x)..end).contains(&usize::from(event.x))
                };
                let pieces = page.lines.get(at);
                let link = pieces.and_then(|pieces| pieces.iter().find(hit)?.link);
                if let Some(link) = link {
                    self.screen.picked = link;
                    self.follow(&page, link);
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_info(&self, frame: &mut Frame) {
        let dim = Style::plain().dim();
        let page = layout(
            self.page_uri(),
            info::load(self.page_uri()),
            (frame.width, frame.height),
        );
        let keys = "esc back · tab link · enter open · y copy link · o Spotify · a article";
        draw_page_header(frame, &page.title, keys);
        let top = usize::from(self.screen.page_top);
        if let Some(photo) = page.photo.as_ref().filter(|_| top == 0) {
            photo.draw(frame, 3, TOP, self.shows_pictures);
        }
        let end = frame.height.saturating_sub(1);
        for (y, pieces) in (TOP..end).zip(page.lines.iter().skip(top)) {
            for piece in pieces {
                let picked = piece.link.is_some_and(|link| link == self.screen.picked);
                let style = if picked {
                    super::chrome::accent_fill()
                } else {
                    piece.style.clone()
                };
                let room = usize::from(frame.width.saturating_sub(piece.x));
                frame.print_styled(piece.x, y, truncate(&piece.text, room), style);
            }
        }
        let says = self.report.note.as_deref();
        if let Some(says) = says.or(self.report.problem.as_deref()) {
            line(frame, 3, end, says, dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Playback,
        info::Fact,
        state::{Listing, Report},
        store, testing,
    };
    use rexkit_block::RexBlock;

    const TRACK: &str = "spotify:track:t";
    const ARTIST: &str = "spotify:artist:a1";
    const WIKI: &str = "https://en.wikipedia.org/wiki/The_Band_%28group%29";

    fn playing(artists: &[(&str, &str)]) -> Spotify {
        let mut pane = testing::pane();
        let allowed = crate::settings::update(|settings| {
            settings.musicbrainz = true;
            settings.wikipedia = true;
        });
        assert!(allowed.is_ok());
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: artists
                    .iter()
                    .map(|one| one.0)
                    .collect::<Vec<_>>()
                    .join(", "),
                artists: artists
                    .iter()
                    .map(|&(name, uri)| (name.to_owned(), uri.to_owned()))
                    .collect(),
                artist_uri: artists[0].1.to_owned(),
                uri: TRACK.to_owned(),
                duration_ms: 100_000,
                ..Playback::default()
            });
        });
        pane.report = Report::load();
        pane.on_resize(100, 40);
        pane
    }

    fn fact(label: &str, value: &str, uri: &str) -> Fact {
        Fact {
            label: label.to_owned(),
            value: value.to_owned(),
            uri: uri.to_owned(),
        }
    }

    fn kept(pages: &[Page]) {
        assert!(store::write(&store::path("info.json"), &pages).is_ok());
    }

    fn band() -> Page {
        Page {
            uri: ARTIST.to_owned(),
            title: "The Band".to_owned(),
            facts: vec![
                fact("Albums", "on Spotify", "albums:spotify:artist:a1"),
                fact("From MusicBrainz", "", ""),
                fact("Origin", "Leeds", ""),
            ],
            bio: "A band from Leeds that played for a very long time. ".repeat(8),
            source: WIKI.to_owned(),
            whole: true,
            asked: (true, true),
            ..Page::default()
        }
    }

    fn shown(pane: &Spotify) -> Vec<(u16, u16, String)> {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect::<String>())
        };
        frame.ops.iter().map(text).collect()
    }

    fn at(pane: &Spotify, part: &str) -> (u16, u16) {
        let found = shown(pane)
            .into_iter()
            .find(|(.., text)| text.contains(part));
        assert!(found.is_some(), "{part}: {}", testing::screen(pane));
        found.map_or((0, 0), |(y, x, _)| (x, y))
    }

    fn click(pane: &mut Spotify, (x, y): (u16, u16)) {
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    }

    /// The links that were asked to be opened in the browser.
    fn browsed() -> Vec<String> {
        let words = testing::started().into_iter();
        words
            .filter(|words| words[0] == "open-url")
            .map(|words| words[1].clone())
            .collect()
    }

    fn asked() -> Vec<String> {
        let words = testing::started();
        words.iter().map(|words| words.join(" ")).collect()
    }

    #[test]
    fn a_name_in_the_player_opens_its_page_and_back_returns() {
        let mut pane = playing(&[("Ann", ARTIST), ("Bo", "spotify:artist:b")]);
        kept(&[]);
        for (part, column, page) in [
            ("So Long", 0, TRACK),
            ("Ann, Bo", 1, ARTIST),
            ("Ann, Bo", 5, "spotify:artist:b"),
        ] {
            let (x, y) = at(&pane, part);
            click(&mut pane, (x + column, y));
            assert_eq!(pane.page_uri(), page);
            assert_eq!(asked().last(), Some(&format!("info {page}")));
            pane.on_key(testing::key("Esc"));
            assert_eq!(pane.screen.view, View::Player);
        }
        // Between the names, and beside them.
        let (x, y) = at(&pane, "Ann, Bo");
        click(&mut pane, (x + 3, y));
        assert_eq!(pane.screen.view, View::Player);
        // By key: several artists are listed on the page of the song.
        pane.on_key(testing::key("w"));
        assert_eq!(pane.page_uri(), TRACK);
        pane.on_key(testing::key("Backspace"));
        pane.on_key(testing::key("g"));
        assert_eq!(pane.page_uri(), TRACK);
        let mut pane = playing(&[("Ann", ARTIST)]);
        pane.on_key(testing::key("w"));
        assert_eq!(pane.page_uri(), ARTIST);
    }

    #[test]
    fn a_name_in_the_bar_opens_its_page_and_back_returns_to_the_list() {
        for columns in [100, 40] {
            let mut pane = playing(&[("Ann", ARTIST)]);
            pane.on_resize(columns, 30);
            pane.on_key(testing::key("b"));
            for (part, column, page) in [("So Long", 0, TRACK), ("Ann", 0, ARTIST)] {
                let (mut x, y) = at(&pane, part);
                if columns < 44 && part == "Ann" {
                    x += 10;
                }
                click(&mut pane, (x + column, y));
                assert_eq!(pane.page_uri(), page, "{columns} {part}");
                pane.on_key(testing::key("Esc"));
                assert_eq!(pane.screen.view, View::List);
                assert_eq!(pane.screen.trail, [Source::Library]);
            }
        }
    }

    #[test]
    fn a_page_is_asked_for_only_until_it_is_whole() {
        let mut pane = playing(&[("Ann", ARTIST)]);
        kept(&[band()]);
        pane.on_key(testing::key("w"));
        assert!(asked().iter().all(|words| !words.starts_with("info")));
    }

    #[test]
    fn an_artist_page_is_in_two_columns_and_cites_its_sources() {
        let mut pane = playing(&[("Ann", ARTIST)]);
        kept(&[band()]);
        pane.on_key(testing::key("w"));
        let (bio, row) = at(&pane, "Biography");
        assert_eq!((bio, row), (42, TOP));
        at(&pane, "Source: Wikipedia (CC BY-SA)");
        at(&pane, WIKI);
        at(&pane, "https://open.spotify.com/artist/a1");
        // In a narrow pane they follow one another, and addresses wrap.
        pane.on_resize(30, 60);
        let (x, y) = at(&pane, "Biography");
        assert!(x == 3 && y > at(&pane, "Leeds").1);
        let all = shown(&pane);
        let joined: String = all.iter().map(|(.., text)| text.as_str()).collect();
        assert!(joined.contains(WIKI), "{joined}");
        assert!(joined.contains("https://open.spotify.com/artist/a1"));
        assert!(all
            .iter()
            .all(|(y, x, text)| *y < 3 || width(text) + usize::from(*x) <= 30));
        // The second line of an address opens it too.
        let (x, y) = at(&pane, "https://en.");
        click(&mut pane, (x, y + 1));
        assert_eq!(browsed(), [WIKI]);
    }

    #[test]
    fn keys_pick_links_copy_and_open_them() {
        let mut pane = playing(&[("Ann", ARTIST)]);
        kept(&[band()]);
        pane.on_key(testing::key("w"));
        pane.on_key(testing::key("y"));
        pane.on_key(testing::key("Tab"));
        pane.on_key(testing::key("y"));
        pane.on_key(testing::key("Left"));
        pane.on_key(testing::key("Left"));
        pane.on_key(testing::key("y"));
        let copied: Vec<String> = asked()
            .into_iter()
            .filter(|words| words.starts_with("copy"))
            .collect();
        let artist = "copy https://open.spotify.com/artist/a1";
        assert_eq!(copied, [artist, &format!("copy {WIKI}"), artist]);
        pane.on_key(testing::key("Enter"));
        pane.on_key(testing::key("a"));
        pane.on_key(testing::key("o"));
        let spotify = "https://open.spotify.com/artist/a1";
        assert_eq!(browsed(), [spotify, WIKI]);
        assert_eq!(testing::opened(), [spotify]);
    }

    #[test]
    fn a_list_opened_from_a_page_returns_to_it() {
        let mut pane = playing(&[("Ann", ARTIST)]);
        kept(&[band()]);
        pane.on_key(testing::key("w"));
        let place = at(&pane, "on Spotify");
        click(&mut pane, place);
        assert_eq!(pane.screen.view, View::List);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Artist { .. })
        ));
        pane.on_key(testing::key("Esc"));
        assert_eq!((pane.screen.view, pane.page_uri()), (View::Info, ARTIST));
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Player);
        // A list opened otherwise goes back as before.
        pane.on_key(testing::key("b"));
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Player);
        assert!(Listing::load().source.is_some());
    }

    #[test]
    fn a_song_page_links_its_artists_and_album_and_scrolls() {
        let mut pane = playing(&[("Ann", ARTIST)]);
        let mut facts = vec![
            fact("Artist", "Ann", ARTIST),
            fact("Album", "First", "spotify:album:f"),
        ];
        facts.extend((0..50).map(|n| fact(&format!("F{n}"), "x", "")));
        let song = Page {
            uri: TRACK.to_owned(),
            title: "So Long".to_owned(),
            facts,
            problem: "musicbrainz.org: HTTP 503.".to_owned(),
            ..Page::default()
        };
        kept(&[song, band()]);
        pane.on_key(testing::key("g"));
        let place = at(&pane, "Ann");
        click(&mut pane, place);
        assert_eq!(pane.page_uri(), ARTIST);
        // Back from the artist is the song again, by the line of keys too.
        click(&mut pane, (3, 1));
        assert_eq!(pane.page_uri(), TRACK);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 3, 10));
        assert_eq!(pane.screen.page_top, 3);
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 3, 10));
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Up"));
        assert_eq!(pane.screen.page_top, 0);
        // Picking a link far down scrolls to it.
        pane.on_key(testing::key("Left"));
        at(&pane, "https://open.spotify.com/track/t");
        at(&pane, "HTTP 503");
        let place = {
            pane.on_key(testing::key("Right"));
            pane.on_key(testing::key("Right"));
            at(&pane, "First")
        };
        click(&mut pane, place);
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { .. })
        ));
        // Nothing kept yet.
        kept(&[]);
        pane.on_key(testing::key("Esc"));
        at(&pane, "looking…");
    }

    #[test]
    fn long_words_go_over_lines() {
        assert_eq!(lines("ab cd efghij k", 4), ["ab", "cd", "efgh", "ij k"]);
        assert_eq!(lines("", 4), [""]);
        assert_eq!(lines("日本", 1), ["日", "本"]);
    }
}

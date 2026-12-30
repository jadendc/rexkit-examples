//! Lists of things to play, and the search box above search results.

use super::chrome::accent_fill;
use super::menu::marks;
use super::{
    accent,
    chrome::{credits_on_tabs, TAB_ROW},
    columns, line,
    nav::{draw_page_header, over_back},
    recent,
    view::{count, visible},
    wrap, Mode, Spotify, View,
};
use crate::{
    api::{About, Found, Source, Tab},
    state::{Listing, ALL},
    thumbs::{self, Thumbs},
};
use rexkit_block::{
    widgets::{truncate, width, List},
    Frame, KeyEvent, MouseEvent, MouseKind, Span, Style,
};

/// The first row of the list.
const ROWS_FROM: u16 = 5;
/// From this width, and with this many lines, rows are two lines beside a small cover.
const COVERS_FROM_WIDTH: u16 = 60;
const COVERS_FROM_LINES: u16 = 8;
/// Where the text of such a row starts, after the cover and a space.
const TEXT_X: u16 = 3 + thumbs::COLUMNS + 1;

impl Spotify {
    /// The first row of the list, under the header of a playlist where there is one.
    pub(super) fn rows_from(&self) -> u16 {
        ROWS_FROM + self.header_rows()
    }

    /// The lines that the rows may take.
    fn lines(&self) -> u16 {
        // A line is left under the rows, for the credit or to part them from the bar.
        self.body().1.saturating_sub(self.rows_from() + 1)
    }

    /// The lines of each row: two, with a small cover, where there is room for several.
    pub(super) fn row_height(&self) -> u16 {
        let roomy = self.body().0 >= COVERS_FROM_WIDTH && self.lines() >= COVERS_FROM_LINES;
        if roomy && !crate::settings::get().compact {
            thumbs::ROWS
        } else {
            1
        }
    }

    /// The lines of the row at `n` of those that show, and the empty ones after it. An entry of
    /// the library's menu takes one line, and an empty one sets the playlists off from the menu.
    fn row_lines(&self, listing: &Listing, rows: &[usize], n: usize) -> (u16, u16) {
        let tall = self.row_height();
        let menu = |n: usize| listing.rows[rows[n]].kind.is_empty();
        if tall == 1 || !menu(n) {
            return (tall, 0);
        }
        (1, u16::from(n + 1 < rows.len() && !menu(n + 1)))
    }

    /// How many rows show, as they are scrolled now.
    pub(super) fn page(&self) -> usize {
        let listing = self.listing();
        self.page_of(&listing, &visible(&listing, &self.screen))
    }

    /// The most rows whose lines fit. A larger page only adds rows to a smaller one.
    fn page_of(&self, listing: &Listing, rows: &[usize]) -> usize {
        let lines = self.lines();
        if rows.is_empty() {
            return usize::from(lines / self.row_height()).max(1);
        }
        let fits = |page: &usize| {
            let shown = self.screen.list.visible(rows.len(), *page);
            let last = shown.end - 1;
            let used = shown.map(|n| {
                let (own, after) = self.row_lines(listing, rows, n);
                own + if n == last { 0 } else { after }
            });
            used.sum::<u16>() <= lines
        };
        let most = rows.len().min(usize::from(lines));
        (1..=most).take_while(fits).last().unwrap_or(1)
    }

    /// The addresses of the small covers that the list and the bar under it show.
    pub(super) fn list_thumbs<'a>(&'a self, listing: &'a Listing) -> Vec<&'a str> {
        let mut urls: Vec<&str> = self.bar_thumb().into_iter().collect();
        if self.view_hidden() {
            return urls;
        }
        urls.extend(self.header_cover(listing));
        if self.row_height() > 1 {
            let rows = visible(listing, &self.screen);
            let page = self.page_of(listing, &rows);
            let shown = self.screen.list.visible(rows.len(), page);
            urls.extend(shown.map(|at| listing.rows[rows[at]].image.as_str()));
        }
        urls
    }

    /// Draws a row of two lines: its small cover, its title and, below, who it is by. Where the
    /// picture isn't kept, a dim square holds its place.
    pub(super) fn draw_song(
        frame: &mut Frame,
        y: u16,
        found: &Found,
        (thumbs, pictures): (&Thumbs, bool),
        title_style: Option<Style>,
        under_style: Option<Style>,
    ) {
        let cells = usize::from(frame.width.saturating_sub(TEXT_X + 1));
        let (title, under) = columns::two_lines(found, cells);
        let dim = Style::plain().dim();
        frame.print_styled(TEXT_X, y, title, title_style.unwrap_or_default());
        let under_style = under_style.unwrap_or_else(|| dim.clone());
        frame.print_styled(TEXT_X, y + 1, under, under_style);
        // Devices have no picture to wait for.
        if found.kind != "device" && !thumbs.draw(frame, 3, y, &found.image, pictures) {
            for y in y..y + thumbs::ROWS {
                frame.print_styled(3, y, "░░░░", dim.clone());
            }
        }
    }

    /// Shows an empty search box.
    pub(super) fn search(&mut self) {
        self.show(View::List);
        self.screen.mode = Mode::Search;
        self.screen.trail.clear();
        self.screen.tab = Tab::default();
        self.screen.recent_at = 0;
        self.unsorted();
        self.new_listing(Listing::default());
    }

    /// Shows `source`, and asks Spotify for its rows.
    pub(super) fn open(&mut self, source: Source) {
        self.show(View::List);
        // A list opened anew is not one from a page.
        let depth = self.screen.trail.len();
        if self.screen.returns.is_some_and(|at| depth <= at) {
            self.screen.returns = None;
        }
        self.screen.trail.push(source);
        self.load_top();
    }

    /// Loads the list that is last on the trail.
    pub(super) fn load_top(&mut self) {
        self.load_until(0);
    }

    /// Loads it, with the pages up to row `until`.
    pub(super) fn load_until(&mut self, until: usize) {
        let Some(source) = self.screen.trail.last().cloned() else {
            return;
        };
        self.screen.list = List::default();
        self.screen.added.clear();
        self.unsorted();
        if let Source::Search { query, tab } = &source {
            // Setting it moves the cursor, so not for what only differs in spaces.
            if self.screen.input.text().trim() != query {
                self.screen.input.set(query.clone());
            }
            self.screen.tab = *tab;
        }
        // Loading already, so that `load_rows` has nothing to write.
        self.new_listing(Listing {
            source: Some(source.clone()),
            loading: true,
            until,
            ..Listing::default()
        });
        self.ask_for_rows(&source, 0);
    }

    fn back(&mut self) {
        self.screen.trail.pop();
        if self.screen.returns == Some(self.screen.trail.len()) {
            self.go_back();
        } else if self.screen.trail.is_empty() || matches!(self.screen.mode, Mode::Search) {
            self.screen.trail.clear();
            self.show(View::Player);
        } else {
            self.load_top();
        }
    }

    pub(super) fn load_rows(&mut self, source: &Source, offset: u32) {
        // Saved first, so that a second key doesn't ask again.
        self.update_listing(|listing| listing.loading = true);
        self.ask_for_rows(source, offset);
    }

    fn ask_for_rows(&mut self, source: &Source, offset: u32) {
        let generation = self.listing().generation.to_string();
        if let Ok(source) = serde_json::to_string(source) {
            self.start(&["list", &source, &offset.to_string(), &generation]);
        }
    }

    /// Asks for more rows once the last one is selected.
    fn load_more(&mut self, listing: &Listing) {
        if self.screen.reordered() && listing.rows.len() >= ALL {
            return;
        }
        let at_end = self.screen.list.selected + 1 >= visible(listing, &self.screen).len();
        if let (true, false, Some(source), Some(next)) =
            (at_end, listing.loading, &listing.source, listing.next)
        {
            self.load_rows(source, next);
        }
    }

    pub(super) fn draw_list(&self, frame: &mut Frame) {
        let page_header = self.is_page();
        if !page_header {
            self.draw_tabs(frame);
        }
        let dim = Style::plain().dim();
        let cells = usize::from(frame.width.saturating_sub(4));
        let listing = self.listing();

        let typing = !matches!(self.screen.mode, Mode::Browse);
        let help = self.hints(listing.source.as_ref());
        // A page has its keys where the tabs' screens have their title.
        let title = self.title(&listing, cells);
        let hints_row = if page_header {
            let title: String = title.into_iter().map(|span| span.text).collect();
            draw_page_header(frame, &title, &format!("esc back · {help}"));
            None
        } else {
            frame.print(3, TAB_ROW + 1, title);
            Some(TAB_ROW + 2)
        };

        let rows = visible(&listing, &self.screen);
        let search = matches!(listing.source, None | Some(Source::Search { .. }));
        let empty = listing.rows.is_empty();
        let status = self.status(&listing, rows.len());
        // A long note, such as a link that could not be copied, takes the row of the hints too.
        match status.as_deref() {
            Some([one]) if width(&one.text) > cells => {
                let (first, rest) = wrap(&one.text, cells);
                line(frame, 3, 3, first, dim.clone());
                line(frame, 3, 4, rest, dim.clone());
            }
            _ => {
                if let Some(row) = hints_row {
                    line(frame, 3, row, help, dim.clone());
                }
                match status {
                    Some(status) => frame.print(3, 4, status),
                    None if search => frame.print(3, 4, self.tab_bar(cells)),
                    None => {}
                }
            }
        }
        let rows_from = self.rows_from();
        if rows_from > ROWS_FROM {
            self.draw_header(frame, &listing, ROWS_FROM);
        }
        if listing.source.is_none() {
            self.draw_recent(frame, rows_from);
        }
        // Where the rows would be. The type tabs of a search stay, to look for another.
        if empty && listing.source.is_some() && !listing.loading && listing.problem.is_none() {
            let says = if search {
                "Nothing here."
            } else {
                "Nothing here. / searches."
            };
            line(frame, 3, rows_from, says, dim.clone());
        }

        let page = self.page_of(&listing, &rows);
        let shown = self.screen.list.visible(rows.len(), page);
        // The list may have become shorter.
        let selected = self.screen.list.selected.min(rows.len().saturating_sub(1));
        let playing = self.uri();
        let tall = self.row_height();
        let covers = (tall > 1).then(|| (self.thumbs(), self.marks_pictures()));
        let mut below = rows_from;
        for at in shown {
            let row = below;
            let (own, after) = self.row_lines(&listing, &rows, at);
            below += own + after;
            let found = &listing.rows[rows[at]];
            let mark = self.row_mark(found, playing);
            // A pin is marked, but its row stays as the others.
            let plays = mark == Some("▸");
            if let Some(mark) = mark {
                frame.print_styled(1, row, mark, Style::plain().fg(accent()));
            }
            let selects = !typing && at == selected;
            let style = if selects {
                Some(accent_fill())
            } else {
                plays.then(|| Style::plain().fg(accent()))
            };
            // The library's menu has no covers, and starts where they do.
            if selects && found.uri.starts_with("spotify:") && marks(None).1 == "⋯" {
                let x = frame.width.saturating_sub(1);
                frame.print_styled(x, row, "⋯", Style::plain().fg(accent()));
            }
            let cover = covers.as_ref().filter(|_| !found.kind.is_empty());
            if let Some((thumbs, pictures)) = cover {
                // Only the selection colors the second line.
                let under = style.clone().filter(|_| selects);
                Self::draw_song(frame, row, found, (thumbs, *pictures), style, under);
            } else {
                let text = columns::row(found, frame.width);
                let style = style.unwrap_or_default();
                frame.print_styled(3, row, truncate(&text, cells), style);
            }
        }

        // Where the row of the tabs has no room to say it.
        if page_header || !credits_on_tabs(frame.width) {
            line(
                frame,
                3,
                frame.height.saturating_sub(1),
                "Content from Spotify",
                dim,
            );
        }
    }

    /// The keys that work here.
    const fn hints(&self, source: Option<&Source>) -> &'static str {
        match (&self.screen.mode, source) {
            (Mode::Search, _) => "enter search · tab type · esc back",
            (_, None) => "enter search · x forget · ? help",
            (Mode::Filter, _) => "enter keeps · esc clears",
            (_, Some(Source::Devices)) => "enter play here · ? help",
            (_, Some(Source::AddTo { .. })) => "enter add · ? help",
            (_, Some(Source::Library)) => "enter open · c new · ? help",
            (_, Some(Source::Playlist { .. })) => "enter play · x remove · ? help",
            _ => "enter play · ? help",
        }
    }

    /// What goes above the rows. `None` when there is nothing to say.
    fn status(&self, listing: &Listing, shown: usize) -> Option<Vec<Span>> {
        let dim = Style::plain().dim();
        let text = |text: &str| Some(vec![Span::styled(text, dim.clone())]);
        if matches!(self.screen.mode, Mode::Filter) {
            let mut spans = vec![Span::styled("filter: ", Style::plain().fg(accent()))];
            let (rows, at) = self.screen.filter.rows(usize::MAX);
            spans.extend(rows.into_iter().nth(at).unwrap_or_default());
            let loading = if listing.loading {
                " · loading…"
            } else {
                ""
            };
            let count = format!(" · {}{loading}", count(listing, shown));
            spans.push(Span::styled(count, dim));
            return Some(spans);
        }
        match listing {
            Listing { source: None, .. } => None,
            Listing { loading: true, .. } => text("loading…"),
            Listing {
                problem: Some(problem),
                ..
            } => text(problem),
            Listing { rows, .. } if rows.is_empty() => None,
            Listing {
                note: Some(note), ..
            } => text(note),
            _ if self.screen.reordered() => text(&self.summary(listing, shown)),
            _ => None,
        }
    }

    /// The first line: the search box, or what the list is of.
    fn title(&self, listing: &Listing, cells: usize) -> Vec<Span> {
        let green = Style::plain().fg(accent());
        let name = match &listing.source {
            Some(Source::Library) => "Your library",
            Some(Source::Liked) => "Liked Songs",
            Some(Source::SavedAlbums) => "Saved albums",
            Some(Source::FollowedArtists) => "Followed artists",
            Some(Source::Recent) => "Recently played",
            Some(Source::TopSongs) => "Your top songs",
            Some(Source::TopArtists) => "Your top artists",
            Some(Source::Episodes) => "Saved episodes",
            Some(Source::Podcasts) => "Podcasts",
            Some(Source::Audiobooks) => "Audiobooks",
            Some(Source::AddTo { .. }) => "Add to which playlist?",
            Some(Source::Queue) => "Up next",
            Some(Source::Devices) => "Devices",
            Some(
                Source::Playlist { name, .. }
                | Source::Album { name, .. }
                | Source::Artist { name, .. }
                | Source::Podcast { name, .. }
                | Source::Audiobook { name, .. },
            ) => name,
            Some(Source::Search { .. }) | None => {
                let mut title = vec![Span::styled("Search: ", green)];
                if matches!(self.screen.mode, Mode::Search) {
                    // Shows the row with the cursor, so a long search scrolls.
                    let (rows, at) = self.screen.input.rows(cells.saturating_sub(8).max(1));
                    title.extend(rows.into_iter().nth(at).unwrap_or_default());
                } else {
                    title.push(Span::raw(self.screen.input.text()));
                }
                return title;
            }
        };
        let year = match (&listing.source, &listing.about) {
            (
                Some(Source::Album { .. }),
                Some(About {
                    year: Some(year), ..
                }),
            ) => format!(" · {year}"),
            _ => String::new(),
        };
        let hidden = match listing.hidden {
            0 => String::new(),
            hidden => format!(" · {hidden} explicit hidden"),
        };
        let year = year + &hidden;
        let name = truncate(name, cells.saturating_sub(width(&year)));
        vec![Span::styled(name + &year, green)]
    }

    /// Whether `what` was asked for twice in a row. The first time, says so.
    pub(super) fn confirmed(&mut self, armed: Option<&str>, what: &str, says: &str) -> bool {
        if armed == Some(what) {
            return true;
        }
        self.screen.armed = Some(what.to_owned());
        self.update_listing(|listing| listing.note = Some(says.to_owned()));
        false
    }

    /// Takes back what was armed, and clears the note, which hides the tabs and the sort. Also keeps the selection on a row, because the
    /// list may have become shorter.
    pub(super) fn disarm(&mut self) -> Option<String> {
        let armed = self.screen.armed.take();
        if armed.is_some() || self.listing().note.is_some() {
            self.update_listing(|listing| listing.note = None);
        }
        let count = visible(&self.listing(), &self.screen).len();
        if count > 0 {
            self.screen.list.settle(count, self.page());
        }
        armed
    }

    pub(super) fn list_key(&mut self, event: &KeyEvent) {
        // Any other key takes back what was armed.
        let armed = self.disarm();
        let searching = matches!(self.screen.mode, Mode::Search);
        match event.key.as_str() {
            "Esc" => self.back(),
            "Enter" if searching => self.submit_search(),
            "Down" if searching => self.screen.mode = Mode::Browse,
            _ if searching => {
                self.screen.input.on_key(event);
            }
            "/" => self.search(),
            key if self.row_key(key, armed.as_deref()) => {}
            _ => {
                let listing = self.listing();
                let (count, page) = (visible(&listing, &self.screen).len(), self.page());
                self.screen.list.on_key(event, count, page);
                // Other rows may fit where the selection is now.
                let page = self.page();
                self.screen.list.settle(count, page);
                self.load_more(&listing);
            }
        }
    }

    /// The menu's button of the selected row, and the album under a title.
    fn click_in_row(
        &mut self,
        listing: &Listing,
        rows: &[usize],
        n: usize,
        event: &MouseEvent,
    ) -> bool {
        if n == self.screen.list.selected && self.over_row_menu(event.x) {
            self.row_menu();
            return true;
        }
        let found = &listing.rows[rows[n]];
        if self.row_height() < 2 || !found.album_uri.starts_with("spotify:album:") {
            return false;
        }
        // Only the second line of a row has it.
        let second = (0..n)
            .skip(
                self.screen
                    .list
                    .visible(rows.len(), self.page_of(listing, rows))
                    .start,
            )
            .map(|before| {
                let (own, after) = self.row_lines(listing, rows, before);
                own + after
            })
            .sum::<u16>()
            + self.rows_from()
            + 1;
        let cells = usize::from(self.body().0.saturating_sub(TEXT_X + 1));
        let under = columns::two_lines(found, cells).1;
        let Some(at) = under.find(&found.album).filter(|_| !found.album.is_empty()) else {
            return false;
        };
        let from = usize::from(TEXT_X) + width(&under[..at]);
        let over = (from..from + width(&found.album)).contains(&usize::from(event.x));
        if event.y != second || !over {
            return false;
        }
        self.open_from(Source::Album {
            uri: found.album_uri.clone(),
            name: found.album.clone(),
        });
        true
    }

    /// Opens the menu for the right button: of the row under it, or of the song that plays.
    pub(super) fn right_click(&mut self, event: &MouseEvent) -> bool {
        if self.screen.menu.is_some() || self.screen.help {
            return false;
        }
        if event.y >= self.footer_top() {
            self.playing_menu(false);
            return true;
        }
        match self.screen.view {
            View::Player => self.playing_menu(false),
            View::List => {
                let left = MouseEvent {
                    button: None,
                    ..event.clone()
                };
                let listing = self.listing();
                let rows = visible(&listing, &self.screen);
                let page = self.page_of(&listing, &rows);
                let mut top = self.rows_from();
                let hit = self.screen.list.visible(rows.len(), page).find(|&n| {
                    let (own, after) = self.row_lines(&listing, &rows, n);
                    let hit = (top..top + own).contains(&left.y);
                    top += own + after;
                    hit
                });
                match hit {
                    Some(n) => {
                        self.screen.list.selected = n;
                        self.row_menu();
                    }
                    None => return false,
                }
            }
            View::Lyrics | View::Info | View::Settings => return false,
        }
        true
    }

    pub(super) fn list_mouse(&mut self, event: &MouseEvent) {
        let listing = self.listing();
        let rows = visible(&listing, &self.screen);
        let (count, page) = (rows.len(), self.page_of(&listing, &rows));
        if self.is_page() && over_back(event) {
            return self.back();
        }
        if self.header_mouse(event) || self.recent_mouse(event) {
            return;
        }
        let rows_from = self.rows_from();
        // `List` counts a line for each row, so says which row the line is of.
        let mut at = event.clone();
        if at.y >= rows_from {
            let mut top = rows_from;
            let row = self.screen.list.visible(count, page).position(|n| {
                let (own, after) = self.row_lines(&listing, &rows, n);
                let hit = (top..top + own).contains(&event.y);
                top += own + after;
                hit
            });
            if let Some(row) = row.filter(|_| event.kind == MouseKind::Down) {
                let shown = self.screen.list.visible(count, page).nth(row);
                if shown.is_some_and(|n| self.click_in_row(&listing, &rows, n, event)) {
                    return;
                }
            }
            // Past the page is no row.
            at.y = rows_from + u16::try_from(row.unwrap_or(page)).unwrap_or(0);
        } else if at.y >= ROWS_FROM {
            // A click on the header is on no row.
            at.y = 0;
        }
        if self.screen.list.on_mouse(&at, rows_from, count, page) {
            self.choose();
            return;
        }
        // Scrolled, so other rows may fit.
        let page = self.page_of(&listing, &rows);
        self.screen.list.settle(count, page);
        self.load_more(&listing);
    }

    fn submit_search(&mut self) {
        if !self.screen.input.text().trim().is_empty() {
            self.screen.mode = Mode::Browse;
            recent::keep(self.screen.input.text().trim());
            self.load_search();
        }
    }

    /// Loads what was typed, for the type of the tab. It goes on the trail, so that Esc comes back
    /// to it from what is opened there.
    pub(super) fn load_search(&mut self) {
        let query = self.screen.input.text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        let tab = self.screen.tab;
        self.screen.trail = vec![Source::Search { query, tab }];
        self.load_top();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ACCENT;
    use crate::testing;
    use rexkit_block::{MouseKind, RexBlock};

    fn open_with(pane: &mut Spotify, source: Source, names: &[&str]) {
        pane.open(source);
        let row = |name: &&str| Found {
            kind: "playlist".to_owned(),
            name: (*name).to_owned(),
            uri: format!("spotify:playlist:{name}"),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = names.iter().map(row).collect();
        });
    }

    #[test]
    fn a_note_goes_when_what_was_armed_is_taken_back() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Library, &["a"]);
        pane.on_key(testing::key("f"));
        assert!(testing::screen(&pane).contains("Press f again"));
        pane.on_key(testing::key("Down"));
        assert_eq!(Listing::load().note, None);
    }

    #[test]
    fn a_note_goes_at_the_next_key_or_click() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "q", "Enter"]);
        let noted = || {
            Listing::update(|listing| {
                listing.loading = false;
                listing.rows = vec![Found::default()];
                listing.note = Some("Saved to your library.".to_owned());
            });
        };
        for key in ["Down", "s", "v", "Tab", "?"] {
            noted();
            pane.on_key(testing::key(key));
            assert_eq!(Listing::load().note, None, "{key}");
            press(&mut pane, &["Esc"]);
            pane.screen.view = View::List;
            pane.screen.mode = Mode::Browse;
        }
        for kind in [MouseKind::Down, MouseKind::ScrollDown] {
            noted();
            pane.on_mouse(testing::mouse(MouseKind::Up, 3, 2));
            assert!(Listing::load().note.is_some());
            pane.on_mouse(testing::mouse(kind, 3, 2));
            assert_eq!(Listing::load().note, None);
        }
    }

    #[test]
    fn a_long_note_takes_two_rows() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Liked, &["a"]);
        let url = "https://open.spotify.com/track/4uLU6hMCjmi75M1A2tKUQC";
        Listing::update(|listing| listing.note = Some(format!("Copy failed: {url}")));
        let mut frame = Frame::new(60, 24);
        pane.render(&mut frame);
        let at = |y| {
            let op = frame.ops.iter().find(|op| op.y == y);
            op.map(|op| {
                op.spans
                    .iter()
                    .map(|span| span.text.clone())
                    .collect::<String>()
            })
        };
        assert_eq!(at(3).as_deref(), Some("Copy failed:"));
        assert_eq!(at(4).as_deref(), Some(url));
    }

    #[test]
    fn tab_while_typing_leaves_the_text_and_cursor() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "q", "Space", "Tab", "a"]);
        assert_eq!(pane.screen.input.text(), "q a");
        press(&mut pane, &["Left", "Left", "Tab", "b"]);
        assert_eq!(pane.screen.input.text(), "qb a");
    }

    #[test]
    fn a_second_enter_does_not_add_the_song_again() {
        let mut pane = testing::pane();
        let source = Source::AddTo {
            uri: "spotify:track:1".to_owned(),
        };
        open_with(&mut pane, source, &["a"]);
        pane.on_key(testing::key("Enter"));
        pane.on_key(testing::key("Enter"));
        let added = testing::started()
            .into_iter()
            .filter(|words| words[0] == "add");
        assert_eq!(added.count(), 1);
    }

    #[test]
    fn a_shorter_list_keeps_a_selected_row() {
        let mut pane = testing::pane();
        let source = Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
        };
        open_with(&mut pane, source, &["a", "b"]);
        // As after removing the last row.
        pane.screen.list.selected = 2;
        pane.on_key(testing::key("["));
        assert_eq!(pane.screen.list.selected, 0);
        assert_eq!(Listing::load().rows[0].name, "b");
    }

    #[test]
    fn typing_a_search_keeps_its_letters_and_survives_a_restart() {
        let mut block = testing::pane();
        block.screen.view = View::List;
        block.screen.mode = Mode::Search;
        for key in ["n", "p", "Space", "d"] {
            block.on_key(KeyEvent {
                key: key.to_owned(),
                ctrl: false,
                alt: false,
                shift: false,
            });
        }
        let mut again = Spotify::load();
        again.on_init(block.save_state());
        assert_eq!(again.screen.input.text(), "np d");
        assert!(matches!(again.screen.mode, Mode::Search));
    }

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn drawn(pane: &Spotify, columns: u16) -> String {
        let mut frame = Frame::new(columns, 24);
        pane.render(&mut frame);
        frame
            .ops
            .iter()
            .flat_map(|op| op.spans.iter().map(|span| span.text.as_str()))
            .collect()
    }

    #[test]
    fn an_album_shows_its_year_and_credits_spotify() {
        let mut pane = testing::pane();
        let source = Source::Album {
            uri: "spotify:album:a".to_owned(),
            name: "Name".to_owned(),
        };
        open_with(&mut pane, source, &["x"]);
        Listing::update(|listing| {
            listing.about = Some(About {
                year: Some(1997),
                ..About::default()
            });
        });
        let text = testing::screen(&pane);
        assert!(text.contains("Name · 1997"));
        assert!(text.contains("Content from Spotify") && !text.contains("SPOTIFY FREE"));
        // Under the list where the tabs have no room for it.
        assert!(drawn(&pane, 50).contains("Content from Spotify"));
        assert!(drawn(&pane, 44).contains("Content from Spotify"));
        let narrow = drawn(&pane, 40);
        assert!(narrow.ends_with("Spotify") && !narrow.contains("[GET"));
    }

    #[test]
    fn each_list_has_its_name_and_hints() {
        let mut pane = testing::pane();
        let named = |name: &str| (format!("spotify:x:{name}"), name.to_owned());
        let (uri, name) = named("Mine");
        for (source, title, hint) in [
            (Source::Library, "Your library", "c new"),
            (Source::Liked, "Liked Songs", "enter play"),
            (Source::SavedAlbums, "Saved albums", "? help"),
            (Source::FollowedArtists, "Followed artists", "? help"),
            (Source::Recent, "Recently played", "? help"),
            (Source::TopSongs, "Your top songs", "? help"),
            (Source::TopArtists, "Your top artists", "? help"),
            (Source::Episodes, "Saved episodes", "? help"),
            (Source::Podcasts, "Podcasts", "? help"),
            (Source::Audiobooks, "Audiobooks", "? help"),
            (Source::Queue, "Up next", "? help"),
            (Source::Devices, "Devices", "enter play here"),
            (
                Source::AddTo { uri: uri.clone() },
                "Add to which playlist?",
                "enter add",
            ),
            (Source::Playlist { uri, name }, "Mine", "x remove"),
        ] {
            pane.open(source);
            let text = testing::screen(&pane);
            assert!(text.contains(title) && text.contains(hint), "{text}");
        }
    }

    #[test]
    fn says_what_the_list_is_doing() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Liked, &[]);
        assert!(testing::screen(&pane).contains("Nothing here."));
        Listing::update(|listing| listing.problem = Some("broken".to_owned()));
        assert!(testing::screen(&pane).contains("broken"));
        Listing::update(|listing| listing.loading = true);
        assert!(testing::screen(&pane).contains("loading…"));
        open_with(&mut pane, Source::Liked, &["a"]);
        Listing::update(|listing| listing.note = Some("Saved.".to_owned()));
        assert!(testing::screen(&pane).contains("Saved."));
    }

    /// The library's menu of nine, and playlists under it.
    fn library(columns: u16, height: u16) -> Spotify {
        let mut pane = testing::pane();
        pane.open(Source::Library);
        let row = |number: usize| Found {
            kind: if number < 9 { "" } else { "playlist" }.to_owned(),
            name: format!("Row {number:02}"),
            uri: format!("spotify:playlist:{number}"),
            opens: (number < 9).then_some(Source::Liked),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = (0..30).map(row).collect();
        });
        pane.on_resize(columns, height);
        pane
    }

    /// The line and number of each row that is drawn, and whether it is filled.
    fn shown(pane: &Spotify) -> Vec<(u16, usize, bool)> {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let row = |op: &rexkit_block::DrawOp| {
            let text = &op.spans.first()?.text;
            let number = text.split("Row ").nth(1)?.get(..2)?.parse().ok()?;
            let style = op.spans[0].style.as_ref();
            let filled = style.and_then(|style| style.bg.as_deref()) == Some(ACCENT);
            Some((op.y, number, filled))
        };
        frame.ops.iter().filter_map(row).collect()
    }

    #[test]
    fn menu_entries_take_one_line_and_playlists_two() {
        let pane = library(100, 30);
        let lines: Vec<(u16, usize)> = shown(&pane).iter().map(|row| (row.0, row.1)).collect();
        // Nine entries, an empty line, and playlists of two lines down to the end.
        let menu = (0..9).map(|n| (ROWS_FROM + u16::try_from(n).unwrap_or(0), n));
        let playlists = (0..7).map(|n| (15 + 2 * u16::try_from(n).unwrap_or(0), 9 + n));
        assert_eq!(lines, menu.chain(playlists).collect::<Vec<_>>());
        assert_eq!(pane.page(), 16);
        // Only one line of an entry is filled.
        let text = testing::screen(&pane);
        assert_eq!(text.matches("▸ Row 00").count(), 1);
        let mut frame = Frame::new(100, 30);
        pane.render(&mut frame);
        let filled = frame.ops.iter().filter(|op| {
            let style = op.spans[0].style.as_ref();
            op.y >= ROWS_FROM && style.and_then(|style| style.bg.as_deref()) == Some(ACCENT)
        });
        assert_eq!(filled.map(|op| op.y).collect::<Vec<_>>(), [ROWS_FROM]);
        // The entries start where the covers do, and their highlight ends where a song's does.
        let at = |y| frame.ops.iter().find(|op| op.y == y && op.x == 3);
        assert!(at(ROWS_FROM).is_some_and(|op| width(&op.spans[0].text) == 96));
        assert!(at(15).is_some_and(|op| op.spans[0].text.starts_with('░')));
    }

    #[test]
    fn a_click_finds_the_row_among_those_of_one_and_two_lines() {
        for (y, chosen) in [
            (5, Some(0)),
            (13, Some(8)),
            (15, Some(9)),
            (16, Some(9)),
            (17, Some(10)),
        ]
        .into_iter()
        .chain([(14, None), (29, None)])
        {
            let mut pane = library(100, 30);
            pane.on_mouse(testing::mouse(MouseKind::Down, 10, y));
            let opened = pane.screen.trail.len() > 1;
            assert_eq!(opened, chosen.is_some(), "{y}");
            if let Some(number) = chosen {
                let expected = if number < 9 {
                    Source::Liked
                } else {
                    Source::Playlist {
                        uri: format!("spotify:playlist:{number}"),
                        name: format!("Row {number:02}"),
                    }
                };
                assert_eq!(pane.screen.trail.last(), Some(&expected), "{y}");
            }
        }
    }

    #[test]
    fn the_selection_stays_on_screen_while_scrolling() {
        // Two lines, two lines with no room for much, and one line.
        for (columns, height) in [(100, 30), (80, 18), (80, 12), (40, 30)] {
            let mut pane = library(columns, height);
            let end = height - 1 - pane.bar_rows(pane.size);
            let check = |pane: &Spotify| {
                let rows = shown(pane);
                let selected = pane.screen.list.selected;
                assert!(
                    rows.iter().any(|row| row.1 == selected && row.2),
                    "{columns}x{height} {selected}: {rows:?}"
                );
                assert!(rows.iter().all(|row| row.0 < end), "{rows:?}");
                assert_eq!(rows.len(), pane.page());
            };
            let down = std::iter::repeat_n("Down", 30);
            let up = std::iter::repeat_n("Up", 30);
            let pages = ["Pagedown", "Pagedown", "Pageup", "End", "Pageup", "Home"];
            for key in down.chain(up).chain(pages) {
                pane.on_key(testing::key(key));
                check(&pane);
            }
            for kind in [MouseKind::ScrollDown; 11]
                .into_iter()
                .chain([MouseKind::ScrollUp; 11])
            {
                pane.on_mouse(testing::mouse(kind, 10, ROWS_FROM));
                check(&pane);
            }
        }
        // In one line each there is no empty one.
        let lines: Vec<u16> = shown(&library(40, 30)).iter().map(|row| row.0).collect();
        assert_eq!(lines, (ROWS_FROM..29).collect::<Vec<_>>());
    }

    #[test]
    fn the_wheel_and_clicks_reach_the_rows() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Library, &["a", "b"]);
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 3, ROWS_FROM));
        assert_eq!(pane.screen.list.selected, 1);
        pane.on_mouse(testing::mouse(MouseKind::Down, 3, ROWS_FROM));
        assert!(testing::screen(&pane).contains('a'));
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Playlist { .. })
        ));
    }

    #[test]
    fn the_last_row_asks_for_more() {
        let mut pane = testing::pane();
        open_with(&mut pane, Source::Liked, &["a"]);
        Listing::update(|listing| listing.next = Some(50));
        press(&mut pane, &["Down"]);
        assert_eq!(testing::started().len(), 2);
        assert_eq!(testing::started()[1][2], "50");
    }

    #[test]
    fn esc_returns_from_an_album_to_the_search_that_found_it() {
        let mut pane = testing::pane();
        press(&mut pane, &["/", "Enter", "q", "Enter"]);
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![Found {
                kind: "album".to_owned(),
                uri: "spotify:album:a".to_owned(),
                ..Found::default()
            }];
        });
        press(&mut pane, &["Enter", "Esc"]);
        assert!(matches!(
            Listing::load().source,
            Some(Source::Search { .. })
        ));
        press(&mut pane, &["Esc"]);
        assert_eq!(pane.screen.view, View::Player);
    }
}

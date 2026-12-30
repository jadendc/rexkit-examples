//! The songs around the one that plays, under the player where a tall pane would be blank.
//!
//! They are those of the playlist, album or Liked Songs, in its own order, so that the ones before
//! can be gone back to. With shuffle off the ones after follow in the same order, and where it ends
//! a line says so. With shuffle on that order isn't what plays, so the queue follows instead, under
//! a heading of its own. Without a playlist there is only the queue.
//!
//! The wheel or `j` and `k` scroll until another song plays. It is asked for only when another song
//! plays, a pane is opened or the queue was changed, and only by a player with room to show it.

use super::{accent, columns, line, Spotify, View};
use crate::{
    api::{Found, Playback, Window},
    background::{self, MOST, UP_NEXT},
    state::UpNext,
    store::{self, now_ms},
    thumbs,
};
use rexkit_block::{widgets::width, Frame, Style};

/// From this width, songs may have small covers.
const COVERS_FROM_WIDTH: u16 = 60;
/// With fewer lines, nothing shows.
const FEWEST: u16 = 3;
/// With this few items left below the first one shown, the next page is asked for.
const NEARLY: usize = 12;
/// The most songs that a click has played one after another.
const SENT: usize = 30;

/// Where a song stands to the one that plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Before,
    Now,
    Next,
    /// Past the end of the playlist or album, so not part of it.
    Beyond,
}

pub(super) enum Item {
    Song(Place, Box<Found>),
    /// The line under the last song.
    End(&'static str),
    /// The heading of the queue, where it doesn't go on in the order above.
    Shuffled,
}

/// The part of the timeline that shows.
pub(super) struct Section {
    /// The row of the heading.
    pub(super) top: u16,
    /// Whether songs take two lines, with a small cover.
    two: bool,
    items: Vec<Item>,
    name: String,
    /// Whether the songs above the one that plays are in an order that shuffle leaves.
    shuffled: bool,
    /// The items that show, each with its row.
    shown: Vec<(u16, usize)>,
    /// The first item shown unscrolled, and the last that may be scrolled to the top.
    start: usize,
    furthest: usize,
}

impl Section {
    /// Says whose the songs at the top are, where they aren't what comes next.
    fn heading(&self) -> String {
        let first = self.shown.first().map(|&(_, at)| &self.items[at]);
        if self.shuffled && matches!(first, Some(Item::Song(Place::Before, _))) {
            format!("Earlier in {}", self.name)
        } else {
            "Queue".to_owned()
        }
    }

    fn height(&self, at: usize) -> u16 {
        match self.items[at] {
            Item::Song(..) if self.two => thumbs::ROWS,
            _ => 1,
        }
    }

    /// The first row below it.
    fn end(&self) -> u16 {
        let last = self.shown.last();
        last.map_or(self.top + 1, |&(y, at)| y + self.height(at))
    }

    /// The addresses of the small covers that show.
    pub(super) fn covers(&self) -> Vec<&str> {
        let image = |&(_, at): &(u16, usize)| match &self.items[at] {
            Item::Song(_, found) if self.two => Some(found.image.as_str()),
            _ => None,
        };
        self.shown.iter().filter_map(image).collect()
    }
}

/// A song as shown: with its place in the playlist, and the cover of the album that plays.
fn numbered(found: &Found, number: bool, width: u16, image: &str) -> Box<Found> {
    let mut found = found.clone();
    if number && width >= columns::NARROW {
        found.name = format!("{}. {}", found.at + 1, found.name);
    }
    if found.image.is_empty() {
        image.clone_into(&mut found.image);
    }
    Box::new(found)
}

/// The window, if it is of what plays and has the song.
fn around<'a>(next: &'a UpNext, playing: &Playback) -> Option<&'a Window> {
    let window = &next.window;
    let held = window
        .rows
        .iter()
        .any(|row| row.at == window.at && row.uri == playing.uri);
    (held && (playing.context.is_empty() || playing.context == window.context)).then_some(window)
}

/// What shows, from the top: the songs before the one that plays, it, and those after.
fn items(next: &UpNext, playing: &Playback, width: u16) -> Vec<Item> {
    let window = around(next, playing);
    let album = window.filter(|window| window.context.starts_with("spotify:album:"));
    let image = album.map_or("", |_| playing.thumb.as_str());
    let shuffled = playing.shuffle;
    let song =
        |place, found: &Found, number| Item::Song(place, numbered(found, number, width, image));
    let mut items = Vec::new();
    let rows = window.map_or(&[][..], |window| &window.rows);
    let at = window.map_or(0, |window| window.at);
    for row in rows.iter().filter(|row| row.at < at) {
        items.push(song(Place::Before, row, true));
    }
    match rows.iter().find(|row| row.at == at) {
        Some(row) => items.push(song(Place::Now, row, !shuffled)),
        None => items.push(Item::Song(Place::Now, Box::new(background::found(playing)))),
    }
    let queue = || next.rows.iter().map(|row| song(Place::Next, row, false));
    let Some(window) = window else {
        items.extend(queue());
        return items;
    };
    if shuffled {
        if !next.rows.is_empty() {
            items.push(Item::Shuffled);
            items.extend(queue());
        }
        return items;
    }
    for row in rows.iter().filter(|row| row.at > at) {
        items.push(song(Place::Next, row, true));
    }
    // Only where the last song is in sight, and playing doesn't go around one.
    let whole = rows.last().is_some_and(|last| last.at + 1 == window.total);
    if whole && playing.repeat != "track" {
        let repeats = playing.repeat == "context";
        // What the queue has that is not of the playlist, such as what Spotify adds after it.
        let beyond: Vec<Item> = next
            .rows
            .iter()
            .filter(|one| !repeats && rows.iter().all(|row| row.uri != one.uri))
            .map(|one| song(Place::Beyond, one, false))
            .collect();
        items.push(Item::End(if repeats {
            " · repeat is on, so it starts over"
        } else if beyond.is_empty() {
            ""
        } else {
            " · what follows isn't in it"
        }));
        items.extend(beyond);
    }
    items
}

impl Spotify {
    /// The heading's row and how many lines fit under it, above an empty row and the links.
    fn up_next_room(&self, size: (u16, u16)) -> Option<(u16, u16)> {
        self.report.playback.as_ref()?;
        let top = self.player_end(size) + 1;
        let room = size.1.saturating_sub(2).saturating_sub(top + 1);
        (room >= FEWEST).then_some((top, room))
    }

    /// What of the timeline shows. The file is only read when there is room.
    pub(super) fn section(&self, size: (u16, u16)) -> Option<Section> {
        let (top, lines) = self.up_next_room(size)?;
        let next = self.up_next.get(self.one_shot, UpNext::load);
        let playing = self.report.playback.as_ref()?;
        if next.after != playing.uri {
            return None;
        }
        let items = items(&next, playing, size.0);
        if items.len() < 2 {
            return None;
        }
        // As many songs with covers as the fewest without.
        let roomy = size.0 >= COVERS_FROM_WIDTH && lines >= FEWEST * thumbs::ROWS;
        let two = roomy && !crate::settings::get().compact;
        let mut section = Section {
            top,
            two,
            items,
            name: next.window.name.clone(),
            shuffled: playing.shuffle && around(&next, playing).is_some(),
            shown: Vec::new(),
            start: 0,
            furthest: 0,
        };
        let songs: Vec<usize> = (0..section.items.len())
            .filter(|&at| matches!(section.items[at], Item::Song(..)))
            .collect();
        let fits = lines / if two { thumbs::ROWS } else { 1 };
        // Up to three of those before, as there is room.
        let lead = match fits {
            0 | 1 => 0,
            2..=4 => 1,
            5 | 6 => 2,
            _ => 3,
        };
        let now = |&at: &usize| matches!(section.items[at], Item::Song(Place::Now, _));
        let current = songs.iter().position(now).unwrap_or(0);
        section.start = songs[current.saturating_sub(lead)];
        let mut used = 0;
        let fitting = (0..section.items.len()).rev().take_while(|&at| {
            used += section.height(at);
            used <= lines
        });
        section.furthest = fitting.last().unwrap_or(0).max(section.start);
        let scrolled = if self.screen.scrolled == playing.uri {
            self.screen.scroll
        } else {
            0
        };
        let first = section
            .start
            .saturating_add_signed(isize::from(scrolled))
            .min(section.furthest);
        let mut y = top + 1;
        for at in first..section.items.len() {
            let height = section.height(at);
            if y + height > top + 1 + lines {
                break;
            }
            section.shown.push((y, at));
            y += height;
        }
        Some(section)
    }

    /// Scrolls the timeline by one song or line.
    pub(super) fn scroll_up_next(&mut self, later: bool) {
        let Some(section) = self.section(self.body()) else {
            return;
        };
        let first = section.shown.first().map_or(section.start, |&(_, at)| at);
        let to = if later {
            (first + 1).min(section.furthest)
        } else {
            first.saturating_sub(1)
        };
        // No timeline is near the limits of `i16`.
        let by = |at: usize| i16::try_from(at).unwrap_or(0);
        self.screen.scroll = by(to) - by(section.start);
        self.screen.scrolled = self.uri().to_owned();
        if later && to + NEARLY >= section.items.len() {
            self.want_more();
        }
    }

    /// Asks for the songs after the last one kept of the playlist or album, if it has more.
    fn want_more(&mut self) {
        let next = self.up_next.get(self.one_shot, UpNext::load);
        let playing = self.report.playback.as_ref();
        if playing.is_none_or(|now| now.shuffle) || next.window.rows.len() >= MOST {
            return;
        }
        let last = next.window.rows.last();
        let Some(from) = last
            .map(|row| row.at + 1)
            .filter(|&end| end < next.window.total)
        else {
            return;
        };
        self.start(&["more", &next.window.context, &from.to_string()]);
    }

    /// Whether row `y` is of the timeline.
    pub(super) fn over_up_next(&self, y: u16) -> bool {
        self.section(self.body())
            .is_some_and(|section| (section.top..section.end()).contains(&y))
    }

    /// Asks for the queue if the one kept is not of this song.
    pub(super) fn want_up_next(&mut self) {
        // While asks go unanswered, only the poll tries again.
        let waits = self.report.failures > 0 || now_ms() < self.report.wait_until_ms;
        // Not before Spotify plays what was picked, or it tells of the queue before.
        let switching = self.report.picked.is_some();
        if self.screen.view != View::Player || self.screen.help || waits || switching {
            return;
        }
        if self.up_next_room(self.body()).is_none() {
            return;
        }
        let uri = self.uri().to_owned();
        let kept = self.up_next.get(self.one_shot, UpNext::load);
        let playing = self.report.playback.as_ref();
        let context = playing.map(|now| now.context.clone()).unwrap_or_default();
        // Another list may be told for the same song only later.
        if uri.is_empty() || kept.after == uri && kept.context == context {
            return;
        }
        // Noted first, so that the next ticks and other panes don't ask too.
        let asked = UpNext {
            after: uri.clone(),
            context,
            rows: Vec::with_capacity(UP_NEXT),
            ..(*kept).clone()
        };
        if store::write(&store::path("upnext.json"), &asked).is_ok() {
            self.up_next.set(asked);
            self.start(&["up-next", &uri]);
        }
    }

    pub(super) fn draw_up_next(&self, frame: &mut Frame) {
        let Some(section) = self.section((frame.width, frame.height)) else {
            return;
        };
        let accent = Style::plain().fg(accent());
        let dim = Style::plain().dim();
        // Says whose the songs at the top are, where they aren't what comes next.
        let says = section.heading();
        line(frame, 3, section.top, &says, accent.clone());
        if let Some((x, label)) = self.back_button(frame.width, 3 + width(&says)) {
            frame.print_styled(x, section.top, label, accent.clone());
        }
        let thumbs = section.two.then(|| self.thumbs());
        for &(y, at) in &section.shown {
            let (place, found) = match &section.items[at] {
                Item::Song(place, found) => (*place, found),
                Item::End(more) => {
                    let says = format!("── End of {}{more} ──", section.name);
                    line(frame, 3, y, &says, accent.clone());
                    continue;
                }
                Item::Shuffled => {
                    line(frame, 3, y, "Up next · shuffled", accent.clone());
                    continue;
                }
            };
            let style = match place {
                Place::Now => {
                    frame.print_styled(1, y, "▸", accent.clone());
                    Some(accent.clone())
                }
                Place::Next => None,
                Place::Before | Place::Beyond => Some(dim.clone()),
            };
            if let Some(thumbs) = &thumbs {
                let covers = (&**thumbs, self.marks_pictures());
                Self::draw_song(frame, y, found, covers, style, None);
            } else {
                let text = columns::queued(found, frame.width);
                line(frame, 3, y, &text, style.unwrap_or_default());
            }
        }
    }

    /// Opens the queue for a click on the heading, and plays a song that is clicked. `false` if it
    /// was elsewhere.
    pub(super) fn click_up_next(&mut self, x: u16, y: u16) -> bool {
        let Some(section) = self.section(self.body()) else {
            return false;
        };
        if y == section.top {
            let taken = 3 + width(&section.heading());
            let button = self.back_button(self.body().0, taken);
            let back = button.is_some_and(|(from, _)| x >= from);
            self.player_key(if back { "u" } else { "q" });
            return true;
        }
        let hit = |&&(row, at): &&(u16, usize)| (row..row + section.height(at)).contains(&y);
        let Some(&(_, at)) = section.shown.iter().find(hit) else {
            return false;
        };
        let Item::Song(place, ref clicked) = section.items[at] else {
            return true;
        };
        let uris: Vec<&str> = section.items[at..]
            .iter()
            .filter_map(|item| match item {
                Item::Song(_, found) => Some(found.uri.as_str()),
                Item::End(_) | Item::Shuffled => None,
            })
            .take(SENT)
            .collect();
        if let Some(&first) = uris.first().filter(|_| !matches!(place, Place::Now)) {
            self.pick_from_window(first);
        }
        if !matches!(place, Place::Now) {
            // Without the number in front of its name.
            let next = self.up_next.get(self.one_shot, UpNext::load);
            let rows = next.window.rows.iter().chain(&next.rows);
            let row = rows.into_iter().find(|row| row.uri == clicked.uri);
            self.show_picked(row.unwrap_or(clicked));
        }
        match place {
            Place::Now => {}
            // Not in what plays, so there is no place in it to go to.
            Place::Beyond => {
                self.start(&["songs", &uris.join(",")]);
            }
            Place::Before | Place::Next => self.jump_to(&uris),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scrolling_near_the_end_brings_the_next_page_once() {
        let mut pane = timeline(30, 300, &[], |_| {});
        for _ in 0..40 {
            pane.on_key(testing::key("j"));
        }
        let asked: Vec<String> = testing::started()
            .iter()
            .map(|words| words.join(" "))
            .filter(|words| words.starts_with("more"))
            .collect();
        assert_eq!(asked, [format!("more {MIX} 50")]);
        testing::login();
        let item = |n: u32| format!(r#"{{"item":{{"type":"track","uri":"spotify:track:{n}"}}}}"#);
        let items = [item(51), item(52)].join(",");
        testing::reply(200, &format!(r#"{{"total":300,"items":[{items}]}}"#));
        assert!(background::run(&["more", MIX, "50"]));
        let rows = UpNext::load().window.rows;
        assert_eq!(rows.last().map(|row| row.at), Some(51));
        assert!(testing::requests()[0].url.ends_with("limit=50&offset=50"));
        // Of another list, nothing is added.
        assert!(background::run(&["more", "spotify:playlist:other", "0"]));
        assert_eq!(testing::requests().len(), 1);
    }

    use super::*;
    use crate::{
        api::{Found, Playback, Source, Window},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::{MouseKind, RexBlock};

    fn song(uri: &str) -> Playback {
        Playback {
            title: "Now".to_owned(),
            playing: true,
            duration_ms: 200_000,
            uri: uri.to_owned(),
            image: "url".to_owned(),
            ..Playback::default()
        }
    }

    fn report(change: impl FnOnce(&mut Report)) {
        Report::update(change);
    }

    /// A pane of this size that plays a song, with nothing else to ask for.
    fn playing(columns: u16, height: u16) -> Spotify {
        let mut pane = testing::pane();
        report(|report| {
            report.playback = Some(song("spotify:track:1"));
            report.fetched_at_ms = u64::MAX / 2;
        });
        assert!(store::write(&store::path("polled.json"), &(u64::MAX / 2)).is_ok());
        pane.report = Report::load();
        // The bar at the bottom takes its lines on top of that.
        let bar = if columns < 60 { 1 } else { 2 };
        pane.on_resize(columns, height + bar);
        pane
    }

    fn queued(after: &str, songs: usize) {
        let rows = (0..songs)
            .map(|i| Found {
                kind: "song".to_owned(),
                uri: format!("spotify:track:next{i}"),
                name: format!("Next {i} 日本語の長い長い曲名 and more of it"),
                by: "Band".to_owned(),
                duration_ms: 65_000,
                ..Found::default()
            })
            .collect();
        let after = after.to_owned();
        UpNext {
            after,
            rows,
            ..UpNext::default()
        }
        .save();
    }

    /// The rows from the heading on, without the links.
    fn section(pane: &Spotify) -> Vec<(u16, u16, String)> {
        let (columns, height) = pane.size;
        let mut frame = Frame::new(columns, height);
        pane.render(&mut frame);
        let text = |op: &rexkit_block::DrawOp| {
            let spans = op.spans.iter().map(|span| span.text.as_str());
            (op.y, op.x, spans.collect::<String>())
        };
        // Below the tabs, one of which has the same name.
        let body = 2..pane.body().1;
        let all = frame.ops.iter().filter(|op| body.contains(&op.y)).map(text);
        all.skip_while(|(.., text)| text != "Queue" && !text.starts_with("Earlier"))
            .collect()
    }

    #[test]
    fn fits_under_the_player_at_every_width() {
        queued("spotify:track:1", 10);
        for columns in [100, 80, 60, 44, 30] {
            let pane = playing(columns, 40);
            queued("spotify:track:1", 10);
            let shown = section(&pane);
            // The cover ends above row 19, and without one the status above row 15.
            let top = if columns >= 80 { 20 } else { 16 };
            assert_eq!(shown[0], (top, 3, "Queue".to_owned()), "{columns}");
            // Two lines and a square for each cover from 60 columns, as many songs as fit.
            let (songs, x) = match columns {
                // The song that plays takes the first place.
                100 | 80 => (7, 8),
                60 => (9, 8),
                _ => (10, 3),
            };
            let titles: Vec<_> = shown
                .iter()
                .filter(|(_, at, text)| *at == x && text.starts_with("Next"))
                .collect();
            assert_eq!(titles.len(), songs, "{columns}");
            for (y, _, text) in &titles {
                assert!(*y < 38, "{columns}");
                assert!(width(text) <= usize::from(columns) - 4, "{columns}: {text}");
                assert_eq!(text.ends_with("1:05"), columns >= 44, "{columns}: {text}");
            }
            let by = shown.iter().filter(|(.., text)| text.contains("Band"));
            assert_eq!(
                by.count(),
                if columns >= 60 { songs } else { 0 },
                "{columns}"
            );
        }
    }

    #[test]
    fn takes_as_many_songs_as_fit_and_at_least_three() {
        for (columns, height, songs) in [
            (60, 22, 2),
            (60, 21, 0),
            (60, 24, 4),
            // Room for three songs of two lines.
            (60, 25, 2),
            (59, 25, 5),
            (100, 25, 0),
            (100, 26, 2),
            (100, 60, 12),
        ] {
            let pane = playing(columns, height);
            queued("spotify:track:1", 12);
            let shown = section(&pane);
            let titles = shown.iter().filter(|(.., text)| text.starts_with("Next"));
            assert_eq!(titles.count(), songs, "{columns}x{height}");
        }
        // A short queue shows what there is.
        let pane = playing(50, 30);
        queued("spotify:track:1", 1);
        assert_eq!(section(&pane).iter().filter(|(_, x, _)| *x == 3).count(), 3);
    }

    #[test]
    fn goes_below_a_message() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 10);
        pane.report.note = Some("x".repeat(150));
        let top = section(&pane)[0].0;
        assert_eq!(top, 23);
    }

    #[test]
    fn shows_nothing_of_another_song_or_when_nothing_plays() {
        let mut pane = playing(100, 30);
        queued("spotify:track:2", 5);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 0);
        assert_eq!(section(&pane).len(), 0);
        queued("spotify:track:1", 5);
        pane.report.playback = None;
        assert_eq!(section(&pane).len(), 0);
    }

    #[test]
    fn asks_once_for_each_song_however_many_ticks() {
        let mut pane = playing(100, 30);
        let asked = || {
            let started = testing::started().into_iter();
            started.filter(|words| words[0] == "up-next").count()
        };
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 1);
        report(|report| report.playback = Some(song("spotify:track:2")));
        pane.report = Report::load();
        for _ in 0..30 {
            pane.on_tick(1000);
        }
        assert_eq!(asked(), 2);
        assert_eq!(testing::started()[1], ["up-next", "spotify:track:2"]);
        // The queue was changed.
        UpNext::forget();
        pane.on_tick(1000);
        pane.on_tick(1000);
        assert_eq!(asked(), 3);
    }

    #[test]
    fn does_not_ask_where_it_would_not_show_or_while_waiting() {
        for case in 0..6 {
            let mut pane = playing(100, 30);
            UpNext::forget();
            match case {
                0 => pane.on_resize(100, 24),
                1 => pane.screen.view = View::Settings,
                2 => pane.screen.help = true,
                3 => pane.report.failures = 1,
                4 => pane.report.wait_until_ms = u64::MAX,
                _ => pane.report.playback = None,
            }
            pane.on_tick(1000);
            assert!(
                !testing::started().iter().any(|words| words[0] == "up-next"),
                "{case}"
            );
        }
    }

    #[test]
    fn only_a_new_pane_forgets_what_was_kept() {
        let mut pane = playing(100, 30);
        queued("spotify:track:1", 5);
        pane.on_init(Some(serde_json::json!({})));
        assert_eq!(UpNext::load().rows.len(), 5);
        pane.on_init(None);
        assert_eq!(UpNext::load().after, "");
    }

    #[test]
    fn a_click_on_the_heading_opens_the_queue_and_on_a_song_jumps_to_it() {
        // Three songs of two lines.
        for (y, song) in [
            (19, None),
            (20, None),
            // The song that plays.
            (21, None),
            (23, Some(3)),
            (26, Some(2)),
        ]
        .into_iter()
        .chain([(27, None)])
        {
            let mut pane = playing(100, 30);
            queued("spotify:track:1", 3);
            Listing::default().save();
            crate::once::forget();
            let before = testing::started().len();
            // Also under the cover.
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, y));
            let skip = testing::started()
                .split_off(before)
                .into_iter()
                .find(|words| words[0] == "jump")
                .map(|words| (words[0].clone(), words[1].split(',').count()));
            let left = song.map(|songs| ("jump".to_owned(), songs));
            assert_eq!(skip, left, "{y}");
            assert_eq!(pane.screen.view == View::List, y == 20, "{y}");
            if y == 20 {
                assert_eq!(pane.screen.trail, [Source::Queue]);
                assert!(Listing::load().loading);
            }
        }
    }

    #[test]
    fn thirty_clicks_on_a_song_ask_for_it_once() {
        drop(playing(100, 30));
        queued("spotify:track:1", 3);
        let before = testing::started().len();
        // Rex starts the program anew for each.
        for _ in 0..30 {
            let mut pane = playing(100, 30);
            queued("spotify:track:1", 3);
            pane.on_mouse(testing::mouse(MouseKind::Down, 4, 23));
        }
        assert_eq!(testing::started().len() - before, 1);
    }

    fn row(id: &str) -> Found {
        Found {
            kind: "song".to_owned(),
            name: format!("Song {id}"),
            uri: format!("spotify:track:{id}"),
            by: "Band".to_owned(),
            ..Found::default()
        }
    }

    const MIX: &str = "spotify:playlist:p";

    /// A pane that plays song 28 of a playlist of `total`, with a window around it and `queue`.
    fn timeline(
        height: u16,
        total: u32,
        queue: &[&str],
        change: impl FnOnce(&mut Playback),
    ) -> Spotify {
        let mut pane = playing(100, height);
        report(|report| {
            let mut now = song("spotify:track:28");
            now.title = "Song 28".to_owned();
            now.context = MIX.to_owned();
            change(&mut now);
            report.playback = Some(now);
        });
        pane.report = Report::load();
        let songs = (8..total.min(50)).map(|at| Found {
            at,
            ..row(&(at + 1).to_string())
        });
        UpNext {
            after: "spotify:track:28".to_owned(),
            context: MIX.to_owned(),
            rows: queue.iter().map(|id| row(id)).collect(),
            window: Window {
                context: MIX.to_owned(),
                name: "Mix".to_owned(),
                total,
                at: 27,
                rows: songs
                    .map(|mut one| {
                        // Song 28 is the one that plays.
                        if one.at == 27 {
                            one.uri = "spotify:track:28".to_owned();
                        }
                        one
                    })
                    .collect(),
            },
        }
        .save();
        pane
    }

    /// The headings, songs and marker of the section, from the top.
    fn titles(pane: &Spotify) -> Vec<String> {
        section(pane)
            .into_iter()
            .filter(|(_, x, text)| (*x == 3 || *x == 8) && !text.starts_with('░'))
            .map(|(.., text)| {
                text.split("  ")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            })
            .filter(|text| !text.is_empty() && text != "Band")
            .collect()
    }

    #[test]
    fn shows_the_playlist_around_the_song_that_plays_with_numbers() {
        let pane = timeline(44, 300, &["q"], |_| {});
        assert_eq!(
            titles(&pane)[..6],
            [
                "Queue",
                "25. Song 25",
                "26. Song 26",
                "27. Song 27",
                "28. Song 28",
                "29. Song 29"
            ]
        );
        let marked = section(&pane)
            .into_iter()
            .filter(|(_, x, text)| *x == 1 && text == "▸");
        assert_eq!(marked.count(), 1);
    }

    #[test]
    fn with_shuffle_on_the_queue_follows_under_its_own_heading() {
        let pane = timeline(44, 300, &["q", "r"], |now| now.shuffle = true);
        assert_eq!(
            titles(&pane),
            [
                "Earlier in Mix",
                "25. Song 25",
                "26. Song 26",
                "27. Song 27",
                "Song 28",
                "Up next · shuffled",
                "Song q",
                "Song r",
            ]
        );
    }

    #[test]
    fn without_a_playlist_there_is_only_the_queue() {
        for context in ["", "spotify:artist:a"] {
            let pane = timeline(44, 300, &["q"], |now| context.clone_into(&mut now.context));
            let mut next = UpNext::load();
            if context.is_empty() {
                next.window = Window::default();
                next.save();
            }
            assert_eq!(titles(&pane), ["Queue", "Song 28", "Song q"], "{context}");
        }
    }

    #[test]
    fn marks_the_end_where_its_last_song_is_in_sight() {
        let marker = |pane: &Spotify| titles(pane).into_iter().find(|text| text.contains("End"));
        let pane = timeline(44, 29, &["3", "y"], |_| {});
        let says = "── End of Mix · what follows isn't in it ──";
        assert_eq!(marker(&pane).as_deref(), Some(says));
        // The queue's "3" is not in the window, so it counts as not of it, as "y" does.
        assert_eq!(titles(&pane).last().map(String::as_str), Some("Song y"));
        let pane = timeline(44, 29, &["y"], |now| "context".clone_into(&mut now.repeat));
        let says = "── End of Mix · repeat is on, so it starts over ──";
        assert_eq!(marker(&pane).as_deref(), Some(says));
        assert_eq!(titles(&pane).last().map(String::as_str), Some(says));
        // Not in sight, or not in order.
        assert_eq!(marker(&timeline(44, 300, &[], |_| {})), None);
        let shuffled = timeline(44, 29, &[], |now| now.shuffle = true);
        assert_eq!(marker(&shuffled), None);
        let one = timeline(44, 29, &[], |now| "track".clone_into(&mut now.repeat));
        assert_eq!(marker(&one), None);
    }

    #[test]
    fn the_wheel_and_keys_scroll_until_the_song_changes() {
        // Room for three songs of two lines.
        let mut pane = timeline(30, 300, &[], |_| {});
        let at_start = ["27. Song 27", "28. Song 28", "29. Song 29"];
        assert_eq!(titles(&pane)[1..], at_start);
        let wheel = |pane: &mut Spotify, kind, y| pane.on_mouse(testing::mouse(kind, 10, y));
        wheel(&mut pane, MouseKind::ScrollDown, 22);
        assert_eq!(titles(&pane)[1], "28. Song 28");
        for _ in 0..40 {
            pane.on_key(testing::key("k"));
        }
        assert_eq!(titles(&pane)[1], "9. Song 9");
        pane.on_key(testing::key("j"));
        assert_eq!(titles(&pane)[1], "10. Song 10");
        // Not from above the section, such as over the volume.
        wheel(&mut pane, MouseKind::ScrollDown, 11);
        assert_eq!(titles(&pane)[1], "10. Song 10");
        // Another song brings it back.
        report(|report| {
            if let Some(now) = &mut report.playback {
                now.uri = "spotify:track:29".to_owned();
            }
        });
        pane.report = Report::load();
        let mut next = UpNext::load();
        next.after = "spotify:track:29".to_owned();
        next.window.at = 28;
        next.save();
        assert_eq!(titles(&pane)[1..3], ["28. Song 28", "29. Song 29"]);
    }

    #[test]
    fn a_click_jumps_to_a_song_before_or_after_and_not_to_the_one_that_plays() {
        let started = |y: u16| {
            let mut pane = timeline(44, 29, &["y"], |_| {});
            while crate::state::Queue::pop().is_some() {}
            let before = testing::started().len();
            pane.on_mouse(testing::mouse(MouseKind::Down, 10, y));
            let queued = crate::state::Queue::pop().map(|words| words.join(" "));
            queued.or_else(|| {
                let new = testing::started().split_off(before);
                new.first().map(|words| words.join(" "))
            })
        };
        let line = |name: &str| {
            let pane = timeline(44, 29, &["y"], |_| {});
            let found = section(&pane)
                .into_iter()
                .find(|(.., text)| text.contains(name));
            found.map_or(0, |(y, ..)| y)
        };
        let uri = |id: &str| row(id).uri;
        let from_26 = format!(
            "jump {},{},{},{},{}",
            uri("26"),
            uri("27"),
            uri("28"),
            uri("29"),
            uri("y")
        );
        assert_eq!(started(line("Song 26")), Some(from_26));
        // Either line of a row.
        let from_29 = format!("jump {},{}", uri("29"), uri("y"));
        assert_eq!(started(line("Song 29") + 1), Some(from_29));
        assert_eq!(started(line("Song 28")), None);
        assert_eq!(started(line("End of")), None);
        // Past the end is no part of the playlist.
        assert_eq!(started(line("Song y")), Some(format!("songs {}", uri("y"))));
    }
}

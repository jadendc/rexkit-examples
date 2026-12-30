//! What goes above the rows of a playlist, under the header of the page: its cover, its name, how
//! much is in it, and buttons to play or shuffle it. It only draws what the list has loaded.

use super::{
    chrome::{accent_fill, print_to, quiet_fill},
    Spotify, View,
};
use crate::{api::Source, state::Listing, thumbs};
use rexkit_block::{widgets::width, Frame, MouseEvent, MouseKind, Style};

/// Its lines: the name, the count, the buttons and an empty one.
const ROWS: u16 = 4;
/// A shorter view keeps its lines for the songs.
const LEAST_HEIGHT: u16 = 14;
/// A narrower one has no room for the cover, as its rows don't either.
const COVER_FROM_WIDTH: u16 = 60;
const PLAY: &str = " ▸ play ";
const SHUFFLE: &str = " ⇄ shuffle ";
/// The columns of the two buttons.
const PLAY_X: u16 = 3;
const SHUFFLE_X: u16 = 12;

/// The line that says how much is in the list. The count and the time are only known once every
/// row is here.
fn amount(listing: &Listing) -> String {
    let songs = listing.rows.len();
    if listing.next.is_some() {
        return format!("{songs}+ songs");
    }
    if listing.loading || listing.problem.is_some() {
        return String::new();
    }
    let minutes = listing.rows.iter().map(|row| row.duration_ms).sum::<u64>() / 60_000;
    let time = match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    };
    let s = if songs == 1 { "" } else { "s" };
    format!("{songs} song{s} · {time}")
}

impl Spotify {
    /// The address and name of the playlist that has a header. `None` where none shows.
    fn headed(&self) -> Option<(&str, &str)> {
        match self.screen.trail.last() {
            Some(Source::Playlist { uri, name })
                if self.screen.view == View::List && self.body().1 >= LEAST_HEIGHT =>
            {
                Some((uri, name))
            }
            _ => None,
        }
    }

    fn header_has_cover(&self) -> bool {
        self.body().0 >= COVER_FROM_WIDTH && !crate::settings::get().compact
    }

    /// The rows that the header takes above the list. None without one.
    pub(super) fn header_rows(&self) -> u16 {
        self.headed().map_or(0, |_| ROWS)
    }

    /// Draws it from row `top`, when `header_rows` isn't 0.
    pub(super) fn draw_header(&self, frame: &mut Frame, listing: &Listing, top: u16) {
        let Some((_, name)) = self.headed() else {
            return;
        };
        let mut x = 3;
        if self.header_has_cover() {
            let url = self.header_cover(listing).unwrap_or_default();
            if !self
                .thumbs()
                .draw(frame, x, top, url, self.marks_pictures())
            {
                for y in top..top + thumbs::ROWS {
                    frame.print_styled(x, y, "░░░░", Style::plain().dim());
                }
            }
            x += thumbs::COLUMNS + 1;
        }
        let end = frame.width;
        print_to(frame, (x, top), end, name, Style::plain().bold());
        let dim = Style::plain().dim();
        print_to(frame, (x, top + 1), end, &amount(listing), dim);
        frame.print_styled(PLAY_X, top + 2, PLAY, accent_fill());
        frame.print_styled(SHUFFLE_X, top + 2, SHUFFLE, quiet_fill());
    }

    /// `true` if the event was for one of its buttons.
    pub(super) fn header_mouse(&mut self, event: &MouseEvent) -> bool {
        // Its first row is under those of the page's header.
        let buttons = self.rows_from().saturating_sub(ROWS) + 2;
        let Some((uri, _)) = self.headed() else {
            return false;
        };
        if event.kind != MouseKind::Down || event.y != buttons {
            return false;
        }
        let over = |x: u16, label: &str| {
            (usize::from(x)..usize::from(x) + width(label)).contains(&usize::from(event.x))
        };
        let uri = uri.to_owned();
        if over(PLAY_X, PLAY) {
            self.start_playing(&["start", &uri, "", "0"]);
        } else if over(SHUFFLE_X, SHUFFLE) {
            self.start_playing(&["shuffled", &uri]);
        } else {
            return false;
        }
        self.screen.trail.clear();
        self.show(View::Player);
        true
    }

    /// The address of its cover, to have it downloaded.
    pub(super) fn header_cover<'a>(&self, listing: &'a Listing) -> Option<&'a str> {
        self.headed().filter(|_| self.header_has_cover())?;
        let image = listing.about.as_ref()?.image.as_str();
        Some(image).filter(|url| !url.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{About, Found},
        settings, testing,
    };
    use rexkit_block::RexBlock;

    fn pane(songs: u32, next: Option<u32>) -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "Mix".to_owned(),
        });
        let row = |at| Found {
            kind: "song".to_owned(),
            name: format!("Song {at}"),
            uri: format!("spotify:track:{at}"),
            duration_ms: 25 * 60_000,
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            listing.next = next;
            listing.rows = (0..songs).map(row).collect();
            listing.about = Some(About {
                image: "https://i.scdn.co/image/x".to_owned(),
                ..About::default()
            });
        });
        pane
    }

    fn click(pane: &mut Spotify, x: u16) {
        let y = pane.rows_from() - 2;
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    }

    #[test]
    fn says_how_much_is_in_it_once_all_is_loaded() {
        let shown = testing::screen_of(&pane(3, None), 80, 30);
        assert!(shown.contains("3 songs · 1 h 15 min"), "{shown}");
        assert!(shown.contains(PLAY) && shown.contains(SHUFFLE) && shown.contains("Mix"));
        assert!(testing::screen_of(&pane(1, None), 80, 30).contains("1 song · 25 min"));
        let more = testing::screen_of(&pane(2, Some(50)), 80, 30);
        assert!(more.contains("2+ songs") && !more.contains("min"), "{more}");
    }

    #[test]
    fn has_a_cover_where_rows_have_one_and_goes_in_a_short_pane() {
        let mut pane = pane(3, None);
        let listing = Listing::load();
        assert_eq!(
            pane.header_cover(&listing),
            Some("https://i.scdn.co/image/x")
        );
        assert!(settings::update(|settings| settings.compact = true).is_ok());
        assert_eq!(pane.header_cover(&listing), None);
        pane.on_resize(80, 10);
        assert_eq!(pane.header_rows(), 0);
        assert!(!testing::screen_of(&pane, 80, 10).contains(SHUFFLE));
    }

    #[test]
    fn its_buttons_play_and_shuffle_it() {
        for (x, command) in [(PLAY_X, "start"), (SHUFFLE_X, "shuffled")] {
            let mut pane = pane(3, None);
            click(&mut pane, 70);
            assert_eq!(pane.screen.view, View::List);
            click(&mut pane, x);
            assert_eq!(pane.screen.view, View::Player);
            let started = testing::started();
            let last = started.last().map(|words| words[..2].join(" "));
            assert_eq!(last, Some(format!("{command} spotify:playlist:p")));
        }
    }
}

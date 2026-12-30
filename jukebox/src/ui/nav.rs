//! Going back to where a page, the settings or the lyrics were opened from: the same view and
//! list, with its selection and scroll, through any number of pages.
//!
//! Everything that goes back looks the same, from `draw_page_header`: the button at the top left,
//! the title after it and the keys below. Only the screens of the tabs have the tabs there instead.
//! Both have the buttons for the help and the settings at the right.
//!
//! ```text
//!   ‹ back   Title                  ?  ⚙
//!   esc back · more keys
//! ```

use rexkit_block::{widgets::truncate, Frame, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};

use super::{
    accent,
    chrome::{accent_fill, corner, print_to},
    layout::Rect,
    Mode, Spotify, View,
};
use crate::api::Source;
use rexkit_block::widgets::List;

/// The places kept.
const DEEPEST: usize = 10;
const BACK: &str = " ‹ back ";
/// The column of the button, and the first one after it.
const BACK_X: u16 = 2;
const AFTER_BACK: u16 = 12;

/// Where the user was.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Spot {
    view: View,
    mode: Mode,
    trail: Vec<Source>,
    list: List,
    returns: Option<usize>,
    pages: Vec<String>,
    page_top: u16,
    picked: usize,
}

/// The first two rows of a page: the button, the title, and the keys, where there are some. Rows
/// count from 1.
pub(super) fn draw_page_header(frame: &mut Frame, title: &str, keys: &str) {
    let area = Rect {
        x: 1,
        y: 1,
        width: frame.width,
        height: frame.height,
    };
    let buttons = corner(frame.width);
    let end = buttons.first().map_or(frame.width, |button| button.0 - 1);
    // The title apart, as it ends before the buttons and the keys below don't.
    draw_header_in(frame, area, "", keys);
    draw_title(frame, (AFTER_BACK, 1), end, title);
    for (x, label, _) in buttons {
        frame.print_styled(x, 1, label, Style::plain().fg(accent()));
    }
}

/// The same at the top of a part of the pane.
pub(super) fn draw_header_in(frame: &mut Frame, area: Rect, title: &str, keys: &str) {
    let end = area.x + area.width - 1;
    frame.print_styled(area.x + BACK_X - 1, area.y, BACK, accent_fill());
    draw_title(frame, (area.x + AFTER_BACK - 1, area.y), end, title);
    if !keys.is_empty() && area.height > 1 {
        let keys = truncate(keys, usize::from(area.width.saturating_sub(3)));
        frame.print_styled(area.x + 2, area.y + 1, keys, Style::plain().dim());
    }
}

fn draw_title(frame: &mut Frame, at: (u16, u16), end: u16, title: &str) {
    if !title.is_empty() {
        print_to(frame, at, end, title, Style::plain().bold());
    }
}

/// Whether `event` is a click on the button of a page.
pub(super) fn over_back(event: &MouseEvent) -> bool {
    over_back_in(event, (1, 1))
}

/// The same for a header that starts at column `x` and row `y`.
pub(super) fn over_back_in(event: &MouseEvent, (x, y): (u16, u16)) -> bool {
    let left = x + BACK_X - 1;
    let columns = left..left + 8;
    event.kind == MouseKind::Down && event.y == y && columns.contains(&event.x)
}

impl Spotify {
    /// Notes where the user is, before going somewhere that goes back.
    pub(super) fn remember(&mut self) {
        let screen = &mut self.screen;
        screen.past.push(Spot {
            view: screen.view,
            mode: screen.mode.clone(),
            trail: screen.trail.clone(),
            list: screen.list.clone(),
            returns: screen.returns,
            pages: screen.pages.clone(),
            page_top: screen.page_top,
            picked: screen.picked,
        });
        if screen.past.len() > DEEPEST {
            screen.past.remove(0);
        }
    }

    /// Opens a list that goes back to here.
    pub(super) fn open_from(&mut self, source: Source) {
        self.remember();
        if self.screen.view != View::List {
            self.screen.trail.clear();
        }
        let depth = self.screen.trail.len();
        self.open(source);
        self.screen.returns = Some(depth);
    }

    /// Whether the list on screen is a page, which has the page header in place of the tabs: one
    /// that is not the screen of a tab, such as an album or a playlist.
    pub(super) fn is_page(&self) -> bool {
        let screen = &self.screen;
        match screen.trail.last() {
            _ if screen.view != View::List || matches!(screen.mode, Mode::Edit(_)) => false,
            None | Some(Source::Search { .. }) => false,
            Some(Source::Library | Source::Queue | Source::Recent) => {
                screen.trail.len() > 1 || screen.returns.is_some()
            }
            Some(_) => true,
        }
    }

    pub(super) fn go_back(&mut self) {
        self.forget_note();
        let Some(spot) = self.screen.past.pop() else {
            return self.show(View::Player);
        };
        let screen = &mut self.screen;
        screen.view = spot.view;
        screen.mode = spot.mode;
        screen.trail = spot.trail;
        screen.returns = spot.returns;
        screen.pages = spot.pages;
        screen.page_top = spot.page_top;
        screen.picked = spot.picked;
        screen.list = spot.list.clone();
        match spot.view {
            View::List => self.restore_list(spot.list),
            View::Info => self.want_info(),
            View::Lyrics => self.want_lyrics(),
            View::Player | View::Settings => {}
        }
    }

    /// Loads the list again where another one took its place since.
    fn restore_list(&mut self, list: List) {
        let source = self.screen.trail.last();
        if source.is_none() || self.listing().source.as_ref() == source {
            return;
        }
        let filter = self.screen.mode.clone();
        self.load_at(list);
        self.screen.mode = filter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Found, Playback, Tab},
        state::{Listing, Report},
        testing,
    };
    use rexkit_block::RexBlock;

    fn rows() -> Vec<Found> {
        let row = |at: u32| Found {
            kind: "song".to_owned(),
            name: format!("Song {at}"),
            uri: format!("spotify:track:{at}"),
            ..Found::default()
        };
        (0..60).map(row).collect()
    }

    fn arrive() {
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = rows();
        });
    }

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                artists: vec![("Ann".to_owned(), "spotify:artist:a".to_owned())],
                uri: "spotify:track:t".to_owned(),
                duration_ms: 100_000,
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(100, 30);
        pane
    }

    fn click_back(pane: &mut Spotify) {
        assert!(
            testing::screen(pane).contains(BACK),
            "{}",
            testing::screen(pane)
        );
        pane.on_mouse(testing::mouse(MouseKind::Down, BACK_X + 2, 1));
    }

    /// The first row of what is drawn, each text with its column.
    fn top(pane: &Spotify) -> Vec<(u16, String)> {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let first = frame.ops.iter().filter(|op| op.y == 1);
        first
            .map(|op| {
                let text = op.spans.iter().map(|span| span.text.as_str());
                (op.x, text.collect())
            })
            .collect()
    }

    #[test]
    fn every_page_has_the_same_header() {
        let album = || Source::Album {
            uri: "spotify:album:1".to_owned(),
            name: "First".to_owned(),
        };
        let header = |pane: &Spotify, title: &str| {
            let want = [
                (BACK_X, BACK.to_owned()),
                (AFTER_BACK, title.to_owned()),
                (95, " ? ".to_owned()),
                (98, " ⚙ ".to_owned()),
            ];
            assert_eq!(top(pane), want);
        };
        let mut pane = pane();
        pane.open(album());
        header(&pane, "First");
        pane.open_settings();
        header(&pane, "Settings");
        pane.on_key(testing::key("?"));
        assert_eq!(
            top(&pane)[..2],
            [(2, BACK.to_owned()), (12, "Help".to_owned())]
        );
        click_back(&mut pane);
        assert!(!pane.screen.help);

        // A list opened from the library, and its button.
        pane.screen.trail.clear();
        pane.open(Source::Library);
        assert!(!pane.is_page());
        pane.open(album());
        header(&pane, "First");
        click_back(&mut pane);
        assert_eq!(pane.screen.trail.last(), Some(&Source::Library));
        // The screens of the tabs have the tabs there.
        assert_eq!(top(&pane)[0].1, " Now ");
    }

    #[test]
    fn goes_back_through_pages_to_the_same_row_of_the_same_search() {
        let mut pane = pane();
        pane.open(Source::Search {
            query: "so".to_owned(),
            tab: Tab::default(),
        });
        arrive();
        for _ in 0..40 {
            pane.on_key(testing::key("Down"));
        }
        let (list, trail) = (pane.screen.list.clone(), pane.screen.trail.clone());
        pane.open_info("spotify:track:t");
        pane.screen.picked = 1;
        pane.screen.page_top = 2;
        pane.open_info("spotify:artist:a");
        click_back(&mut pane);
        assert_eq!(pane.page_uri(), "spotify:track:t");
        assert_eq!((pane.screen.picked, pane.screen.page_top), (1, 2));
        // Through the settings and the lyrics, too.
        pane.open_settings();
        click_back(&mut pane);
        assert_eq!(pane.screen.view, View::Info);
        click_back(&mut pane);
        assert_eq!(pane.screen.view, View::List);
        assert_eq!((pane.screen.list, pane.screen.trail), (list, trail));
    }

    #[test]
    fn loads_a_list_again_where_a_page_opened_another() {
        let mut pane = pane();
        pane.open(Source::Liked);
        arrive();
        for _ in 0..40 {
            pane.on_key(testing::key("Down"));
        }
        let list = pane.screen.list.clone();
        pane.open_info("spotify:track:t");
        pane.remember();
        pane.open(Source::Recent);
        pane.screen.returns = Some(1);
        arrive();
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Info);
        pane.on_key(testing::key("Esc"));
        arrive();
        pane.on_tick(1000);
        assert_eq!(pane.screen.trail, [Source::Liked]);
        assert_eq!(pane.screen.list, list);
    }

    #[test]
    fn the_lyrics_go_back_to_the_list_they_came_from() {
        let mut pane = pane();
        pane.open(Source::Liked);
        arrive();
        pane.on_key(testing::key("Down"));
        let list = pane.screen.list.clone();
        pane.player_key("l");
        click_back(&mut pane);
        assert_eq!(
            (pane.screen.view, pane.screen.list.clone()),
            (View::List, list)
        );
        pane.screen.view = View::Player;
        pane.go_back();
        assert_eq!(pane.screen.view, View::Player);
    }
}

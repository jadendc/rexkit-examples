//! Marks before rows, and the playlists that are pinned to the top of those in the library. The
//! pins are kept on this computer only.

use super::{view::visible, Spotify};
use crate::{
    api::{Found, Source},
    state::Listing,
    store,
};
use rexkit_block::KeyEvent;
use std::{cell::RefCell, rc::Rc};

const FILE: &str = "pins.json";

thread_local! {
    /// Read once, as the rows are arranged several times for each event.
    static PINS: RefCell<Option<Rc<Vec<String>>>> = const { RefCell::new(None) };
}

fn pins() -> Rc<Vec<String>> {
    PINS.with_borrow_mut(|pins| {
        let read = || Rc::new(store::read(&store::path(FILE)).unwrap_or_default());
        Rc::clone(pins.get_or_insert_with(read))
    })
}

/// Whether the playlist with this address is pinned.
pub(super) fn is_pinned(uri: &str) -> bool {
    pins().iter().any(|one| one == uri)
}

/// Puts the rows that show, given by their place in the listing, in the order that they show in:
/// in the library, the pinned playlists go before the others.
pub(super) fn arrange(listing: &Listing, rows: &mut [usize]) {
    if listing.source != Some(Source::Library) {
        return;
    }
    // The parts of the library stay above.
    let Some(from) = rows
        .iter()
        .position(|&at| listing.rows[at].kind == "playlist")
    else {
        return;
    };
    let pins = pins();
    if !pins.is_empty() {
        rows[from..].sort_by_key(|&at| !pins.contains(&listing.rows[at].uri));
    }
}

impl Spotify {
    /// What goes before a row. `playing` is the song's address. The song, and the playlist or album
    /// that plays, get `▸` and the accent color, and a pinned playlist a star.
    pub(super) fn row_mark(&self, found: &Found, playing: &str) -> Option<&'static str> {
        let context = self
            .report
            .playback
            .as_ref()
            .map(|now| now.context.as_str());
        let plays =
            !found.uri.is_empty() && (found.uri == playing || context == Some(found.uri.as_str()));
        if plays {
            return Some("▸");
        }
        let library = self.screen.trail.last() == Some(&Source::Library);
        (library && is_pinned(&found.uri)).then_some("*")
    }

    /// Pins the playlist, or unpins it, and keeps it selected where it goes.
    pub(super) fn toggle_pin(&mut self, uri: &str) {
        let mut all = pins().to_vec();
        let before = all.len();
        all.retain(|one| one != uri);
        if all.len() == before {
            all.push(uri.to_owned());
        }
        if let Err(err) = store::write(&store::path(FILE), &all) {
            self.report.problem = Some(err.to_string());
            return;
        }
        PINS.set(Some(Rc::new(all)));
        let listing = self.listing();
        let shown = visible(&listing, &self.screen);
        if let Some(at) = shown.iter().position(|&at| listing.rows[at].uri == uri) {
            self.screen.list.selected = at;
            let page = self.page();
            self.screen.list.settle(shown.len(), page);
        }
    }

    /// `true` if the key pins or unpins, while a list is browsed.
    pub(super) fn pin_key(&mut self, event: &KeyEvent) -> bool {
        let shifted = event.key == "P" || event.key == "p" && event.shift;
        if !shifted || event.ctrl || event.alt || self.screen.trail.last() != Some(&Source::Library)
        {
            return false;
        }
        let listing = self.listing();
        let at = visible(&listing, &self.screen)
            .get(self.screen.list.selected)
            .copied();
        let Some(found) = at
            .map(|at| &listing.rows[at])
            .filter(|row| row.kind == "playlist")
        else {
            return false;
        };
        self.disarm();
        self.toggle_pin(&found.uri);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Playback,
        state::Report,
        testing::{self, key},
    };
    use rexkit_block::{MouseKind, RexBlock};

    fn library() -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        pane.open(Source::Library);
        let playlist = |name: &str| Found {
            kind: "playlist".to_owned(),
            name: name.to_owned(),
            uri: format!("spotify:playlist:{name}"),
            ..Found::default()
        };
        Listing::update(|listing| {
            listing.loading = false;
            let part = Found {
                name: "Liked Songs".to_owned(),
                opens: Some(Source::Liked),
                ..Found::default()
            };
            listing.rows = vec![part, playlist("a"), playlist("b")];
        });
        pane
    }

    fn order(pane: &Spotify) -> Vec<usize> {
        visible(&pane.listing(), &pane.screen)
    }

    #[test]
    fn a_pinned_playlist_goes_first_and_stays_selected() {
        let mut pane = library();
        pane.screen.list.selected = 2;
        pane.on_key(key("P"));
        assert_eq!(
            (order(&pane), pane.screen.list.selected),
            (vec![0, 2, 1], 1)
        );
        assert!(testing::screen_of(&pane, 80, 30).contains('*'));
        // Also sorted the other way, and in another process.
        pane.on_key(key("s"));
        pane.on_key(key("S"));
        assert_eq!(order(&pane), vec![0, 2, 1]);
        PINS.set(None);
        assert!(is_pinned("spotify:playlist:b"));
        pane.screen.list.selected = 1;
        pane.on_key(KeyEvent {
            shift: true,
            ..key("p")
        });
        assert!(!is_pinned("spotify:playlist:b"));
    }

    #[test]
    fn only_a_playlist_of_the_library_is_pinned() {
        let mut pane = library();
        pane.on_key(key("P"));
        assert!(pins().is_empty());
        pane.screen.list.selected = 1;
        pane.open(Source::Liked);
        assert!(!pane.pin_key(&key("P")));
    }

    #[test]
    fn the_menu_pins_and_unpins() {
        let mut pane = library();
        for (says, pinned) in [("Pin to the top", true), ("Unpin", false)] {
            pane.screen.list.selected = 1;
            pane.on_key(key("."));
            let mut frame = rexkit_block::Frame::new(80, 30);
            pane.render(&mut frame);
            let row = frame
                .ops
                .iter()
                .find(|op| op.spans.iter().any(|span| span.text.trim() == says));
            let y = row.map_or(0, |op| op.y);
            pane.on_mouse(testing::mouse(MouseKind::Down, 6, y));
            assert_eq!(is_pinned("spotify:playlist:a"), pinned, "{says}");
        }
    }

    #[test]
    fn what_plays_is_marked() {
        let mut pane = library();
        let listing = pane.listing();
        let mark = |pane: &Spotify, at: usize| pane.row_mark(&listing.rows[at], "");
        assert_eq!(mark(&pane, 1), None);
        Report::update(|report| {
            report.playback = Some(Playback {
                context: "spotify:playlist:a".to_owned(),
                ..Playback::default()
            });
        });
        pane.report = Report::load();
        assert_eq!((mark(&pane, 0), mark(&pane, 1)), (None, Some("▸")));
    }
}

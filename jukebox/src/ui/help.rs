//! The help screen: every key, a page at a time.

use super::{accent, line, nav::draw_page_header, Spotify};
use rexkit_block::{Frame, KeyEvent, Style};

/// A key and what it does. Without a key, it is the heading of a part.
const KEYS: &[(&str, &str)] = &[
    ("", "Player"),
    ("space", "play or pause"),
    ("n  p", "next, previous"),
    ("left  right", "seek 10 s, or 15 s in episodes and chapters"),
    ("up down + -", "volume"),
    ("s  x", "shuffle, repeat"),
    ("j  k  wheel", "scroll the songs under the player"),
    ("h", "history"),
    ("u", "back to the playing list"),
    (".", "actions: like, add, album, artist, copy"),
    ("g  w  click name", "about the song, about the artist"),
    (",", "settings"),
    ("d", "devices"),
    ("r", "refresh"),
    ("o", "open in the Spotify app, or on the web"),
    ("y", "copy the link"),
    ("z", "sleep timer: off, 15, 30, 45, 60 min"),
    ("/  b  q  l", "search, library, queue, lyrics"),
    ("click", "tabs, buttons, progress bar, device"),
    ("click wheel", "set or step the volume slider"),
    ("f  i", "save, add to a playlist"),
    ("a  t", "album, artist"),
    ("", "List"),
    ("enter  esc", "open or play, go back"),
    ("up down j k", "move; also PgUp PgDn Home End"),
    ("/", "search"),
    ("p  e", "play, add to the queue"),
    ("f", "save or follow; unfollowing yours deletes it"),
    ("i", "add to a playlist"),
    ("x  [ ]", "remove from the playlist, move up or down"),
    ("c  m", "new playlist, edit playlist"),
    ("a  t", "album, first artist of the row"),
    ("P", "pin or unpin a playlist in your library"),
    ("down  x", "recent searches: choose one, forget it"),
    ("o  y", "open in Spotify, copy the link"),
    ("s  S", "sort, reverse"),
    ("v", "filter: enter keeps it, esc clears it"),
    ("tab  left right", "next or previous type of search result"),
    ("z", "sleep timer"),
    ("", "Typing"),
    ("ctrl+w  ctrl+u", "delete a word, delete to the start"),
    ("ctrl+a  ctrl+e", "go to the start, the end"),
    ("down", "leave the search box"),
    ("", "Lyrics"),
    ("up down", "scroll; also PgUp PgDn"),
    ("space", "play or pause"),
    ("l  esc", "go back"),
];
/// Where the link to the settings is, beside the title, so that a narrow pane has one too.
pub(super) const SETTINGS_COLUMN: u16 = 20;
/// The first row of the keys.
const KEYS_ROW: u16 = 3;
/// Where the words about each key start.
const ABOUT_COLUMN: u16 = 20;

impl Spotify {
    /// How many keys fit, with a row to spare and one for how to leave.
    fn help_rows(height: u16) -> usize {
        usize::from(height.saturating_sub(KEYS_ROW + 1)).max(1)
    }

    pub(super) fn draw_help(&self, frame: &mut Frame) {
        let rows = Self::help_rows(frame.height);
        let keys = if rows < KEYS.len() {
            "esc back · PgUp PgDn for more"
        } else {
            "esc back"
        };
        draw_page_header(frame, "Help", keys);
        line(
            frame,
            SETTINGS_COLUMN,
            1,
            ", settings",
            Style::plain().fg(accent()),
        );
        let shown = KEYS.iter().skip(self.screen.help_top).take(rows);
        for (row, &(key, about)) in (KEYS_ROW..).zip(shown) {
            if key.is_empty() {
                line(frame, 3, row, about, Style::plain().bold());
            } else {
                line(frame, 3, row, key, Style::plain().fg(accent()));
                line(frame, ABOUT_COLUMN, row, about, Style::plain());
            }
        }
    }

    pub(super) fn help_key(&mut self, event: &KeyEvent) {
        let page = Self::help_rows(self.body().1);
        let top = self.screen.help_top;
        match event.key.as_str() {
            "?" | "Esc" => self.screen.help = false,
            "Pageup" => self.screen.help_top = top.saturating_sub(page),
            "Pagedown" if top + page < KEYS.len() => self.screen.help_top = top + page,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::RexBlock;

    #[test]
    fn pages_through_every_key() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("?"));
        let mut seen = String::new();
        for _ in 0..3 {
            seen += &testing::screen(&pane);
            pane.on_key(testing::key("Pagedown"));
        }
        assert!(seen.contains("PgUp PgDn for more"));
        for (key, about) in KEYS {
            assert!(seen.contains(key) && seen.contains(about), "{about}");
        }
        assert!(pane.screen.help_top < KEYS.len());
        for _ in 0..3 {
            pane.on_key(testing::key("Pageup"));
        }
        assert_eq!(pane.screen.help_top, 0);
        pane.on_key(testing::key("Pagedown"));
        pane.on_key(testing::key("?"));
        assert!(!pane.screen.help);
        pane.on_key(testing::key("?"));
        assert_eq!(pane.screen.help_top, 0);
    }

    #[test]
    fn a_tall_pane_needs_no_pages() {
        let mut pane = testing::pane();
        pane.on_key(testing::key("?"));
        let mut frame = Frame::new(80, 60);
        pane.draw_help(&mut frame);
        assert!(frame.ops.len() > KEYS.len());
    }
}

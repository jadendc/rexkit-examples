//! The last searches, listed on the empty search screen. They are kept on this computer only, can
//! be cleared, and can be turned off in the settings.

use super::{
    chrome::{accent_fill, quiet_fill},
    line, Mode, Spotify, View,
};
use crate::{settings, store};
use rexkit_block::{widgets::width, Frame, KeyEvent, MouseEvent, MouseKind, Style};
use std::fs;

const FILE: &str = "recent.json";
const MOST: usize = 10;
const CLEAR: &str = " clear ";

/// The searches, the latest first. None while they are off.
pub(super) fn kept() -> Vec<String> {
    if settings::get().recent_off {
        return Vec::new();
    }
    store::read(&store::path(FILE)).unwrap_or_default()
}

fn save(all: &[String]) {
    // If this fails, the list is as it was.
    let _ = store::write(&store::path(FILE), &all);
}

/// Notes a search.
pub(super) fn keep(query: &str) {
    if settings::get().recent_off {
        return;
    }
    let mut all = kept();
    all.retain(|one| one.to_lowercase() != query.to_lowercase());
    all.insert(0, query.to_owned());
    all.truncate(MOST);
    save(&all);
}

/// Forgets them all, also while they are off.
pub(super) fn clear() {
    let _ = fs::remove_file(store::path(FILE));
}

impl Spotify {
    /// The searches that the screen lists: only before anything was searched for.
    fn listed(&self) -> Vec<String> {
        let empty = self.screen.view == View::List
            && self.screen.trail.is_empty()
            && self.listing().source.is_none();
        let mut all = if empty { kept() } else { Vec::new() };
        // A heading, and below them a gap, the button and the line left under the rows.
        let room = self.body().1.saturating_sub(self.rows_from() + 4);
        all.truncate(usize::from(room));
        all
    }

    /// Draws them from row `top`, where the rows of a search would be.
    pub(super) fn draw_recent(&self, frame: &mut Frame, top: u16) {
        let all = self.listed();
        if all.is_empty() {
            return;
        }
        line(frame, 3, top, "Recent searches", Style::plain().bold());
        let browsing = matches!(self.screen.mode, Mode::Browse);
        let selected = self.screen.recent_at.min(all.len() - 1);
        let mut y = top;
        for (at, query) in all.iter().enumerate() {
            y += 1;
            let style = if browsing && at == selected {
                accent_fill()
            } else {
                Style::plain()
            };
            line(frame, 3, y, query, style);
        }
        frame.print_styled(3, y + 2, CLEAR, quiet_fill());
    }

    fn search_again(&mut self, query: &str) {
        self.screen.input.set(query.to_owned());
        self.screen.mode = Mode::Browse;
        keep(query);
        self.load_search();
    }

    /// `true` if the key was for them.
    pub(super) fn recent_key(&mut self, event: &KeyEvent) -> bool {
        let all = self.listed();
        if all.is_empty() || event.ctrl || event.alt {
            return false;
        }
        let last = all.len() - 1;
        let at = self.screen.recent_at.min(last);
        if matches!(self.screen.mode, Mode::Search) {
            // From the box down into them.
            if event.key != "Down" {
                return false;
            }
            self.screen.mode = Mode::Browse;
            self.screen.recent_at = 0;
            return true;
        }
        match event.key.as_str() {
            "Up" | "k" if at == 0 => self.screen.mode = Mode::Search,
            "Up" | "k" => self.screen.recent_at = at - 1,
            "Down" | "j" => self.screen.recent_at = (at + 1).min(last),
            "Enter" => self.search_again(&all[at]),
            "x" => {
                let mut rest = kept();
                rest.remove(at);
                save(&rest);
            }
            _ => return false,
        }
        true
    }

    /// `true` if the event was for them.
    pub(super) fn recent_mouse(&mut self, event: &MouseEvent) -> bool {
        let all = self.listed();
        if all.is_empty() || event.kind != MouseKind::Down {
            return false;
        }
        let Some(row) = event.y.checked_sub(self.rows_from() + 1) else {
            return false;
        };
        let row = usize::from(row);
        if let Some(query) = all.get(row) {
            self.search_again(query);
        } else if row == all.len() + 1 && (3..3 + width(CLEAR)).contains(&usize::from(event.x)) {
            clear();
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Source,
        state::Listing,
        testing::{self, key},
    };
    use rexkit_block::RexBlock;

    fn press(pane: &mut Spotify, keys: &[&str]) {
        for key in keys {
            pane.on_key(testing::key(key));
        }
    }

    fn searched() -> Option<String> {
        match Listing::load().source {
            Some(Source::Search { query, .. }) => Some(query),
            _ => None,
        }
    }

    /// The empty search screen, after searches for `queries`.
    fn pane(queries: &[&str]) -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(80, 30);
        for query in queries {
            keep(query);
        }
        press(&mut pane, &["/"]);
        pane
    }

    #[test]
    fn keeps_the_last_ten_once_each() {
        testing::login();
        for at in 0..12 {
            keep(&format!("q{at}"));
        }
        keep("Q5");
        let all = kept();
        assert_eq!(
            (all.len(), all[0].as_str(), all[1].as_str()),
            (10, "Q5", "q11")
        );
        assert!(!all.contains(&"q5".to_owned()));
    }

    #[test]
    fn nothing_is_kept_or_shown_while_off() {
        let pane = pane(&["old"]);
        assert!(testing::screen_of(&pane, 80, 30).contains("Recent searches"));
        assert!(settings::update(|settings| settings.recent_off = true).is_ok());
        keep("new");
        assert!(!testing::screen_of(&pane, 80, 30).contains("Recent searches"));
        assert!(settings::update(|settings| settings.recent_off = false).is_ok());
        assert_eq!(kept(), ["old"]);
    }

    #[test]
    fn a_search_is_noted_and_can_be_picked_again() {
        let mut pane = pane(&[]);
        press(&mut pane, &["a", "b", "Enter"]);
        assert_eq!(kept(), ["ab"]);
        press(
            &mut pane,
            &["/", "Backspace", "Backspace", "c", "Enter", "/"],
        );
        press(&mut pane, &["Down", "Down", "Down", "Up", "Down", "Enter"]);
        assert_eq!(searched(), Some("ab".to_owned()));
        assert_eq!(kept(), ["ab", "c"]);
        // Up from the first goes back to the box, and other keys pass.
        press(&mut pane, &["/", "Down", "k"]);
        assert!(matches!(pane.screen.mode, Mode::Search));
        press(&mut pane, &["Down", "j", "x"]);
        assert_eq!(kept(), ["ab"]);
        assert!(!pane.recent_key(&key("q")));
    }

    #[test]
    fn a_click_searches_or_clears() {
        let mut pane = pane(&["a", "b"]);
        let click = |pane: &mut Spotify, x, y| {
            pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
        };
        let top = pane.rows_from();
        click(&mut pane, 4, top);
        click(&mut pane, 40, top + 4);
        assert_eq!((kept().len(), searched()), (2, None));
        click(&mut pane, 4, top + 2);
        assert_eq!(searched(), Some("a".to_owned()));
        press(&mut pane, &["/"]);
        click(&mut pane, 4, top + 4);
        assert_eq!(kept(), Vec::<String>::new());
    }

    #[test]
    fn the_settings_turn_them_off_and_clear_them() {
        let mut pane = pane(&["a"]);
        press(&mut pane, &["Down", ","]);
        // Down until it shows, then a click on its line.
        let click = |pane: &mut Spotify, label: &str| {
            for _ in 0..30 {
                let mut frame = Frame::new(80, 30);
                pane.render(&mut frame);
                let row = frame
                    .ops
                    .iter()
                    .find(|op| op.spans.iter().any(|span| span.text == label));
                if let Some(y) = row.map(|op| op.y) {
                    return pane.on_mouse(testing::mouse(MouseKind::Down, 6, y));
                }
                pane.on_key(testing::key("Down"));
            }
        };
        click(&mut pane, "Recent searches");
        assert!(settings::get().recent_off);
        click(&mut pane, "Recent searches");
        assert_eq!(kept(), ["a"]);
        click(&mut pane, "Clear searches");
        assert_eq!(kept(), Vec::<String>::new());
    }
}

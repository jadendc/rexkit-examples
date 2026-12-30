//! Who gets which part of the pane: the view, the lyrics over it, and below both the bar.
//!
//! The lyrics take room of their own, so that nothing of a view, and no picture, is under them.
//! Views are drawn from the top left corner into a smaller frame, and ask `body` how large it is.
//!
//! ```text
//! side            full            strip
//! view  │ lyrics  lyrics          view
//! ──────┴───────  ──────          ──────
//!                                 lyrics
//! bar             bar             bar
//! ```
//!
//! Columns and rows count from 1.

use super::Spotify;
use crate::settings::{self, LyricLook, LyricMode};

/// The columns that a view keeps beside the panel, or else the lyrics take all.
const BESIDE: u16 = 44;
/// The rows that a view keeps above the strip.
const ABOVE: u16 = 10;
/// The fewest rows of a strip: its title and two more.
const STRIP: u16 = 3;
/// The rows of a line of large letters.
const LARGE: u16 = 3;

/// A part of the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect {
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) width: u16,
    pub(super) height: u16,
}

impl Rect {
    pub(super) fn contains(self, x: u16, y: u16) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Areas {
    /// The width and height of the frame that the view is drawn into. Its last row is the first
    /// that is not its own.
    pub(super) view: (u16, u16),
    pub(super) overlay: Option<Rect>,
    /// The lyrics take all, so no view is drawn or clicked.
    pub(super) hidden: bool,
}

/// The rows that the strip asks for: a title, and its lines with the space between them.
fn strip_rows(look: &LyricLook) -> u16 {
    let lines = u16::from(look.strip_lines());
    // Plain symbols have no half blocks.
    let large = look.large && !settings::get().plain;
    let tall = if large { LARGE } else { 1 };
    1 + lines * tall + lines.saturating_sub(1) * u16::from(look.spacing())
}

/// Parts a pane of `width` columns, whose bar starts at row `footer`.
fn split(width: u16, footer: u16, look: &LyricLook) -> Areas {
    // The rows above the bar.
    let rows = footer.saturating_sub(1);
    let full = Areas {
        view: (width, footer),
        overlay: Some(Rect {
            x: 1,
            y: 1,
            width,
            height: rows,
        }),
        hidden: true,
    };
    match look.mode {
        LyricMode::Full => full,
        LyricMode::Side => {
            let panel = look.panel_width();
            if width < panel + BESIDE {
                return full;
            }
            let left = width - panel;
            Areas {
                view: (left, footer),
                overlay: Some(Rect {
                    x: left + 1,
                    y: 1,
                    width: panel,
                    height: rows,
                }),
                hidden: false,
            }
        }
        LyricMode::Strip => {
            let room = footer.saturating_sub(ABOVE);
            if room < STRIP {
                return full;
            }
            let strip = strip_rows(look).min(room);
            Areas {
                view: (width, footer - strip),
                overlay: Some(Rect {
                    x: 1,
                    y: footer - strip,
                    width,
                    height: strip,
                }),
                hidden: false,
            }
        }
    }
}

impl Spotify {
    /// The first row of the bar, or the last of the pane where there is none.
    fn footer_of(&self, size: (u16, u16)) -> u16 {
        size.1 - self.bar_rows(size).saturating_sub(1)
    }

    pub(super) fn footer_top(&self) -> u16 {
        self.footer_of(self.size)
    }

    /// The parts of a pane of this size. Help and the actions menu are not shared with the lyrics.
    pub(super) fn areas_for(&self, size: (u16, u16)) -> Areas {
        let footer = self.footer_of(size);
        let away = self.screen.help || self.screen.menu.is_some();
        if !self.screen.lyrics_open || away {
            return Areas {
                view: (size.0, footer),
                overlay: None,
                hidden: false,
            };
        }
        split(size.0, footer, &settings::get().lyric_look)
    }

    /// The width and height that the view has.
    pub(super) fn body(&self) -> (u16, u16) {
        self.areas_for(self.size).view
    }

    pub(super) fn view_hidden(&self) -> bool {
        self.areas_for(self.size).hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(mode: LyricMode) -> LyricLook {
        let mut look = LyricLook::default();
        look.mode = mode;
        look
    }

    const fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn each_mode_leaves_the_view_its_own_part() {
        let side = split(100, 27, &look(LyricMode::Side));
        assert_eq!((side.view, side.hidden), ((66, 27), false));
        assert_eq!(side.overlay, Some(rect(67, 1, 34, 26)));
        // Too narrow for both.
        let narrow = split(77, 27, &look(LyricMode::Side));
        assert_eq!(narrow, split(77, 27, &look(LyricMode::Full)));
        assert_eq!(
            (narrow.overlay, narrow.hidden),
            (Some(rect(1, 1, 77, 26)), true)
        );

        let strip = split(100, 27, &look(LyricMode::Strip));
        assert_eq!(
            (strip.view, strip.overlay),
            ((100, 23), Some(rect(1, 23, 100, 4)))
        );
        let mut large = look(LyricMode::Strip);
        large.large = true;
        large.set_spacing(1);
        assert_eq!(split(100, 27, &large).view, (100, 15));
        // Cut to leave the view its rows, and given up where nothing would be left.
        assert_eq!(split(100, 15, &large).view, (100, 10));
        assert!(split(100, 12, &large).hidden);
        let area = rect(1, 23, 100, 4);
        let at = [(1, 23), (100, 26), (1, 22), (1, 27), (101, 23)];
        assert_eq!(
            at.map(|(x, y)| area.contains(x, y)),
            [true, true, false, false, false]
        );
    }
}

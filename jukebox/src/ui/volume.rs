//! The volume slider, on the player and in the bar under a list: `♪ ━━━━━●───── − 60% +`.
//! `−` and `+` move it by the chosen step, which a drag can't below 5%, and `♪` mutes.
//!
//! The knob takes whole cells. Between two, the line after it is heavy for half a cell, `●╾`, which
//! doubles the places that show.
//!
//! The knob follows a drag. Rex calls its moves `move`, which the installed Lua passes on (see
//! `install`), although Rex's documentation doesn't name them.

use super::{accent, chrome::bar_spans, Spotify, View};
use rexkit_block::{Frame, MouseEvent, MouseKind, Span, Style};

/// What a key or a turn of the wheel adds or takes.
/// How far a key or a turn of the wheel moves it.
pub(super) fn step() -> i8 {
    crate::settings::get().volume_step()
}
/// The fewest and the most cells of the bar.
const CELLS: (u16, u16) = (5, 20);
/// The columns around the bar: the note and its space, then a space and `NUMBER`.
const AROUND: u16 = 10;
/// The columns of the number between its two buttons: `− 100% +`, at most.
const NUMBER: u16 = 7;
/// The volume to go back to, where it was muted elsewhere.
const UNMUTED: u8 = 50;

/// Where the volume is.
#[derive(Debug, Clone, Copy)]
pub(super) struct Slider {
    pub(super) x: u16,
    pub(super) y: u16,
    /// The cells of its bar. 0 where only the number fits.
    pub(super) cells: u16,
    pub(super) volume: u8,
    /// Whether `−` and `+` are beside the number.
    pub(super) buttons: bool,
}

/// Whether a slider in `room` columns has its buttons.
pub(super) const fn buttons(room: u16) -> bool {
    room >= NUMBER
}

/// The cells of the bar of a slider in `room` columns, or 0.
pub(super) const fn cells(room: u16) -> u16 {
    let cells = room.saturating_sub(AROUND);
    if cells < CELLS.0 {
        0
    } else if cells > CELLS.1 {
        CELLS.1
    } else {
        cells
    }
}

impl Slider {
    fn number(self) -> String {
        format!("{}%", self.volume)
    }

    pub(super) fn width(self) -> u16 {
        if self.cells > 0 {
            self.cells + AROUND
        } else if self.buttons {
            NUMBER
        } else {
            // At most "100%".
            u16::try_from(self.number().len()).unwrap_or(4)
        }
    }

    /// What a press on `column` takes or adds: a button, or the space before it.
    fn button(self, column: u16) -> Option<i8> {
        let less = self.x + if self.cells == 0 { 0 } else { self.cells + 3 };
        let more = less + NUMBER - 1;
        let at = |button: u16| self.buttons && (column + 1 == button || column == button);
        if at(less) {
            Some(-step())
        } else {
            at(more).then(step)
        }
    }

    /// The column of the first cell of the bar.
    const fn bar(self) -> u16 {
        self.x + 2
    }

    /// The volume of the cell at `column`, or of the nearest end. Rounded up, so that the knob
    /// lands on that cell.
    fn at(self, column: u16) -> u8 {
        let last = self.cells.saturating_sub(1).max(1);
        let cell = column.saturating_sub(self.bar()).min(last);
        u8::try_from((u32::from(cell) * 100).div_ceil(u32::from(last))).unwrap_or(100)
    }

    pub(super) fn draw(self, frame: &mut Frame) {
        let accent = Style::plain().fg(accent());
        if self.cells == 0 {
            let number = if self.buttons {
                format!("−{:>4} +", self.number())
            } else {
                self.number()
            };
            frame.print_styled(self.x, self.y, number, accent);
            return;
        }
        let dim = Style::plain().dim();
        let mut spans = vec![Span::styled("♪ ", dim.clone())];
        // In halves of a cell, from the first to the last.
        let last = u64::from(self.cells - 1);
        let halves = u64::from(self.volume.min(100)) * 2 * last / 100;
        let [done, rest] = bar_spans(halves / 2, last, self.cells);
        spans.push(done);
        if halves % 2 == 1 {
            spans.push(Span::styled("╾", accent));
            spans.push(Span {
                text: rest.text.chars().skip(1).collect(),
                ..rest
            });
        } else {
            spans.push(rest);
        }
        spans.push(Span::styled(format!(" −{:>4} +", self.number()), dim));
        frame.print(self.x, self.y, spans);
    }
}

impl Spotify {
    /// The slider of the bar at the bottom with `foot`, else the player's. `None` where there is
    /// none, such as for a device without a volume.
    pub(super) fn slider(&self, foot: bool) -> Option<Slider> {
        let covered = self.screen.help || self.screen.menu.is_some() || self.view_hidden();
        match self.screen.view {
            _ if foot => self.bar_slider(self.size),
            View::Player if !covered => self.player_slider(self.body()),
            _ => None,
        }
    }

    /// Takes a press on the slider, what follows of that drag, and the wheel over it. `false` if the
    /// event is none of these.
    pub(super) fn volume_mouse(&mut self, event: &MouseEvent) -> bool {
        let dragged = std::mem::take(&mut self.screen.dragging);
        let in_bar = event.y >= self.footer_top();
        let foot = if dragged {
            self.screen.dragging_bar
        } else {
            in_bar
        };
        self.screen.dragging_bar = foot;
        let Some(slider) = self.slider(foot) else {
            return false;
        };
        let over = event.y == slider.y && (slider.x..slider.x + slider.width()).contains(&event.x);
        let on_bar = over && (slider.bar()..slider.bar() + slider.cells).contains(&event.x);
        let button = slider.button(event.x).filter(|_| over);
        // The note, which only a slider with a bar has.
        let note = over && slider.cells > 0 && event.x < slider.bar();
        match event.kind {
            MouseKind::Down if note => self.toggle_mute(),
            MouseKind::Down if button.is_some() => self.change_volume(button.unwrap_or(0)),
            MouseKind::ScrollUp if over => self.change_volume(step()),
            MouseKind::ScrollDown if over => self.change_volume(-step()),
            MouseKind::Down if on_bar => {
                self.screen.dragging = true;
                self.set_volume(slider.at(event.x));
            }
            MouseKind::Up if dragged => self.set_volume(slider.at(event.x)),
            MouseKind::Drag if dragged => {
                self.screen.dragging = true;
                // Only along the slider: after a release that got lost, the mouse may roam.
                if event.y == slider.y {
                    self.set_volume(slider.at(event.x));
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn change_volume(&mut self, by: i8) {
        if let Some(volume) = self.report.playback.as_ref().and_then(|now| now.volume) {
            self.set_volume(volume.saturating_add_signed(by).min(100));
        }
    }

    /// Silences, or brings back what there was before.
    fn toggle_mute(&mut self) {
        let Some(volume) = self.report.playback.as_ref().and_then(|now| now.volume) else {
            return;
        };
        let to = if volume == 0 {
            self.screen.unmuted.take().unwrap_or(UNMUTED)
        } else {
            self.screen.unmuted = Some(volume);
            0
        };
        self.set_volume(to);
    }

    /// Asks for nothing when the volume is that already.
    fn set_volume(&mut self, volume: u8) {
        let now = self.report.playback.as_ref().and_then(|now| now.volume);
        if now.is_some_and(|now| now != volume) {
            self.change(&["volume", &volume.to_string()], |now| {
                now.volume = Some(volume);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Playback,
        soloist::Player,
        state::{Queue, Report},
        testing,
    };
    use rexkit_block::RexBlock;

    fn pane(volume: Option<u8>, columns: u16) -> Spotify {
        let mut pane = testing::pane();
        Report {
            playback: Some(Playback {
                title: "A Fairly Long Song Title (Remastered)".to_owned(),
                artist: "Artist".to_owned(),
                duration_ms: 200_000,
                volume,
                repeat: "context".to_owned(),
                ..Playback::default()
            }),
            ..Report::default()
        }
        .save();
        pane.report = Report::load();
        pane.screen.player = Some(Player::App);
        pane.on_resize(columns, 24);
        pane
    }

    fn mouse(pane: &mut Spotify, kind: MouseKind, x: u16, y: u16) {
        pane.on_mouse(testing::mouse(kind, x, y));
    }

    fn volume(pane: &Spotify) -> Option<u8> {
        pane.report.playback.as_ref().and_then(|now| now.volume)
    }

    fn queued() -> Vec<String> {
        std::iter::from_fn(Queue::pop)
            .map(|words| words.join(" "))
            .collect()
    }

    fn drawn(pane: &Spotify) -> Vec<String> {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let text =
            |op: &rexkit_block::DrawOp| op.spans.iter().map(|one| one.text.as_str()).collect();
        frame.ops.iter().map(text).collect()
    }

    fn found(pane: &Spotify) -> Slider {
        let slider = pane.slider(pane.screen.view != View::Player);
        assert!(slider.is_some());
        slider.unwrap_or(Slider {
            x: 0,
            y: 0,
            cells: 0,
            volume: 0,
            buttons: false,
        })
    }

    #[test]
    fn the_knob_lands_on_the_cell_that_was_clicked() {
        for cells in CELLS.0..=CELLS.1 {
            let mut slider = Slider {
                x: 3,
                y: 1,
                cells,
                volume: 0,
                buttons: true,
            };
            for cell in 0..cells {
                slider.volume = slider.at(slider.bar() + cell);
                let mut frame = Frame::new(40, 2);
                slider.draw(&mut frame);
                let knob = frame.ops[0].spans[1].text.chars().count() - 1;
                assert_eq!(knob, usize::from(cell), "{cells}");
            }
            assert_eq!((slider.at(0), slider.at(99)), (0, 100));
        }
        assert_eq!([cells(14), cells(15), cells(40)], [0, 5, 20]);
    }

    fn bar_at(volume: u8, cells: u16) -> String {
        let mut frame = Frame::new(40, 2);
        Slider {
            x: 1,
            y: 1,
            cells,
            volume,
            buttons: true,
        }
        .draw(&mut frame);
        frame.ops[0]
            .spans
            .iter()
            .map(|one| one.text.as_str())
            .collect()
    }

    #[test]
    fn every_step_moves_the_bar_where_it_is_long_enough() {
        assert_eq!(bar_at(50, 11), "♪ ━━━━━●───── − 50% +");
        assert_eq!(bar_at(55, 11), "♪ ━━━━━●╾──── − 55% +");
        assert_eq!(bar_at(100, 11), "♪ ━━━━━━━━━━● −100% +");
        for cells in 11..=CELLS.1 {
            let bars: std::collections::BTreeSet<String> = (0..=20)
                .map(|step| {
                    bar_at(step * 5, cells)
                        .chars()
                        .take(usize::from(cells) + 2)
                        .collect()
                })
                .collect();
            assert_eq!(bars.len(), 21, "{cells}");
        }
        for volume in 0..=100 {
            let shown = bar_at(volume, 12);
            assert_eq!(shown.chars().count(), 12 + 10, "{shown}");
            println!("{shown}");
        }
    }

    #[test]
    fn a_click_a_drag_and_the_wheel_set_the_volume() {
        for (columns, view) in [(80, "w"), (50, "w"), (80, "b")] {
            let mut pane = pane(Some(60), columns);
            pane.on_key(testing::key(view));
            testing::started();
            let slider = found(&pane);
            let (bar, y) = (slider.bar(), slider.y);
            let end = bar + slider.cells - 1;
            assert!(drawn(&pane).iter().any(|text| text.starts_with("♪ ━")));
            mouse(&mut pane, MouseKind::Down, end, y);
            // Let go where it was pressed, so nothing more is asked for.
            mouse(&mut pane, MouseKind::Up, end, y);
            assert_eq!(queued(), ["volume 100"], "{columns} {view}");
            // Let go elsewhere, even off the row and past the end.
            mouse(&mut pane, MouseKind::Down, bar, y);
            mouse(&mut pane, MouseKind::Up, end + 30, y + 1);
            assert_eq!(volume(&pane), Some(100));
            // Moves, if they come, follow the mouse, and only the last is left to send.
            mouse(&mut pane, MouseKind::Down, bar + 1, y);
            mouse(&mut pane, MouseKind::Drag, bar + 2, y);
            mouse(&mut pane, MouseKind::Drag, bar, y);
            // Not off its row.
            mouse(&mut pane, MouseKind::Drag, end, y - 1);
            mouse(&mut pane, MouseKind::Up, bar, y);
            assert_eq!(queued(), ["volume 0"]);
            // The wheel, anywhere over it.
            mouse(&mut pane, MouseKind::ScrollUp, slider.x, y);
            mouse(
                &mut pane,
                MouseKind::ScrollUp,
                slider.x + slider.width() - 1,
                y,
            );
            mouse(&mut pane, MouseKind::ScrollDown, bar, y);
            assert_eq!(volume(&pane), Some(5));
            // Not beside it, and not a release or a move that began elsewhere.
            queued();
            for kind in [MouseKind::ScrollUp, MouseKind::Down] {
                mouse(&mut pane, kind, bar, y - 1);
            }
            mouse(&mut pane, MouseKind::Up, end, y);
            mouse(&mut pane, MouseKind::Drag, end, y);
            mouse(&mut pane, MouseKind::Down, slider.x + slider.width() - 3, y);
            assert!(!queued().iter().any(|one| one.starts_with("volume")));
        }
    }

    #[test]
    fn the_buttons_move_by_the_step_and_the_note_mutes() {
        assert!(crate::settings::update(|settings| settings.set_volume_step(1)).is_ok());
        for (columns, view) in [(80, "w"), (50, "w"), (80, "b")] {
            let mut pane = pane(Some(60), columns);
            pane.on_key(testing::key(view));
            testing::started();
            let slider = found(&pane);
            let (x, y, end) = (slider.x, slider.y, slider.x + slider.width() - 1);
            let less = x + slider.cells + 3;
            let row = drawn(&pane).into_iter().find(|text| text.starts_with('♪'));
            let at = row.and_then(|row| row.chars().position(|c| c == '−'));
            assert_eq!(at, Some(usize::from(less - x)), "{columns} {view}");
            mouse(&mut pane, MouseKind::Down, end, y);
            mouse(&mut pane, MouseKind::Up, end, y);
            mouse(&mut pane, MouseKind::Down, end - 1, y);
            assert_eq!(volume(&pane), Some(62));
            mouse(&mut pane, MouseKind::Down, less, y);
            assert_eq!(volume(&pane), Some(61));
            // The number between them does nothing.
            mouse(&mut pane, MouseKind::Down, less + 3, y);
            assert_eq!(volume(&pane), Some(61));
            mouse(&mut pane, MouseKind::Down, x, y);
            mouse(&mut pane, MouseKind::Up, x, y);
            assert_eq!(volume(&pane), Some(0));
            mouse(&mut pane, MouseKind::Down, x + 1, y);
            assert_eq!(volume(&pane), Some(61));
        }
        // Silent from elsewhere, and no volume at all.
        let mut silent = pane(Some(0), 80);
        let slider = found(&silent);
        mouse(&mut silent, MouseKind::Down, slider.x, slider.y);
        assert_eq!(volume(&silent), Some(UNMUTED));
        silent.report.playback = None;
        silent.toggle_mute();
        assert_eq!(volume(&silent), None);
    }

    #[test]
    fn narrow_panes_have_the_number_or_nothing() {
        let mut narrow = pane(Some(60), 36);
        let slider = found(&narrow);
        assert_eq!((slider.cells, slider.width()), (0, 7));
        assert!(drawn(&narrow).contains(&"− 60% +".to_owned()));
        // On the number.
        mouse(&mut narrow, MouseKind::Down, slider.x + 3, slider.y);
        assert_eq!(volume(&narrow), Some(60));
        mouse(&mut narrow, MouseKind::ScrollUp, slider.x, slider.y);
        assert_eq!(volume(&narrow), Some(65));
        mouse(&mut narrow, MouseKind::Down, slider.x + 6, slider.y);
        mouse(&mut narrow, MouseKind::Down, slider.x, slider.y);
        mouse(&mut narrow, MouseKind::Down, slider.x, slider.y);
        assert_eq!(volume(&narrow), Some(60));
        // Where the buttons don't fit, there is the number alone.
        let bare = Slider {
            buttons: false,
            ..slider
        };
        let mut frame = Frame::new(40, 30);
        bare.draw(&mut frame);
        assert_eq!((bare.width(), bare.button(bare.x)), (3, None));
        assert_eq!(frame.ops[0].spans[0].text, "60%");
        assert_eq!(found(&pane(Some(60), 34)).width(), 3);
        // No room for the number either, and no slider in the bar of a list this narrow.
        assert!(pane(Some(60), 26).slider(false).is_none());
        for columns in [44, 59] {
            let mut listed = pane(Some(60), columns);
            listed.on_key(testing::key("b"));
            assert!(listed.slider(true).is_none(), "{columns}");
        }
    }

    #[test]
    fn a_device_without_a_volume_has_no_slider() {
        for view in ["w", "b", "l"] {
            let mut pane = pane(None, 80);
            pane.on_key(testing::key(view));
            assert!(pane.slider(pane.screen.view != View::Player).is_none());
            assert!(!drawn(&pane).iter().any(|text| text.contains('%')));
            pane.on_key(testing::key("+"));
            assert_eq!(queued(), Vec::<String>::new());
        }
    }

    #[test]
    fn prints_the_sliders() {
        for (columns, view) in [(80, "w"), (50, "w"), (80, "b")] {
            let mut pane = pane(Some(60), columns);
            pane.on_key(testing::key(view));
            let slider = found(&pane);
            let row: Vec<String> = {
                let mut frame = Frame::new(columns, 24);
                pane.render(&mut frame);
                let mut cells = vec![' '; usize::from(columns)];
                for op in frame.ops.iter().filter(|op| op.y == slider.y) {
                    let text = op.spans.iter().flat_map(|one| one.text.chars());
                    for (cell, c) in cells.iter_mut().skip(usize::from(op.x - 1)).zip(text) {
                        *cell = c;
                    }
                }
                vec![cells.into_iter().collect()]
            };
            println!("{columns} {view}|{}|", row.concat());
        }
    }
}

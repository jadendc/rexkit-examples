//! The part of the settings page for how the lyrics look.

use super::{
    settings::{heading, row, switch, turn, Key, Row, COLORS},
    Spotify,
};
use crate::settings::{self, Align, LyricLook, LyricMode};

/// Panels behind the words. Nothing is the pane's own.
const BACKGROUNDS: [(&str, &str); 4] = [
    ("black", "#000000"),
    ("gray", "#1e1e1e"),
    ("navy", "#101830"),
    ("white", "#ffffff"),
];
const WIDTHS: [u16; 6] = [24, 30, 34, 40, 50, 60];
const OPACITIES: [u8; 10] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
const STRIP_LINES: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lyric {
    Mode,
    Large,
    Bold,
    Italic,
    Align,
    Spacing,
    StripLines,
    Width,
    Current,
    Other,
    Background,
    Opacity,
}

/// The color after `now` among the usual one, which is empty, and `presets`.
fn next_color(now: Option<String>, presets: &[(&str, &str)], by: isize) -> String {
    let all: Vec<&str> = std::iter::once("")
        .chain(presets.iter().map(|&(_, color)| color))
        .collect();
    let now = now.unwrap_or_default();
    let now = all.iter().copied().find(|&color| color == now);
    turn(&all, now.unwrap_or(""), by).to_owned()
}

pub(super) fn change(look: &mut LyricLook, key: Lyric, by: isize) {
    let flip = |on: &mut bool| *on = !*on;
    match key {
        Lyric::Mode => {
            let all = [LyricMode::Side, LyricMode::Full, LyricMode::Strip];
            look.mode = turn(&all, look.mode, by);
        }
        Lyric::Large => flip(&mut look.large),
        Lyric::Bold => flip(&mut look.bold),
        Lyric::Italic => flip(&mut look.italic),
        Lyric::Align => {
            let all = [Align::Left, Align::Center, Align::Right];
            look.align = turn(&all, look.align, by);
        }
        Lyric::Spacing => look.set_spacing(turn(&[0, 1, 2], look.spacing(), by)),
        Lyric::StripLines => look.set_strip_lines(turn(&STRIP_LINES, look.strip_lines(), by)),
        Lyric::Width => look.set_panel_width(turn(&WIDTHS, look.panel_width(), by)),
        Lyric::Current => {
            let color = next_color(look.current_color(), &COLORS, by);
            look.set_current_color(&color);
        }
        Lyric::Other => {
            let color = next_color(look.other_color(), &COLORS, by);
            look.set_other_color(&color);
        }
        Lyric::Background => {
            let color = next_color(look.background(), &BACKGROUNDS, by);
            look.set_background(&color);
        }
        Lyric::Opacity => look.set_opacity(turn(&OPACITIES, look.opacity(), by)),
    }
}

/// Takes a typed color for a setting that has one. `false` for any other.
pub(super) fn set_color(look: &mut LyricLook, key: Lyric, color: &str) -> bool {
    match key {
        Lyric::Current => look.set_current_color(color),
        Lyric::Other => look.set_other_color(color),
        Lyric::Background => look.set_background(color),
        _ => return false,
    }
    true
}

impl Spotify {
    pub(super) fn lyric_rows() -> Vec<Row> {
        let now = settings::get();
        let look = &now.lyric_look;
        let mode = match look.mode {
            LyricMode::Side => "side panel",
            LyricMode::Full => "full",
            LyricMode::Strip => "bottom strip",
        };
        let align = match look.align {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        };
        let color = |key, label, chosen: Option<String>, usual: &str, presets: &[(&str, &str)]| {
            let value = chosen.map_or_else(
                || usual.to_owned(),
                |chosen| {
                    let preset = presets.iter().find(|(_, color)| *color == chosen);
                    preset.map_or_else(|| chosen.clone(), |(name, _)| (*name).to_owned())
                },
            );
            let note = "Left, right, or type six hex digits.";
            row(Key::Lyric(key), label, value, &[note])
        };
        let lyric =
            |key, label, value: String, notes: &[&str]| row(Key::Lyric(key), label, value, notes);
        let on = |on| switch(on).to_owned();
        vec![
            heading("Lyrics: l shows them"),
            lyric(
                Lyric::Mode,
                "Shown as",
                mode.to_owned(),
                &["A pane too narrow or short for a side panel or strip shows them full."],
            ),
            lyric(
                Lyric::Large,
                "Large letters",
                on(look.large),
                &["Half blocks. Lines with other than plain Latin letters stay normal. The font is Rex's own."],
            ),
            lyric(Lyric::Bold, "Bold", on(look.bold), &[]),
            lyric(Lyric::Italic, "Italic", on(look.italic), &[]),
            lyric(Lyric::Align, "Alignment", align.to_owned(), &[]),
            lyric(Lyric::Spacing, "Line spacing", look.spacing().to_string(), &[]),
            lyric(
                Lyric::StripLines,
                "Lines in the strip",
                look.strip_lines().to_string(),
                &[],
            ),
            lyric(
                Lyric::Width,
                "Panel width",
                format!("{} columns", look.panel_width()),
                &[],
            ),
            color(Lyric::Current, "Current line color", look.current_color(), "accent", &COLORS),
            color(Lyric::Other, "Other lines color", look.other_color(), "dim", &COLORS),
            color(Lyric::Background, "Background", look.background(), "none", &BACKGROUNDS),
            lyric(
                Lyric::Opacity,
                "Opacity",
                format!("{}%", look.opacity()),
                &["Fades the colors toward the background. Nothing shows through."],
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use rexkit_block::RexBlock;

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        pane.on_resize(100, 90);
        pane.on_key(testing::key(","));
        pane
    }

    fn choose(pane: &mut Spotify, key: Lyric) {
        for at in 0..60 {
            pane.screen.setting = at;
            pane.screen.hex.clear();
            if pane.picked_setting() == Some(Key::Lyric(key)) {
                return;
            }
        }
        assert_eq!(pane.picked_setting(), Some(Key::Lyric(key)));
    }

    fn press(pane: &mut Spotify, key: Lyric, keys: &[&str]) -> LyricLook {
        choose(pane, key);
        for one in keys {
            pane.on_key(testing::key(one));
        }
        settings::get().lyric_look.clone()
    }

    #[test]
    fn each_setting_of_the_lyrics_turns() {
        let mut pane = pane();
        let pane = &mut pane;
        assert_eq!(press(pane, Lyric::Mode, &["Right"]).mode, LyricMode::Full);
        assert_eq!(press(pane, Lyric::Mode, &["Right"]).mode, LyricMode::Strip);
        assert!(press(pane, Lyric::Large, &["Enter"]).large);
        assert!(press(pane, Lyric::Bold, &["Enter"]).bold);
        assert!(press(pane, Lyric::Italic, &["Enter"]).italic);
        assert_eq!(press(pane, Lyric::Align, &["Left"]).align, Align::Right);
        assert_eq!(press(pane, Lyric::Spacing, &["Right"]).spacing(), 1);
        assert_eq!(press(pane, Lyric::StripLines, &["Right"]).strip_lines(), 4);
        assert_eq!(press(pane, Lyric::Width, &["Left"]).panel_width(), 30);
        assert_eq!(press(pane, Lyric::Opacity, &["Right"]).opacity(), 10);
        let screen = testing::screen_of(pane, 100, 90);
        for says in [
            "bottom strip",
            "30 columns",
            "10%",
            "right",
            "accent",
            "dim",
            "none",
        ] {
            assert!(screen.contains(says), "{says}: {screen}");
        }
        assert_eq!(press(pane, Lyric::Mode, &["Right"]).mode, LyricMode::Side);
        assert!(testing::screen_of(pane, 100, 90).contains("side panel"));
    }

    #[test]
    fn their_colors_are_presets_or_typed() {
        let mut pane = pane();
        let pane = &mut pane;
        let color = press(pane, Lyric::Current, &["Right"]).current_color();
        assert_eq!(color.as_deref(), Some(COLORS[0].1));
        assert_eq!(press(pane, Lyric::Current, &["Left"]).current_color(), None);
        let color = press(pane, Lyric::Other, &["Left"]).other_color();
        assert_eq!(color.as_deref(), Some("#ffffff"));
        let look = press(pane, Lyric::Background, &["Right"]);
        assert_eq!(look.background().as_deref(), Some("#000000"));
        let typed = ["1", "2", "3", "4", "5", "6"];
        let look = press(pane, Lyric::Background, &typed);
        assert_eq!(look.background().as_deref(), Some("#123456"));
        assert!(testing::screen_of(pane, 100, 90).contains("#123456"));
        pane.on_paste("#abcdef");
        let now = settings::get();
        assert_eq!(now.lyric_look.background().as_deref(), Some("#abcdef"));
        // The accent is left alone, and a setting without a color takes none.
        assert_eq!(now.accent(), settings::ACCENT);
        let before = press(pane, Lyric::Bold, &[]);
        assert_eq!(press(pane, Lyric::Bold, &typed), before);
    }

    #[test]
    fn a_mode_that_takes_all_leaves_the_settings_in_sight() {
        let mut pane = pane();
        pane.on_key(testing::key("l"));
        press(&mut pane, Lyric::Mode, &["Right"]);
        assert!(!pane.screen.lyrics_open);
    }
}

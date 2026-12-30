//! Large letters for the lyrics, made of half blocks: five pixels high, on three rows of the pane.
//! Only plain Latin letters, digits and punctuation can be drawn; other lines stay as they are.

/// The rows of a line.
pub(super) const ROWS: usize = 3;
/// The pixels down a letter.
const HIGH: usize = 5;

/// The pixels of a letter: how wide it is, and its five rows from the top, the first in the highest
/// bits. Most are 3 wide, so that a row is an octal digit.
const fn glyph(letter: char) -> Option<(usize, u32)> {
    let narrow = match letter.to_ascii_uppercase() {
        'M' => return Some((5, 0b10001_11011_10101_10001_10001)),
        'W' => return Some((5, 0b10001_10001_10101_11011_10001)),
        'N' => return Some((4, 0b1001_1101_1011_1001_1001)),
        ' ' => return Some((1, 0)),
        'A' => 0o25755,
        'B' => 0o65656,
        'C' => 0o34443,
        'D' => 0o65556,
        'E' => 0o74647,
        'F' => 0o74644,
        'G' => 0o34553,
        'H' => 0o55755,
        'I' => 0o72227,
        'J' => 0o11152,
        'K' => 0o55655,
        'L' => 0o44447,
        'O' => 0o25552,
        'P' => 0o65644,
        'Q' => 0o25563,
        'R' => 0o65655,
        'S' => 0o34216,
        'T' => 0o72222,
        'U' => 0o55557,
        'V' => 0o55552,
        'X' => 0o55255,
        'Y' => 0o55222,
        'Z' => 0o71247,
        '0' => 0o75557,
        '1' => 0o26227,
        '2' => 0o61247,
        '3' => 0o61216,
        '4' => 0o55711,
        '5' => 0o74616,
        '6' => 0o34757,
        '7' => 0o71222,
        '8' => 0o75757,
        '9' => 0o75716,
        '.' => 0o00002,
        ',' => 0o00024,
        '\'' | '’' | '‘' => 0o22000,
        '"' | '“' | '”' => 0o55000,
        '!' => 0o22202,
        '?' => 0o61202,
        '-' | '–' | '—' => 0o00700,
        ':' => 0o02020,
        ';' => 0o02024,
        '(' => 0o12221,
        ')' => 0o42224,
        '&' => 0o25253,
        '/' => 0o11244,
        _ => return None,
    };
    Some((3, narrow))
}

/// Whether all of `text` can be drawn.
pub(super) fn draws(text: &str) -> bool {
    text.chars().all(|letter| glyph(letter).is_some())
}

/// The columns that `text` takes, with a column between letters.
pub(super) fn width(text: &str) -> usize {
    let letters = text.chars().filter_map(glyph);
    letters
        .map(|(wide, _)| wide + 1)
        .sum::<usize>()
        .saturating_sub(1)
}

/// The three rows of `text`.
pub(super) fn rows(text: &str) -> [String; ROWS] {
    let mut rows: [String; ROWS] = Default::default();
    for (at, (wide, pixels)) in text.chars().filter_map(glyph).enumerate() {
        let on = |x: usize, y: usize| {
            y < HIGH && pixels >> ((HIGH - 1 - y) * wide + wide - 1 - x) & 1 == 1
        };
        for (row, line) in rows.iter_mut().enumerate() {
            if at > 0 {
                line.push(' ');
            }
            line.extend(
                (0..wide).map(|x| match (on(x, row * 2), on(x, row * 2 + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                }),
            );
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_letters_with_half_blocks() {
        assert_eq!(rows("Hi"), ["█ █ ▀█▀", "█▀█  █ ", "▀ ▀ ▀▀▀"]);
        assert_eq!(width("Hi"), 7);
        assert_eq!(width("MN W"), 5 + 1 + 4 + 1 + 1 + 1 + 5);
        assert_eq!(width(""), 0);
    }

    #[test]
    fn every_letter_has_its_width_on_every_row() {
        let all = "ABCDEFGHIJKLMNOPQRSTUVWXYZabc0123456789 .,'’‘\"“”!?-–—:;()&/";
        assert!(draws(all));
        for row in rows(all) {
            assert_eq!(row.chars().count(), width(all));
        }
        for other in ["é", "日本", "a*b"] {
            assert!(!draws(other), "{other}");
        }
    }
}

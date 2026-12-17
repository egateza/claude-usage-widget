//! Tray icons: a 16×16 pixel-art head of each pet character, with an
//! expression for the current mood.
//!
//! The heads live in `assets/tray-heads.json` (same palettes as the pet
//! renderer). In a grid, `.` is transparent, `E` an eye pixel and `H` an eye
//! glint; `skin` names the colour around the eyes, used to close them. Moods
//! change the eyes and add a small mark in the top-right corner:
//!
//! | mood    | eyes   | mark                 |
//! |---------|--------|----------------------|
//! | idle    | open   | –                    |
//! | alert   | open   | small sweat drop     |
//! | panic   | open   | big sweat drop       |
//! | sleep   | closed | "z"                  |
//! | fresh   | happy  | sparkle              |
//! | offline | closed | – (grey, faded)      |
//!
//! Icons are drawn at an integer scale (nearest neighbour) so they stay sharp.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::aggregate::Mood;

/// Grid size in icon pixels.
pub const GRID: u32 = 16;

const HEADS_JSON: &str = include_str!("../assets/tray-heads.json");

#[derive(Debug, Deserialize)]
struct Head {
    skin: char,
    palette: HashMap<char, String>,
    grid: Vec<String>,
}

fn heads() -> &'static HashMap<String, Head> {
    static HEADS: OnceLock<HashMap<String, Head>> = OnceLock::new();
    HEADS.get_or_init(|| serde_json::from_str(HEADS_JSON).expect("tray-heads.json is invalid"))
}

type Rgba = [u8; 4];

fn color(hex: &str) -> Rgba {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

/// Marks drawn over the top-right corner: (x, y, colour) with `o` outline,
/// `f` fill, `h` highlight.
const SWEAT_SMALL: &[(u32, u32, char)] = &[
    (14, 2, 'o'),
    (13, 3, 'o'),
    (14, 3, 'f'),
    (15, 3, 'o'),
    (13, 4, 'o'),
    (14, 4, 'f'),
    (15, 4, 'o'),
    (14, 5, 'o'),
];
const SWEAT_BIG: &[(u32, u32, char)] = &[
    (13, 0, 'o'),
    (12, 1, 'o'),
    (13, 1, 'f'),
    (14, 1, 'o'),
    (11, 2, 'o'),
    (12, 2, 'h'),
    (13, 2, 'f'),
    (14, 2, 'f'),
    (15, 2, 'o'),
    (11, 3, 'o'),
    (12, 3, 'f'),
    (13, 3, 'f'),
    (14, 3, 'f'),
    (15, 3, 'o'),
    (12, 4, 'o'),
    (13, 4, 'o'),
    (14, 4, 'o'),
];
const ZZZ: &[(u32, u32, char)] = &[
    (11, 0, 'o'),
    (12, 0, 'o'),
    (13, 0, 'o'),
    (14, 0, 'o'),
    (15, 0, 'o'),
    (11, 1, 'o'),
    (12, 1, 'f'),
    (13, 1, 'f'),
    (14, 1, 'f'),
    (15, 1, 'o'),
    (12, 2, 'o'),
    (13, 2, 'o'),
    (14, 2, 'f'),
    (15, 2, 'o'),
    (11, 3, 'o'),
    (12, 3, 'o'),
    (13, 3, 'f'),
    (14, 3, 'o'),
    (11, 4, 'o'),
    (12, 4, 'f'),
    (13, 4, 'f'),
    (14, 4, 'f'),
    (15, 4, 'o'),
    (11, 5, 'o'),
    (12, 5, 'o'),
    (13, 5, 'o'),
    (14, 5, 'o'),
    (15, 5, 'o'),
];
const SPARKLE: &[(u32, u32, char)] = &[
    (13, 0, 'f'),
    (12, 1, 'f'),
    (13, 1, 'h'),
    (14, 1, 'f'),
    (13, 2, 'f'),
];

/// Pixels of a mark and its outline, fill and highlight colours.
type Mark = (&'static [(u32, u32, char)], [Rgba; 3]);

fn mark(mood: Mood) -> Option<Mark> {
    let sweat = [color("#1b3a5c"), color("#7ec8f0"), color("#e6f6ff")];
    match mood {
        Mood::Alert => Some((SWEAT_SMALL, sweat)),
        Mood::Panic => Some((SWEAT_BIG, sweat)),
        Mood::Sleep => Some((ZZZ, [color("#1b2440"), color("#ffffff"), color("#ffffff")])),
        Mood::Fresh => Some((
            SPARKLE,
            [color("#000000"), color("#ffd54a"), color("#fff6c2")],
        )),
        Mood::Idle | Mood::Offline => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open,
    Closed,
    Happy,
}

/// Characters with a tray head.
pub fn characters() -> Vec<&'static str> {
    let mut names: Vec<_> = heads().keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

/// RGBA pixels of a `GRID * scale` square icon, or `None` for an unknown
/// character.
pub fn render(character: &str, mood: Mood, scale: u32) -> Option<Vec<u8>> {
    let head = heads().get(character)?;
    let n = GRID as usize;
    let mut px: Vec<Option<Rgba>> = vec![None; n * n];
    let mut eye_cells = Vec::new();
    for (y, row) in head.grid.iter().enumerate().take(n) {
        for (x, ch) in row.chars().enumerate().take(n) {
            if ch == 'E' || ch == 'H' {
                eye_cells.push((x, y));
            }
            px[y * n + x] = head.palette.get(&ch).map(|c| color(c));
        }
    }

    let eyes = match mood {
        Mood::Sleep | Mood::Offline => Eyes::Closed,
        Mood::Fresh => Eyes::Happy,
        _ => Eyes::Open,
    };
    if eyes != Eyes::Open {
        let skin = head.palette.get(&head.skin).map(|c| color(c));
        let eye = head.palette.get(&'E').map(|c| color(c));
        for &(x, y) in &eye_cells {
            px[y * n + x] = skin;
        }
        // One line per eye: its bottom row when closed, its top row when happy.
        for side in [0..n / 2, n / 2..n] {
            let cells: Vec<_> = eye_cells.iter().filter(|(x, _)| side.contains(x)).collect();
            let Some(row) = (if eyes == Eyes::Closed {
                cells.iter().map(|(_, y)| *y).max()
            } else {
                cells.iter().map(|(_, y)| *y).min()
            }) else {
                continue;
            };
            for &&(x, _) in &cells {
                px[row * n + x] = eye;
            }
        }
    }

    if let Some((pixels, [outline, fill, light])) = mark(mood) {
        for &(x, y, kind) in pixels {
            px[y as usize * n + x as usize] = Some(match kind {
                'o' => outline,
                'h' => light,
                _ => fill,
            });
        }
    }

    if mood == Mood::Offline {
        for p in px.iter_mut().flatten() {
            let luma =
                (0.3 * f32::from(p[0]) + 0.59 * f32::from(p[1]) + 0.11 * f32::from(p[2])) as u8;
            *p = [luma, luma, luma, 150];
        }
    }

    let scale = scale.max(1) as usize;
    let side = n * scale;
    let mut out = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            if let Some(c) = px[(y / scale) * n + x / scale] {
                out[(y * side + x) * 4..][..4].copy_from_slice(&c);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CHARACTERS;

    #[test]
    fn every_pet_character_has_a_valid_head() {
        let mut expected: Vec<_> = CHARACTERS.to_vec();
        expected.sort_unstable();
        assert_eq!(characters(), expected);
        for (name, head) in heads() {
            assert_eq!(head.grid.len(), GRID as usize, "{name}: rows");
            for row in &head.grid {
                assert_eq!(row.chars().count(), GRID as usize, "{name}: {row}");
                for ch in row.chars().filter(|c| *c != '.') {
                    assert!(head.palette.contains_key(&ch), "{name}: no colour for {ch}");
                }
            }
            assert!(head.palette.contains_key(&head.skin), "{name}: skin");
            assert!(head.palette.contains_key(&'E'), "{name}: eye colour");
            assert!(head.grid.concat().contains('E'), "{name}: no eyes");
        }
    }

    #[test]
    fn renders_every_mood_at_any_scale() {
        let moods = [
            Mood::Idle,
            Mood::Alert,
            Mood::Panic,
            Mood::Sleep,
            Mood::Fresh,
            Mood::Offline,
        ];
        for name in characters() {
            let idle = render(name, Mood::Idle, 1).unwrap();
            assert_eq!(idle.len(), 16 * 16 * 4);
            assert!(idle.chunks(4).any(|p| p[3] == 255), "{name} is empty");
            for mood in moods {
                let icon = render(name, mood, 2).unwrap();
                assert_eq!(icon.len(), 32 * 32 * 4);
                if mood != Mood::Idle {
                    assert_ne!(
                        render(name, mood, 1).unwrap(),
                        idle,
                        "{name}: {mood:?} looks idle"
                    );
                }
            }
        }
        assert!(render("unknown", Mood::Idle, 1).is_none());
    }

    #[test]
    fn offline_is_grey_and_faded() {
        let icon = render("cat", Mood::Offline, 1).unwrap();
        for p in icon.chunks(4).filter(|p| p[3] > 0) {
            assert_eq!((p[0], p[3]), (p[1], 150));
            assert_eq!(p[1], p[2]);
        }
    }
}

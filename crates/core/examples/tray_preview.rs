//! Dev tool: preview sheet of every tray icon (character × mood).
//! `cargo run -p cuw-core --example tray_preview -- out.png`
//!
//! Per character: the six moods at real size (16 px) on a dark and a light
//! taskbar, then the same six enlarged 6×.

use cuw_core::aggregate::Mood;
use cuw_core::tray_icon::{self, GRID};

const MOODS: [Mood; 6] = [
    Mood::Idle,
    Mood::Alert,
    Mood::Panic,
    Mood::Sleep,
    Mood::Fresh,
    Mood::Offline,
];
const ZOOM: u32 = 6;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "tray-preview.png".into());
    let names = tray_icon::characters();
    let small = GRID + 8;
    let big = GRID * ZOOM + 8;
    let width = small * 6 + 16 + big * 6;
    let row_h = big;
    let height = row_h * names.len() as u32;
    let mut img = vec![0u8; (width * height * 4) as usize];
    let mut fill = |x0: u32, y0: u32, w: u32, h: u32, c: [u8; 4]| {
        for y in y0..(y0 + h).min(height) {
            for x in x0..(x0 + w).min(width) {
                let o = ((y * width + x) * 4) as usize;
                img[o..o + 4].copy_from_slice(&c);
            }
        }
    };
    fill(0, 0, width, height, [64, 64, 64, 255]);
    let mut blits = Vec::new();
    for (row, name) in names.iter().enumerate() {
        let y0 = row as u32 * row_h;
        fill(0, y0, small * 6, row_h / 2, [32, 32, 32, 255]);
        fill(
            0,
            y0 + row_h / 2,
            small * 6,
            row_h / 2,
            [238, 238, 238, 255],
        );
        for (i, mood) in MOODS.iter().enumerate() {
            let one = tray_icon::render(name, *mood, 1).unwrap();
            let x = i as u32 * small + 4;
            blits.push((one.clone(), GRID, x, y0 + row_h / 4 - GRID / 2));
            blits.push((one, GRID, x, y0 + 3 * row_h / 4 - GRID / 2));
            let zoomed = tray_icon::render(name, *mood, ZOOM).unwrap();
            blits.push((
                zoomed,
                GRID * ZOOM,
                small * 6 + 16 + i as u32 * big + 4,
                y0 + 4,
            ));
        }
    }
    for (pixels, side, x0, y0) in blits {
        for y in 0..side {
            for x in 0..side {
                let s = ((y * side + x) * 4) as usize;
                let a = u32::from(pixels[s + 3]);
                if a == 0 {
                    continue;
                }
                let o = (((y0 + y) * width + x0 + x) * 4) as usize;
                for c in 0..3 {
                    let blended =
                        (u32::from(pixels[s + c]) * a + u32::from(img[o + c]) * (255 - a)) / 255;
                    img[o + c] = blended as u8;
                }
            }
        }
    }
    std::fs::write(&out, png(width, height, &img)).unwrap();
    println!(
        "wrote {out} ({} characters × {} moods)",
        names.len(),
        MOODS.len()
    );
}

/// Minimal PNG writer: RGBA, deflate "stored" blocks (no compression).
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for row in rgba.chunks((w * 4) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<_> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    for (kind, data) in [(*b"IHDR", ihdr), (*b"IDAT", z), (*b"IEND", Vec::new())] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend_from_slice(&data);
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&crc32(&chunk).to_be_bytes());
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

// Generates the "CUW" installer icon: a pixel-art badge in the mascot palette.
// usage: node scripts/installer-icon.cjs src-tauri/icons/installer.ico <preview.png> [source-1024.png]
const fs = require('fs'), zlib = require('zlib');

const C = {
  '.': null,
  o: [0x3b, 0x24, 0x18], // outline (mascot dark brown)
  b: [0xd9, 0x77, 0x57], // Claude coral body
  h: [0xe8, 0x9a, 0x78], // top highlight
  s: [0xb8, 0x5c, 0x3e], // bottom shade
  t: [0xff, 0xf1, 0xe6], // letters (cream)
  d: [0x7a, 0x38, 0x22], // letter shadow / bar track
  g: [0x5c, 0xc8, 0x8a], // bar fill
};

function canvas(n) { return Array.from({ length: n }, () => Array(n).fill('.')); }
function rect(g, x0, y0, x1, y1, c) { for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) g[y][x] = c; }

// Rounded badge: outline ring, highlight top rows, shade bottom rows.
function badge(n, r) {
  const g = canvas(n);
  const inside = (x, y, pad) => {
    const lo = pad, hi = n - 1 - pad, rr = Math.max(r - pad, 0);
    if (x < lo || x > hi || y < lo || y > hi) return false;
    const cx = x < lo + rr ? lo + rr : x > hi - rr ? hi - rr : x;
    const cy = y < lo + rr ? lo + rr : y > hi - rr ? hi - rr : y;
    return (x - cx) ** 2 + (y - cy) ** 2 <= (rr + 0.35) ** 2;
  };
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    if (inside(x, y, 1)) g[y][x] = 'b';
    else if (inside(x, y, 0)) g[y][x] = 'o';
  }
  const band = Math.max(1, Math.round(n / 16));
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    if (g[y][x] !== 'b') continue;
    if (!inside(x, y - band, 1)) g[y][x] = 'h';
    else if (!inside(x, y + band, 1)) g[y][x] = 's';
  }
  return g;
}

function glyphs(g, rows, x, y, shadow) {
  rows.forEach((row, dy) => [...row].forEach((ch, dx) => {
    if (ch !== '#') return;
    if (shadow && g[y + dy + 1][x + dx] !== 't') g[y + dy + 1][x + dx] = 'd';
    g[y + dy][x + dx] = 't';
  }));
}

// 5x7 font for the 32px master.
const F5 = {
  C: ['.###.', '#...#', '#....', '#....', '#....', '#...#', '.###.'],
  U: ['#...#', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
  W: ['#...#', '#...#', '#...#', '#.#.#', '#.#.#', '##.##', '#...#'],
};
function big() {
  const g = badge(32, 6);
  const x0 = Math.floor((32 - 17) / 2);
  ['C', 'U', 'W'].forEach((k, i) => glyphs(g, F5[k], x0 + i * 6, 8, true));
  rect(g, 8, 20, 23, 22, 'o');       // usage bar frame
  rect(g, 9, 21, 22, 21, 'd');       // track
  rect(g, 9, 21, 18, 21, 'g');       // ~70% filled
  return g;
}

// Hand-tuned 16px version (3x5 C/U, 5x5 W).
function small() {
  const g = badge(16, 3);
  glyphs(g, ['.##', '#..', '#..', '#..', '.##'], 2, 4, false);
  glyphs(g, ['#.#', '#.#', '#.#', '#.#', '###'], 6, 4, false);
  glyphs(g, ['#...#', '#...#', '#.#.#', '#.#.#', '.#.#.'], 10, 4, false);
  rect(g, 3, 11, 12, 11, 'd');
  rect(g, 3, 11, 9, 11, 'g');
  return g;
}

function rgba(g, scale) {
  const n = g.length * scale, buf = Buffer.alloc(n * n * 4);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const c = C[g[Math.floor(y / scale)][Math.floor(x / scale)]];
    if (!c) continue;
    buf.set([...c, 255], (y * n + x) * 4);
  }
  return { n, buf };
}

function crc32(b) { let c, crc = ~0; for (const v of b) { c = (crc ^ v) & 0xff; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; crc = (crc >>> 8) ^ c; } return ~crc >>> 0; }
function png({ n, buf }) {
  const chunk = (t, d) => { const l = Buffer.alloc(4); l.writeUInt32BE(d.length); const td = Buffer.concat([Buffer.from(t), d]); const c = Buffer.alloc(4); c.writeUInt32BE(crc32(td)); return Buffer.concat([l, td, c]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(n, 0); ihdr.writeUInt32BE(n, 4); ihdr[8] = 8; ihdr[9] = 6;
  const raw = Buffer.alloc(n * (n * 4 + 1));
  for (let y = 0; y < n; y++) buf.copy(raw, y * (n * 4 + 1) + 1, y * n * 4, (y + 1) * n * 4);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

// Classic DIB entry (BGRA bottom-up + AND mask): the most compatible for NSIS/Explorer.
function dib({ n, buf }) {
  const hdr = Buffer.alloc(40);
  hdr.writeUInt32LE(40, 0); hdr.writeInt32LE(n, 4); hdr.writeInt32LE(n * 2, 8);
  hdr.writeUInt16LE(1, 12); hdr.writeUInt16LE(32, 14);
  const px = Buffer.alloc(n * n * 4);
  const maskRow = Math.ceil(n / 32) * 4, mask = Buffer.alloc(maskRow * n);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const s = (y * n + x) * 4, d = ((n - 1 - y) * n + x) * 4;
    px[d] = buf[s + 2]; px[d + 1] = buf[s + 1]; px[d + 2] = buf[s]; px[d + 3] = buf[s + 3];
    if (buf[s + 3] === 0) mask[(n - 1 - y) * maskRow + (x >> 3)] |= 0x80 >> (x & 7);
  }
  hdr.writeUInt32LE(px.length + mask.length, 20);
  return Buffer.concat([hdr, px, mask]);
}

function ico(images) {
  const head = Buffer.alloc(6); head.writeUInt16LE(1, 2); head.writeUInt16LE(images.length, 4);
  let off = 6 + 16 * images.length; const dir = [], data = [];
  for (const im of images) {
    const body = im.n >= 256 ? png(im) : dib(im);
    const e = Buffer.alloc(16);
    e[0] = im.n >= 256 ? 0 : im.n; e[1] = e[0];
    e.writeUInt16LE(1, 4); e.writeUInt16LE(32, 6);
    e.writeUInt32LE(body.length, 8); e.writeUInt32LE(off, 12);
    off += body.length; dir.push(e); data.push(body);
  }
  return Buffer.concat([head, ...dir, ...data]);
}

const [out, preview, source] = process.argv.slice(2);
const s = small(), b = big();
fs.writeFileSync(out, ico([rgba(s, 1), rgba(b, 1), rgba(s, 3), rgba(b, 2), rgba(b, 4), rgba(b, 8)]));

// Preview: actual sizes on light & dark, plus zooms.
const W = 560, H = 300, pv = Buffer.alloc(W * H * 4);
for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) pv.set(y < 150 ? [0xf3, 0xf3, 0xf3, 255] : [0x20, 0x20, 0x20, 255], (y * W + x) * 4);
function blit(im, ox, oy) {
  for (let y = 0; y < im.n; y++) for (let x = 0; x < im.n; x++) {
    const s = (y * im.n + x) * 4; if (!im.buf[s + 3]) continue;
    im.buf.copy(pv, ((oy + y) * W + ox + x) * 4, s, s + 4);
  }
}
for (const oy of [10, 160]) { blit(rgba(s, 1), 10, oy); blit(rgba(b, 1), 40, oy); blit(rgba(s, 8), 90, oy); blit(rgba(b, 4), 240, oy); blit(rgba(b, 2), 400, oy); }
fs.writeFileSync(preview, png({ n: 0, buf: Buffer.alloc(0) }).length && pngWH(pv, W, H));
function pngWH(buf, w, h) {
  // non-square PNG
  const chunk = (t, d) => { const l = Buffer.alloc(4); l.writeUInt32BE(d.length); const td = Buffer.concat([Buffer.from(t), d]); const c = Buffer.alloc(4); c.writeUInt32BE(crc32(td)); return Buffer.concat([l, td, c]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  const raw = Buffer.alloc(h * (w * 4 + 1));
  for (let y = 0; y < h; y++) buf.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}
if (source) fs.writeFileSync(source, png(rgba(b, 32)));

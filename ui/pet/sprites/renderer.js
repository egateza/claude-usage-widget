// ---------- Pixel pet renderer ----------
// Generated from the mascot prototype (claude-usage-widget-mascot/app.js) by
// scripts/sync-renderer.cjs: do not edit by hand. Only UI text moved to /locales.
// Semua karakter digambar di frame 64×64 pixel dengan gaya pixel art "gambar tangan":
// siluet dari bentuk pixel → shading bertingkat (3–5 warna per bagian, cahaya dari kiri-atas,
// badan/kepala diarsir seperti bola) → outline gelap + garis sambungan antarbagian → detail,
// lalu wajah (mata, alis, hidung, mulut) ditempel pixel demi pixel.
// Tampil dengan kelipatan bulat: 2x = 128px (ukuran dasar), 4x = 256px (@2x untuk Retina/HiDPI).
// Semua pixel opaque (tanpa alpha parsial), jadi tepi tetap tajam di Windows/Linux.

const N = 64;                  // ukuran frame (persegi)
const SCALE = 2;               // 64 * 2 = 128px
const BASE_PX = N * SCALE;
const MX = (x) => N - 1 - x;   // cermin pixel kiri ↔ kanan (sumbu tengah 31.5)

// ---------- State (berdasarkan data statusline) ----------
// durs = durasi tiap frame (ms). blinkLast = frame terakhir mata berkedip.
// Frame timing per state. Labels and speech lines are translated: see /locales
// (state.<name>, pet.lines.<name>).
const STATES = {
  idle: { durs: [500, 500, 500, 500, 500, 140], blinkLast: true },
  alert: { durs: [280, 280, 280, 280, 280, 120], blinkLast: true },
  panic: { durs: [110, 110, 110, 110] },
  sleep: { durs: [700, 700, 700, 700] },
  fresh: { durs: [200, 200, 200, 200] },
  offline: { durs: [900, 900, 900, 900, 600], blinkLast: true },
  music: { durs: [250, 250, 250, 250] },
  watch: { durs: [300, 300, 300, 300, 300, 120], blinkLast: true },
  drag: { durs: [150, 150, 150, 150] },
};
const ORDER = Object.keys(STATES);
const lazy = (state) => state === 'sleep' || state === 'offline';

// ekspresi wajah default per state (karakter boleh menimpa lewat face.expr)
const EXPR = {
  idle:    { eyes: 'open',    mouth: 'smile',  cheeks: true },
  alert:   { eyes: 'look',    mouth: 'flat',   brows: 'serious' },
  panic:   { eyes: 'ring',    mouth: 'zigzag', brows: 'worried' },
  sleep:   { eyes: 'closed',  mouth: 'small' },
  fresh:   { eyes: 'arc',     mouth: 'grin',   cheeks: true },
  offline: { eyes: 'half',    mouth: 'flat' },
  music:   { eyes: 'closed',  mouth: 'smile',  cheeks: true },   // mata terpejam menikmati lagu
  watch:   { eyes: 'open',    mouth: 'small',  chew: true },     // fokus menatap layar sambil mengunyah
  drag:    { eyes: 'squeeze', mouth: 'open' },
};

// gerakan per frame (dalam "pixel besar"; dikali 2 saat render)
function motion(state, i) {
  const f = i % 2;
  switch (state) {
    case 'idle': case 'alert': return { dx: 0, dy: -f };
    case 'panic': return { dx: [-1, 1, -1, 1][i], dy: 0 };
    case 'fresh': return { dx: 0, dy: [0, -2, -3, -1][i] };
    case 'drag':  return { dx: [-1, 0, 1, 0][i], dy: 0 };
    case 'music': return { dx: [-1, 0, 1, 0][i], dy: [0, -1, 0, -1][i] };   // bergoyang mengikuti ketukan
    default: return { dx: 0, dy: 0 };
  }
}

// ---------- Alat gambar pixel 64×64 ----------
// M = material per pixel (nama bagian), C = warna akhir. Bentuk diisi ke M, lalu diwarnai.
function kit(line) {
  const grid = () => Array.from({ length: N }, () => Array(N).fill(null));
  const M = grid(), C = grid();
  const inb = (x, y) => x >= 0 && y >= 0 && x < N && y < N;
  const same = (x, y, v) => inb(x, y) && M[y][x] === v;
  const put = (x, y, v, on) => { if (inb(x, y) && (!on || on.includes(M[y][x]))) M[y][x] = v; };
  const inPoly = (pts, fn) => {            // poligon, sampel di (x+0.01, y+0.01)
    const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
    for (let y = Math.floor(Math.min(...ys)); y <= Math.ceil(Math.max(...ys)); y++) {
      for (let x = Math.floor(Math.min(...xs)); x <= Math.ceil(Math.max(...xs)); x++) {
        const px = x + 0.01, py = y + 0.01;
        let c = false;
        for (let a = 0, b = pts.length - 1; a < pts.length; b = a++) {
          const [xa, ya] = pts[a], [xb, yb] = pts[b];
          if ((ya > py) !== (yb > py) && px < ((xb - xa) * (py - ya)) / (yb - ya) + xa) c = !c;
        }
        if (c && inb(x, y)) fn(x, y);
      }
    }
  };
  const poly = (pts, v, on) => inPoly(pts, (x, y) => put(x, y, v, on));
  // cermin poligon: +0.02 agar titik sampel tercermin tepat → kiri-kanan simetris per pixel
  const mirror = (pts) => pts.map(([x, y]) => [N - 0.98 - x, y]);
  const both = (pts, v, on) => { poly(pts, v, on); poly(mirror(pts), v, on); };
  const inEll = (cx, cy, rx, ry, fn) => {
    for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
      for (let x = Math.floor(cx - rx); x <= Math.ceil(cx + rx); x++) {
        if (inb(x, y) && ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1) fn(x, y);
      }
    }
  };
  const ell = (cx, cy, rx, ry, v, on) => inEll(cx, cy, rx, ry, (x, y) => put(x, y, v, on));
  const disc = (cx, cy, r, v, on) => ell(cx, cy, r, r, v, on);
  const rect = (x0, y0, x1, y1, v, on) => { for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) put(x, y, v, on); };
  const rectBoth = (x0, y0, x1, y1, v, on) => { rect(x0, y0, x1, y1, v, on); rect(MX(x1), y0, MX(x0), y1, v, on); };

  // pewarnaan langsung (setelah shading); tidak menimpa outline/garis sambungan
  const dot = (x, y, col) => { if (inb(x, y)) C[y][x] = col; };
  const dotBoth = (x, y, col) => { dot(x, y, col); dot(MX(x), y, col); };
  const paintIf = (x, y, col, on) => { if (inb(x, y) && on.includes(M[y][x]) && C[y][x] !== line) C[y][x] = col; };
  const paintEll = (cx, cy, rx, ry, col, on) => inEll(cx, cy, rx, ry, (x, y) => paintIf(x, y, col, on));
  const paintPolyBoth = (pts, col, on) => {
    inPoly(pts, (x, y) => paintIf(x, y, col, on)); inPoly(mirror(pts), (x, y) => paintIf(x, y, col, on));
  };
  const paintRect = (x0, y0, x1, y1, col, on) => { for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) paintIf(x, y, col, on); };
  const lineOn = ([x0, y0], [x1, y1], col, on) => {
    const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0)) || 1;
    for (let s = 0; s <= n; s++) paintIf(Math.round(x0 + ((x1 - x0) * s) / n), Math.round(y0 + ((y1 - y0) * s) / n), col, on);
  };
  // glyph: baris teks → pixel. mode 'mirror' = sisi kanan dicerminkan, 'single' = hanya di posisi itu
  const glyph = (x0, y0, rows, map, mode = 'mirror') => rows.forEach((r, j) => [...r].forEach((c, i) => {
    const col = map[c];
    if (!col) return;
    dot(x0 + i, y0 + j, col);
    if (mode === 'mirror') dot(MX(x0 + i), y0 + j, col);
  }));
  return { M, C, inb, same, put, poly, mirror, both, ell, disc, rect, rectBoth,
           dot, dotBoth, paintIf, paintEll, paintPolyBoth, paintRect, lineOn, glyph };
}

// ---------- Shading bertingkat + outline ----------
const TH = { 2: [0.5], 3: [0.3, 0.8], 4: [0.2, 0.55, 0.88], 5: [0.1, 0.38, 0.72, 0.93] };
const LIGHT = [-0.45, -0.55, 0.7];                 // cahaya dari kiri-atas-depan
const N4 = [[1, 0], [-1, 0], [0, 1], [0, -1]];

function shadeHD(k, ch) {
  const { M, C, same, inb } = k;
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const v = M[y][x];
    const mt = v && ch.mats[v];
    if (!mt) continue;
    const T = mt.tones;
    if (mt.sphere) {                                // diarsir seperti bola
      const [cx, cy, rx, ry] = mt.sphere;
      const nx = (x - cx) / rx, ny = (y - cy) / ry, nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny));
      const d = LIGHT[0] * nx + LIGHT[1] * ny + LIGHT[2] * nz;
      C[y][x] = T[TH[T.length].filter((t) => d > t).length];
    } else {                                        // tepi kiri-atas terang, kanan-bawah gelap
      const b = mt.band || 1;
      let lit = false, db = false, dr = false;
      for (let j = 1; j <= b; j++) {
        if (!same(x, y - j, v) || !same(x - j, y, v)) lit = true;
        if (!same(x, y + j, v)) db = true;
        if (!same(x + j, y, v)) dr = true;
      }
      const base = mt.base ?? (T.length >= 4 ? 2 : T.length - 2);
      let t = (db || dr) && !lit ? base - (db && dr ? 2 : 1) : lit && !db && !dr ? base + 1 : base;
      C[y][x] = T[Math.max(0, Math.min(T.length - 1, t))];
    }
    // garis gelap di sambungan ke bagian lain (mis. telinga/ekor ke badan)
    if (mt.seam && N4.some(([a, c]) => inb(x + a, y + c) && mt.seam.includes(M[y + c][x + a]))) C[y][x] = ch.line;
  }
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    if (!M[y][x] && N4.some(([a, c]) => inb(x + a, y + c) && M[y + c][x + a])) C[y][x] = ch.line;
  }
}

// ---------- Wajah (dipakai semua karakter kecuali kelelawar yang punya wajah seram sendiri) ----------
// e = pupil/garis gelap, W = kilau, k = kelopak. Mata dipasang kembar (tidak dicerminkan),
// jadi kilau selalu di kiri-atas mengikuti arah cahaya.
const EYES = {
  open:    ['.eee.', 'eWWee', 'eWeee', 'eeeee', 'eeeee', '.eee.'],
  ring:    ['.eee.', 'eWWWe', 'eWeWe', 'eWWWe', '.eee.'],
  closed:  ['.....', '.....', 'e...e', '.eee.'],
  arc:     ['.....', '.eee.', 'e...e', 'e...e'],
  half:    ['.....', 'kkkkk', 'eeeee', 'eWeee', '.eee.'],
  squeeze: ['e....', '.ee..', '...e.', '.ee..', 'e....'],   // > <  (dicerminkan)
};
const BROWS = {
  serious: [[0, -3], [1, -3], [2, -2], [3, -2], [4, -1]],     // sudut dalam turun
  worried: [[0, -1], [1, -2], [2, -2], [3, -3], [4, -3]],     // sudut dalam naik
};
// mulut: setengah kiri, rata kanan di x=31, lalu dicerminkan. o garis, m rongga, g lidah
const MOUTHS = {
  smile:  ['o...', '.ooo'],
  wsmile: ['o..o', '.oo.'],          // mulut "w" (kucing/anjing)
  flat:   ['.ooo'],
  zigzag: ['o.o.', '.o.o'],
  small:  ['o'],
  grin:   ['oooo', 'ommm', '.omg', '..oo'],
  open:   ['.oo', 'omm', 'omg', '.oo'],
};
const BEAK = { closed: ['bb', '.b'], open: ['bb', 'om', '.b'] };

function faceHD(k, ch, state, blink, f) {
  const F = ch.face;
  const col = state === 'watch' ? { ...F.colors, W: '#9fe0ff' } : F.colors;   // pantulan cahaya layar di mata
  const ex = { ...EXPR[state], ...(F.expr?.[state] || {}) };
  if (ex.chew) ex.mouth = f ? 'open' : 'small';                               // mengunyah popcorn
  const eyes = blink ? 'closed' : ex.eyes;
  if (ex.brows && !blink) BROWS[ex.brows].forEach(([dx, dy]) => k.dotBoth(F.eyeX + dx, F.eyeY + dy, col.e));
  const EY = F.eyes ? { ...EYES, ...F.eyes } : EYES;  // karakter boleh punya bentuk mata sendiri
  if (eyes === 'squeeze') k.glyph(F.eyeX, F.eyeY, EY.squeeze, col);
  else {
    const own = eyes === 'look' && F.eyes?.look;       // glyph lirikan khusus → tanpa geser
    const rows = EY[eyes === 'look' && !own ? 'open' : eyes], s = eyes === 'look' && !own ? 1 : 0; // melirik ke samping
    k.glyph(F.eyeX + s, F.eyeY, rows, col, 'single');
    k.glyph(MX(F.eyeX + rows[0].length - 1) + s, F.eyeY, rows, col, 'single');
  }
  if (ex.cheeks && col.c) k.glyph(F.eyeX - 1, F.eyeY + (F.cheekDy ?? 7), ['ccc'], col);
  if (F.nose) k.glyph(32 - F.nose[0].length, F.noseY, F.nose, col);
  if (F.beak) {                                       // burung hantu: paruh menggantikan mulut
    const rows = BEAK[['zigzag', 'grin', 'open'].includes(ex.mouth) ? 'open' : 'closed'];
    k.glyph(32 - rows[0].length, F.mouthY, rows, col);
    return;
  }
  const rows = MOUTHS[ex.mouth === 'smile' && F.wsmile ? 'wsmile' : ex.mouth];
  k.glyph(32 - rows[0].length, F.mouthY, rows, col);
}

// ---------- Efek (bagian dari sprite, ikut terekspor). Grid 32 yang diperbesar 2x ----------
const Z4 = ['####', '..#.', '.#..', '####'];
const Z3 = ['##.', '.#.', '.##'];
const PLUS = ['.#.', '###', '.#.'];
const NOTE = ['..##', '..#.', '..#.', '###.', '###.'];        // ♪
const NOTE2 = ['.####', '.#..#', '.#..#', '##.##', '##.##'];  // ♫

function drawEffects(g, ch, state, i) {
  const [sx, sy] = ch.sweat;
  const sweat = (x, y) => {
    g.set(x, y, '#7cc7ff'); g.rect(x - 1, y + 1, x + 1, y + 2, '#7cc7ff'); g.set(x, y + 3, '#7cc7ff'); g.set(x - 1, y + 1, '#ffffff');
  };
  if (state === 'panic') { sweat(sx, sy + (i % 2)); sweat(31 - sx, sy + 1 - (i % 2)); }
  if (state === 'sleep') { g.glyph(Z4, 27, 6 - (i >> 1), '#5b6ee1'); g.glyph(Z3, 30, 1 + (i % 2), '#5b6ee1'); }
  if (state === 'fresh') {
    (i % 2 ? [[28, 2], [2, 9]] : [[2, 2], [28, 9]]).forEach(([x, y]) => { g.glyph(PLUS, x - 1, y - 1, '#ffd23f'); g.set(x, y, '#ffffff'); });
  }
  if (state === 'offline') for (let n = 0; n < Math.min(3, i); n++) g.set(26 + 2 * n, 3, '#8a8f98');
  if (state === 'music') {                                       // not balok melayang naik bergantian
    g.glyph(NOTE, 0, 13 - 2 * i, '#ff6b9a');
    g.glyph(NOTE2, 27, 13 - 2 * ((i + 2) % 4), '#5b6ee1');
  }
}

// kaleng oli emas berlabel hitam + ikon tetes oli, dengan sedotan ke mulut; tetes oli naik di sedotan.
// snack = [x tengah, y atas kaleng]
function drawOilCan(k, [cx, top], i, ch) {
  const c = Math.round(cx - 0.5), x0 = c - 5, x1 = c + 6, bot = top + 11;
  // sedotan: dari tutup kaleng ke mulut (garis merah-putih), digambar dulu agar kaleng menutup pangkalnya
  const s0 = [c + 3, top - 1], s1 = [c + 1, ch.face.mouthY + 1];
  const n = s0[1] - s1[1];
  for (let t = 0; t <= n; t++) {
    const x = Math.round(s0[0] + ((s1[0] - s0[0]) * t) / n), y = s0[1] - t;
    k.dot(x - 1, y, '#3a2a08'); k.dot(x + 1, y, '#3a2a08');                 // garis tepi sedotan
    k.dot(x, y, ((y >> 1) % 2) ? '#ff5a5a' : '#ffffff');
  }
  const p = ((i % 4) + 1) / 5, oy = Math.round(s0[1] - n * p);              // tetes oli naik
  k.dot(Math.round(s0[0] + (s1[0] - s0[0]) * p), oy, '#5a3a08');
  for (let y = top; y <= bot; y++) for (let x = x0; x <= x1; x++) {
    let col;
    if (x === x0 || x === x1 || y === top || y === bot) col = '#3a2a08';                // outline
    else if (y === top + 1 || y === bot - 1) col = x >= x1 - 2 ? '#8a8f98' : '#c8ccd4'; // tutup & dasar logam
    else if (y >= top + 4 && y <= top + 7) col = '#1a1a1a';                             // label hitam
    else col = x <= x0 + 2 ? '#f6d460' : x >= x1 - 2 ? '#b88a10' : '#e6b422';           // badan emas bershading
    k.dot(x, y, col);
  }
  [[0, 0], [-1, 1], [0, 1], [1, 1], [-1, 2], [0, 2], [1, 2], [0, 3]]                  // ikon tetes oli di label
    .forEach(([dx, dy]) => k.dot(c + dx, top + 4 + dy, dy === 1 && dx === -1 ? '#ffe08a' : '#ffb000'));
}

// ember popcorn bergaris merah-putih dipegang di depan badan + tumpukan popcorn + satu butir meletup.
// snack = [x tengah, y atas ember]
function drawPopcorn(k, [cx, top], i) {
  const c = Math.round(cx - 0.5);
  for (let j = 0; j < 10; j++) {
    const w = 8 - (j >> 2), x0 = c - w + 1, x1 = c + w;     // makin ke bawah makin sempit
    for (let x = x0; x <= x1; x++) {
      const y = top + j;
      if (x === x0 || x === x1 || j === 9) { k.dot(x, y, '#3a1010'); continue; }
      if (j === 0) { k.dot(x, y, x > x1 - 3 ? '#d8d0c8' : '#ffffff'); continue; }   // bibir ember
      const red = ((x - x0 - 1) >> 1) % 2 === 0, dark = x >= x1 - 2;
      k.dot(x, y, red ? (dark ? '#b82a30' : '#e0383e') : (dark ? '#e0d4c4' : '#fff4e6'));
    }
  }
  // tumpukan popcorn (butir 2×2 krem dengan bayangan kuning) menyembul di atas ember
  [[-6, -1], [-3, -2], [0, -3], [3, -2], [6, -1], [-5, -3], [-1, -4], [2, -4], [5, -3], [-2, -1], [1, -1], [4, -1]]
    .forEach(([dx, dy]) => {
      const x = c + dx, y = top + dy;
      k.dot(x, y, '#fff3c4'); k.dot(x + 1, y, '#fff3c4'); k.dot(x, y + 1, '#fff3c4'); k.dot(x + 1, y + 1, '#f0c860');
    });
  const px = c + (i % 2 ? 5 : -5), py = top - 6 - (i % 3) * 2;          // butir yang meletup
  k.dot(px, py, '#fff3c4'); k.dot(px + 1, py, '#fff3c4'); k.dot(px, py + 1, '#f0c860'); k.dot(px + 1, py + 1, '#fff3c4');
}

// headphone: bando melengkung di atas kepala + dua bantalan di sisi kepala.
// phones = [x kiri bantalan, y atas bantalan, y puncak bando] (sisi kanan dicerminkan)
function drawPhones(k, [x0, y0, top]) {
  const rx = 31.5 - (x0 + 2), ry = y0 - top;
  const arc = (fn) => { for (let t = 0; t <= Math.PI / 2 + 0.01; t += 0.01) fn(Math.floor(31.5 - rx * Math.cos(t)), Math.round(y0 - ry * Math.sin(t))); };
  arc((x, y) => { k.dotBoth(x, y - 1, '#14141c'); k.dotBoth(x, y + 1, '#14141c'); });
  arc((x, y) => k.dotBoth(x, y, '#4a4a62'));
  for (let y = y0; y <= y0 + 9; y++) for (let x = x0; x <= x0 + 4; x++) {
    const ex = x === x0 || x === x0 + 4, ey = y === y0 || y === y0 + 9;
    if (ex && ey) continue;                                      // sudut membulat
    k.dotBoth(x, y, ex || ey ? '#14141c' : x === x0 + 1 ? '#ff9a9a' : x === x0 + 3 ? '#c94a4a' : '#ff6b6b');
  }
}

function drawHD(ch, f, state, i, blink) {
  const k = kit(ch.line);
  ch.shape(k, f, state, i);
  shadeHD(k, ch);
  ch.details?.(k, f, state, i);
  (ch.drawFace || faceHD)(k, ch, state, blink, f);
  ch.overlay?.(k, f, state, i);                  // aksesori di atas wajah (mis. kacamata)
  if (state === 'music') drawPhones(k, ch.phones);
  if (state === 'watch') (ch.snackType === 'oil' ? drawOilCan : drawPopcorn)(k, ch.snack || [31.5, 44], i, ch);
  const g = { set: (x, y, c) => { for (let a = 0; a < 2; a++) for (let b = 0; b < 2; b++) k.dot(2 * x + b, 2 * y + a, c); } };
  g.rect = (x0, y0, x1, y1, c) => { for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) g.set(x, y, c); };
  g.glyph = (rows, x, y, c) => rows.forEach((r, j) => [...r].forEach((s, n) => { if (s === '#') g.set(x + n, y + j, c); }));
  drawEffects(g, ch, state, i);
  return k.C;
}

// ---------- Kelelawar: wajah seram & sayap ----------
const BAT_FACE = { // o garis mulut, m rongga, T gigi, t bayangan gigi, g lidah, W mata, k garis gelap, h kilau
  o: '#0a060d', m: '#1e0a12', T: '#f2ead2', t: '#c4b89a', g: '#8a2238', W: '#ffffff', k: '#0a060d', h: '#5e4a72',
};
const BAT_EXPR = {
  idle:    { eyes: 'glare',   brows: 'angry',   mouth: 'teeth' },
  alert:   { eyes: 'glare',   brows: 'angry',   mouth: 'fangs' },
  panic:   { eyes: 'ring',    brows: 'worried', mouth: 'scream' },
  sleep:   { eyes: 'closed',                    mouth: 'small' },
  fresh:   { eyes: 'glare',   brows: 'angry',   mouth: 'teeth' },
  offline: { eyes: 'half',                      mouth: 'line' },
  music:   { eyes: 'closed',                    mouth: 'teeth' },   // menikmati lagu sambil menyeringai
  watch:   { eyes: 'glare',                     mouth: 'fangs' },   // menatap layar dengan tajam
  drag:    { eyes: 'squeeze',                   mouth: 'open' },
};
const BAT_EYES = { // glyph sisi kiri (dicerminkan)
  glare:   [22, 28, ['WW.....', 'WWWW...', 'WWWWWW.', '.WWWWWW', '..WWWW.']],   // almond menyipit, sudut dalam turun
  ring:    [23, 27, ['.WWW.', 'WWWWW', 'WWWWW', 'WWWWW', '.WWW.']],
  closed:  [22, 29, ['W.....W', '.WWWWW.']],
  half:    [22, 29, ['kkkkkkk', '.WWWWW.', '..WWW..']],
  squeeze: [23, 28, ['WW...', '.WW..', '..WW.', '.WW..', 'WW...']],
};
const BAT_BROWS = {
  angry:   [[20, 25], [21, 25], [22, 25], [23, 26], [24, 26], [25, 26], [26, 27], [27, 27], [28, 28],
            [21, 24], [22, 24], [23, 25], [24, 25], [25, 25], [26, 26], [27, 26]],
  worried: [[28, 24], [27, 24], [26, 25], [25, 25], [24, 25], [23, 26], [22, 26], [21, 26],
            [28, 23], [27, 23], [26, 24], [25, 24]],
};
const BAT_MOUTH = {
  teeth:  [21, 36, ['o..........', 'oo.........', '.oooooooooo', '.oTmTTmTTmT', '.otmttmttmt',
                    '..ommmmmmmm', '...oTTmTTmT', '....ooooooo']],             // seringai penuh gigi
  fangs:  [26, 39, ['oooooo', '.TT...', '..T...']],                             // mulut rapat + taring
  scream: [27, 38, ['..ooo', '.oTmm', 'omTmm', 'ommmm', 'ommgg', '.omgg', '..ooo']],
  small:  [30, 40, ['.o']],
  line:   [27, 40, ['ooooo']],
  open:   [28, 38, ['.ooo', 'oTmm', 'oTmg', '.ooo']],
};
// sayap kiri: bahu S, pergelangan W, ujung jari dari luar ke dalam (terakhir = pangkal di badan)
const batWing = (state, f) => (lazy(state) ? null : state === 'drag' || !f
  ? { S: [20, 34], W: [8, 17], tips: [[1, 26], [3, 39], [10, 45], [19, 45]] }    // terangkat
  : { S: [20, 34], W: [7, 28], tips: [[1, 41], [5, 50], [12, 53], [20, 47]] });  // turun
const sides = [(p) => p, ([x, y]) => [MX(x), y]];

// ---------- Palet bersama ----------
const T_CAT = ['#8a4426', '#c46a43', '#e8956b', '#f6b48d', '#fdd3b4'];
const T_GOLD = ['#8a5520', '#bf7f30', '#e0a04a', '#f0bd72', '#f8d79e'];
const T_OWL = ['#4a3424', '#6a4f35', '#8b6b4a', '#a8876a', '#c4a588'];
const T_DINO = ['#8a3a10', '#c4621a', '#f08a2c', '#ffb062', '#ffd29a'];
const T_METAL = ['#4a5563', '#6b7685', '#aeb7c4', '#d5dbe3'];
const ROBE = ['#0e0e14', '#1b1b26', '#2b2b3a', '#3c3c50'];
const GOLD = ['#a8801c', '#d4a72c', '#f0cd5a'];

// ---------- Karakter ----------
// shape: isi material ke grid · mats: warna per material (sphere = diarsir seperti bola, seam = garis
// sambungan) · details: pewarnaan tambahan · face: posisi & warna wajah · shadow: [x awal, x akhir, y]
// sweat: posisi keringat (grid 32). float: melayang. oy: geser vertikal seluruh sprite.
const CHARACTERS = {
  cat: {
    line: '#3b2418', shadow: [14, 49, 60], sweat: [23, 9], phones: [9, 22, 11],
    // Kucing duduk menghadap depan. Siluet dari poligon (setengah kiri, dicerminkan):
    // kepala lebar dengan pipi sedikit mengembang, badan seperti buah pir, dua kaki depan, ekor melengkung.
    mats: {
      head:  { tones: T_CAT, sphere: [31.5, 26, 19, 14] },
      body:  { tones: T_CAT, sphere: [31.5, 47, 13, 10], seam: ['head'] },
      ear:   { tones: T_CAT.slice(0, 4), seam: ['head'] },
      earIn: { tones: ['#c46a6a', '#e48e8e', '#f4a3a3'] },
      tail:  { tones: T_CAT.slice(0, 4), seam: ['body'] },
      leg:   { tones: T_CAT.slice(0, 4), seam: ['body'] },
    },
    shape(k, f, state) {
      const tail = lazy(state) || state === 'drag'
        ? [[43, 52], [52, 53], [57, 54], [58, 56], [56, 57], [44, 57]]                      // ekor rebah di lantai
        : f ? [[44, 54], [50, 53], [55, 50], [57, 45], [57, 40], [56, 36], [53, 36], [54, 41], [53, 46], [49, 50], [43, 50]]
            : [[44, 54], [50, 53], [54, 49], [55, 43], [54, 38], [52, 35], [49, 36], [51, 41], [50, 47], [47, 50], [43, 50]];
      k.poly(tail, 'tail');                                                       // ekor melengkung, ujung bergoyang
      k.both([[14, 22], [15, 7], [25, 14]], 'ear');
      k.both([[16, 19], [16.5, 11], [22, 15]], 'earIn');
      k.both([[31.5, 37], [24, 38], [20, 41], [18, 46], [18, 52], [20, 56], [31.5, 56]], 'body');
      k.both([[31.5, 13], [24, 14], [19, 16], [15, 20], [13, 25], [12, 30], [14, 34], [18, 37], [24, 39], [31.5, 40]], 'head');
      k.rectBoth(24, 46, 28, 56, 'leg');                                          // kaki depan
    },
    details(k) {
      k.paintEll(32, 49, 6.5, 6.5, '#efcdb5', ['body']);                          // dada terang
      k.paintEll(31.5, 48.5, 6, 6, '#fbe3d2', ['body']);
      k.paintEll(31.5, 31, 5.5, 3.2, '#fbe3d2', ['head']);                        // moncong terang
      [[29, 15], [29, 16], [31, 14], [31, 15], [31, 16], [31, 17]].forEach(([x, y]) => {
        k.paintIf(x, y, '#c46a43', ['head']); k.paintIf(MX(x), y, '#c46a43', ['head']); // belang "M" di dahi
      });
      for (let x = 13; x <= 17; x++) { k.paintIf(x, 31, '#c46a43', ['head']); k.paintIf(MX(x), 31, '#c46a43', ['head']); } // kumis
      for (let x = 14; x <= 17; x++) { k.paintIf(x, 33, '#c46a43', ['head']); k.paintIf(MX(x), 33, '#c46a43', ['head']); }
      k.paintRect(24, 54, 28, 56, '#fbe3d2', ['leg']); k.paintRect(35, 54, 39, 56, '#fbe3d2', ['leg']); // ujung kaki putih
      [26, 37].forEach((x) => k.paintRect(x, 55, x, 56, '#efcdb5', ['leg']));     // garis jari
    },
    face: { eyeX: 20, eyeY: 22, mouthY: 31, noseY: 29, nose: ['nn', '.n'], wsmile: true,
            colors: { e: '#2b1a10', W: '#ffffff', k: '#c46a43', c: '#f08a8a', o: '#2b1a10', m: '#5a2a1a', g: '#e86a7a', n: '#d9606a' } },
  },

  slime: {
    line: '#1f4d3a', shadow: [10, 53, 60], sweat: [26, 14], phones: [9, 33, 19], snack: [46, 46],
    mats: { body: { tones: ['#1f6e45', '#3fa36f', '#6fd39a', '#a8edc4', '#d4f7e2'], sphere: [31.5, 42, 21, 16] } },
    shape(k, f, state) {
      const tall = state === 'drag' ? 1 : lazy(state) ? 0 : f;                  // squish & stretch
      if (tall) { k.ell(31.5, 42, 19, 16, 'body'); k.both([[24, 32], [31.5, 15], [31.5, 32]], 'body'); }
      else { k.ell(31.5, 44, 23, 13, 'body'); k.both([[24, 36], [31.5, 21], [31.5, 36]], 'body'); }
      k.rect(0, 57, 63, 63, null);                                              // dasar rata
    },
    details(k, f) {
      k.paintEll(19, 37, 2.5, 4.5, '#f2fff7', ['body']);                         // kilau
      k.paintEll(23, 31, 1.2, 1.2, '#f2fff7', ['body']);
      k.paintEll(45, 51 - f * 4, 1.6, 1.6, '#d4f7e2', ['body']);                 // gelembung naik
      k.paintEll(40, 47 - f * 3, 1, 1, '#d4f7e2', ['body']);
    },
    face: { eyeX: 20, eyeY: 37, mouthY: 46,
            colors: { e: '#173a2b', W: '#ffffff', k: '#3fa36f', c: '#f49ab0', o: '#173a2b', m: '#0f2a1e', g: '#e86a8a' } },
  },

  robot: {
    line: '#2c3440', shadow: [12, 51, 60], sweat: [28, 7], phones: [6, 21, 9],
    snack: [31.5, 43], snackType: 'oil',                                        // robot minum oli, bukan popcorn
    mats: {
      head:  { tones: T_METAL, band: 2 },
      body:  { tones: T_METAL, band: 2 },
      metal: { tones: ['#3a4452', '#4a5563', '#6b7685', '#8a95a4'] },
    },
    shape(k, f, state) {
      const a = lazy(state) ? 0 : f * 2;
      k.disc(31.5, 8, 2.6, 'bulb');                                             // lampu antena
      k.rect(31, 11, 32, 12, 'metal');
      k.rectBoth(7, 20, 11, 31, 'metal');                                       // telinga baut
      k.rect(12, 13, 51, 39, 'head');
      k.rect(27, 40, 36, 42, 'metal');                                          // leher
      k.rect(17, 43, 46, 55, 'body');
      [[12, 13], [51, 13], [12, 39], [51, 39], [17, 43], [46, 43], [17, 55], [46, 55]].forEach(([x, y]) => k.put(x, y, null)); // sudut membulat
      k.rect(11, 46 - a, 15, 54 - a, 'metal');                                  // lengan bergantian
      k.rect(48, 44 + a, 52, 52 + a, 'metal');
      k.rect(20, 56, 28, 57, 'metal'); k.rect(35, 56, 43, 57, 'metal');         // kaki
    },
    details(k, f, state) {
      const bulb = { idle: '#7dff7a', alert: f ? '#ffd23f' : '#8a6d10', panic: f ? '#ff5a5a' : '#7a2020',
                     sleep: '#3a3f47', fresh: f ? '#7df9ff' : '#ffffff', offline: '#3a3f47', drag: '#ff9cf0' }[state];
      k.paintEll(31.5, 8, 2.6, 2.6, bulb, ['bulb']);
      if (!lazy(state)) k.paintIf(30, 7, '#ffffff', ['bulb']);
      k.paintRect(16, 17, 47, 35, '#1b2a33', ['head']);                          // layar wajah
      k.paintRect(16, 17, 47, 17, '#0f1a20', ['head']); k.paintRect(16, 17, 16, 35, '#0f1a20', ['head']);
      k.paintRect(17, 35, 47, 35, '#2f4656', ['head']); k.paintRect(47, 18, 47, 35, '#2f4656', ['head']);
      [[42, 19], [43, 19], [44, 20], [45, 21]].forEach(([x, y]) => k.paintIf(x, y, '#24404c', ['head'])); // pantulan layar
      [[14, 15], [49, 15], [14, 37], [49, 37]].forEach(([x, y]) => k.paintIf(x, y, '#6b7685', ['head'])); // baut
      k.paintRect(24, 46, 39, 52, '#1b2a33', ['body']);                          // panel dada
      const on = lazy(state) ? ['#333333', '#333333', '#333333']
        : f ? ['#ff5a5a', '#ffd23f', '#7dff7a'] : ['#7dff7a', '#ff5a5a', '#ffd23f'];
      [26, 31, 36].forEach((x, n) => k.paintRect(x, 48, x + 1, 49, on[n], ['body']));
    },
    face: { eyeX: 20, eyeY: 21, mouthY: 30,
            expr: { watch: { chew: false, mouth: 'small' } },                    // menyeruput oli lewat sedotan
            colors: { e: '#5ff0e0', W: '#d8fffb', k: '#2a8a80', c: '#f47b9a', o: '#5ff0e0', m: '#0f1a20', g: '#2a8a80' } },
  },

  ghost: {
    line: '#4a3b6b', float: true, oy: 2, shadow: [16, 47, 60], sweat: [25, 6], phones: [8, 22, 6], snack: [31.5, 42],
    mats: {
      body: { tones: ['#9a8fc4', '#c4b9e6', '#e6e0fa', '#f6f3ff', '#ffffff'], sphere: [31.5, 30, 21, 24] },
      hand: { tones: ['#c4b9e6', '#e6e0fa', '#f6f3ff', '#ffffff'], seam: ['body'] },
    },
    shape(k, f, state) {
      const a = lazy(state) ? 0 : f * 2;
      k.ell(31.5, 28, 20, 20, 'body');
      k.rect(12, 28, 51, 48, 'body');
      (f ? [17, 27, 36, 46] : [12, 22, 31.5, 41, 51]).forEach((x) => k.ell(x, 48, 5.2, 5, 'body')); // ujung bergelombang
      k.ell(9, 34 - a, 4, 3, 'hand'); k.ell(54, 32 + a, 4, 3, 'hand');           // tangan melambai
    },
    face: { eyeX: 21, eyeY: 24, mouthY: 33,
            colors: { e: '#2d2250', W: '#ffffff', k: '#b9addf', c: '#f7a8c8', o: '#2d2250', m: '#1a1236', g: '#e86a9a' } },
  },

  dog: {
    // Anjing Shiba ala meme "doge": kepala lebar bergaris pipi mengembang runcing, telinga segitiga
    // tegak dengan bagian dalam krem, topeng putih-krem di pipi & moncong, dua titik "alis" krem,
    // mata almond dengan bagian putih & pupil melirik ke samping (side-eye khas doge), hidung hitam
    // besar, senyum tipis. Badan duduk, kalung merah berliontin emas, kaus kaki krem, ekor melingkar.
    line: '#3d2410', shadow: [14, 49, 60], sweat: [24, 8], phones: [10, 20, 10],
    mats: {
      head:  { tones: T_GOLD, sphere: [31.5, 27, 20, 15] },
      body:  { tones: T_GOLD, sphere: [31.5, 49, 13, 9], seam: ['head'] },
      ear:   { tones: T_GOLD.slice(0, 4), seam: ['head'] },
      earIn: { tones: ['#d8c09a', '#ead3ac', '#fbf0dc'] },
      tail:  { tones: T_GOLD.slice(0, 4), seam: ['body', 'head'] },
      leg:   { tones: T_GOLD.slice(0, 4), seam: ['body'] },
    },
    shape(k, f, state) {
      const droop = lazy(state);
      if (droop || state === 'drag') k.poly([[42, 52], [52, 53], [57, 55], [56, 57], [43, 57]], 'tail'); // ekor turun
      else k.disc(47 + f, 43, 5.5, 'tail');                                     // ekor melingkar, bergoyang
      k.both([[15, 20], droop ? [12, 10] : [17, 6], [27, 14]], 'ear');          // telinga tegak (turun saat lesu)
      k.both([[17.5, 18], droop ? [14.5, 12] : [18.5, 10], [24.5, 14.5]], 'earIn');
      k.both([[31.5, 40], [24, 41], [20, 44], [18, 49], [18, 54], [21, 57], [31.5, 57]], 'body');
      // kepala: dahi lebar, pipi mengembang dengan bulu runcing, dagu meruncing (wajah rubah khas Shiba)
      k.both([[31.5, 12], [24, 13], [18, 16], [14, 21], [12, 26], [7, 30], [11, 32], [8, 35], [14, 36],
              [19, 40], [25, 42], [31.5, 43]], 'head');
      k.rectBoth(23, 47, 28, 57, 'leg');                                          // kaki depan
    },
    details(k, f, state) {
      // topeng putih-krem: pipi, moncong, dagu (dua tingkat: bayangan krem di bawah, putih di atas)
      k.paintPolyBoth([[31.5, 28], [27, 29], [23, 30.5], [17, 30.5], [11, 32], [13, 36], [19, 40], [25, 42.5], [31.5, 43.5]], '#ead3ac', ['head']);
      k.paintPolyBoth([[31.5, 27], [27, 28], [23, 29.5], [17, 29.5], [12, 31], [14, 34.5], [19, 38], [25, 40.5], [31.5, 41]], '#fbf0dc', ['head']);
      k.paintEll(31.5, 31, 5, 3.5, '#fff8ec', ['head']);                          // moncong paling terang
      [[21, 18], [22, 18], [21, 19], [22, 19]].forEach(([x, y]) => {             // dua titik "alis" krem
        k.paintIf(x, y, '#fbf0dc', ['head']); k.paintIf(MX(x), y, '#fbf0dc', ['head']);
      });
      k.paintEll(32, 51, 6.5, 5.5, '#ead3ac', ['body']);                          // dada krem
      k.paintEll(31.5, 50.5, 6, 5, '#fbf0dc', ['body']);
      k.paintRect(18, 44, 45, 44, '#d9473c', ['body']);                           // kalung merah
      k.paintRect(18, 45, 45, 45, '#a8322a', ['body']);
      k.paintEll(31.5, 47.5, 2.2, 2.2, '#ffd23f', ['body']);                      // liontin emas
      k.paintIf(33, 48, '#c99a1c', ['body']); k.paintIf(32, 49, '#c99a1c', ['body']); k.paintIf(30, 46, '#ffffff', ['body']);
      k.paintRect(23, 53, 28, 57, '#fbf0dc', ['leg']); k.paintRect(35, 53, 40, 57, '#fbf0dc', ['leg']); // kaus kaki krem
      [25, 38].forEach((x) => k.paintRect(x, 56, x, 57, '#d8c09a', ['leg']));     // garis jari
      if (!(lazy(state) || state === 'drag')) {
        k.paintEll(47 + f, 43, 2.3, 2.3, '#fbf0dc', ['tail']);                   // pusat ekor melingkar krem
        k.paintIf(44 + f, 39, '#f8d79e', ['tail']); k.paintIf(45 + f, 38, '#f8d79e', ['tail']);
      }
    },
    overlay(k) { k.dot(29, 29, '#6a5a4a'); },                                    // kilau hidung
    face: {
      eyeX: 19, eyeY: 23, mouthY: 33, noseY: 29, wsmile: true,
      nose: ['nnn', 'nnn', '.nn', '..o'],                                         // hidung hitam besar + garis ke mulut
      // mata almond 7×4: e garis, S putih mata, p pupil, W kilau. "look" = pupil di sisi kanan (side-eye doge)
      eyes: {
        open:    ['.eeeee.', 'eSpWpSe', 'eSpppSe', '.eeeee.'],
        look:    ['.eeeee.', 'eSSSWpe', 'eSSSppe', '.eeeee.'],
        ring:    ['.eeeee.', 'eSSSSSe', 'eSSpSSe', 'eSSSSSe', '.eeeee.'],
        closed:  ['.......', '.......', 'e.....e', '.eeeee.'],
        arc:     ['.......', '.eeeee.', 'e.....e', 'e.....e'],
        half:    ['.......', 'kkkkkkk', 'eSppSSe', '.eeeee.'],
        squeeze: ['ee.....', '..ee...', '....ee.', '..ee...', 'ee.....'],
      },
      expr: { idle: { eyes: 'look', cheeks: false }, alert: { eyes: 'look' }, fresh: { cheeks: false } },
      colors: { e: '#2a180a', S: '#f6efe2', p: '#2a180a', W: '#ffffff', k: '#bf7f30', o: '#2a180a', m: '#5a2a1a', g: '#e86a7a', n: '#1a1008' },
    },
  },

  owl: {
    line: '#2d1f14', shadow: [12, 51, 60], sweat: [27, 10], phones: [8, 22, 15],
    mats: {
      body:  { tones: T_OWL, sphere: [31.5, 34, 21, 22] },
      tuft:  { tones: T_OWL.slice(0, 4) },
      wing:  { tones: ['#3a281a', '#4a3424', '#6a4f35', '#8b6b4a'], seam: ['body'] },
      talon: { tones: ['#b07a20', '#e0a23a', '#f4c060'] },
      cap:   { tones: ROBE },
    },
    shape(k, f, state) {
      k.both([[16, 22], [12, 9], [25, 15]], 'tuft');                             // jambul telinga
      const w = state === 'drag' ? [5, 24, 5, 10] : lazy(state) || !f ? [10, 39, 5, 12] : [7, 32, 6, 10];
      k.ell(w[0], w[1], w[2], w[3], 'wing'); k.ell(MX(w[0]), w[1], w[2], w[3], 'wing'); // sayap mengepak
      k.ell(31.5, 34, 21, 22, 'body');
      k.rectBoth(20, 55, 25, 57, 'talon');                                       // cakar
      k.rect(18, 9, 45, 14, 'cap');                                              // topi toga
      k.rect(7, 6, 56, 8, 'cap');                                                // papan toga
    },
    details(k, f, state) {
      k.paintEll(22.5, 27.5, 8.5, 8.5, '#d8c6a4', ['body']);                     // piringan wajah
      k.paintEll(41.5, 27.5, 8.5, 8.5, '#d8c6a4', ['body']);
      k.paintEll(22, 27, 8, 8, '#f1e2c6', ['body']); k.paintEll(41, 27, 8, 8, '#f1e2c6', ['body']);
      k.paintEll(32, 47, 11, 8, '#e3d0ae', ['body']);                            // dada
      k.paintEll(31.5, 46, 10.5, 7.5, '#f1e2c6', ['body']);
      [[27, 42], [36, 42], [31, 46], [26, 49], [37, 49]].forEach(([x, y]) =>    // motif bulu "v"
        [[-1, 0], [0, 1], [1, 0]].forEach(([a, b]) => k.paintIf(x + a, y + b, '#a8876a', ['body'])));
      // jubah toga: bagian bawah badan & sayap jadi hitam, depan terbuka dengan selempang emas
      for (let y = 41; y < N; y++) for (let x = 0; x < N; x++) {
        const v = k.M[y][x];
        if ((v !== 'body' && v !== 'wing') || k.C[y][x] === this.line) continue;
        const dx = Math.abs(x - 31.5), idx = this.mats[v].tones.indexOf(k.C[y][x]);
        if (dx >= 8 && dx < 10) k.C[y][x] = idx >= 0 && idx <= 1 ? GOLD[0] : GOLD[1];
        else if (dx >= 10) k.C[y][x] = ROBE[idx < 0 ? 2 : Math.min(idx, 3)];
      }
      // rumbai toga, berayun mengikuti frame
      const sway = lazy(state) ? 0 : f;
      for (let x = 32; x <= 48; x++) k.dot(x, 6, GOLD[1]);
      for (let y = 7; y <= 15; y++) k.dot(48 + sway, y, GOLD[1]);
      for (let x = 47; x <= 49; x++) { k.dot(x + sway, 16, GOLD[2]); k.dot(x + sway, 18, GOLD[0]); k.dot(x + sway, 17, GOLD[1]); }
    },
    overlay(k) {
      // kacamata bulat berbingkai emas
      [22, 41].forEach((cx) => {
        for (let y = 17; y <= 37; y++) for (let x = cx - 8; x <= cx + 8; x++) {
          const d = Math.hypot(x - cx, y - 26.5);
          if (d >= 6.3 && d <= 7.3) k.dot(x, y, x > cx && y > 26.5 ? GOLD[0] : GOLD[1]);
        }
        k.dot(cx - 4, 22, '#ffffff'); k.dot(cx - 3, 21, '#ffffff');              // kilau lensa
      });
      for (let x = 30; x <= 33; x++) k.dot(x, 25, GOLD[1]);                      // jembatan
      for (let x = 8; x <= 15; x++) k.dotBoth(x, 24, GOLD[1]);                   // gagang
    },
    face: { eyeX: 20, eyeY: 24, mouthY: 32, beak: true,
            colors: { e: '#1e140c', W: '#ffffff', k: '#6a4f35', o: '#1e140c', m: '#1e140c', b: '#e0a23a' } },
  },

  bat: {
    // Kelelawar seram: telinga lancip mencuat, mata putih menyipit, alis marah, seringai penuh gigi,
    // sayap kelelawar asli (lengan → pergelangan bercakar → jari, membran melengkung ke dalam).
    line: '#0a060d', float: true, oy: 4, shadow: [18, 45, 60], sweat: [21, 10], phones: [14, 26, 15], snack: [31.5, 45],
    mats: {
      body:  { tones: ['#150d1b', '#221829', '#33263f', '#463656', '#5e4a72'], sphere: [31.5, 33, 14, 15] },
      ear:   { tones: ['#170e1d', '#271c31', '#372a46', '#4b3b5f'], seam: ['body'] },
      earIn: { tones: ['#3a1020', '#561a30', '#742640', '#923452'] },
      wing:  { tones: ['#110b16', '#1b1322', '#261b30', '#33263f'], seam: ['body'] },
      foot:  { tones: ['#170e1d', '#271c31', '#372a46', '#4b3b5f'], seam: ['body'] },
    },
    shape(k, f, state) {
      const wing = batWing(state, f);
      if (wing) {
        sides.forEach((m, flip) => {
          const W = m(wing.W), tips = wing.tips.map(m), shape = [wing.S, wing.W, ...wing.tips];
          k.poly(flip ? k.mirror(shape) : shape, 'wing');
          for (let j = 0; j < tips.length - 1; j++) {                           // membran melengkung ke dalam
            const [ax, ay] = tips[j], [bx, by] = tips[j + 1];
            const L = Math.hypot(bx - ax, by - ay), mx = (ax + bx) / 2, my = (ay + by) / 2;
            let nx = (by - ay) / L, ny = -(bx - ax) / L;
            if (nx * (mx - W[0]) + ny * (my - W[1]) < 0) { nx = -nx; ny = -ny; }
            const r = L * 0.55, d = Math.max(0, r - 3);
            k.disc(mx + nx * d, my + ny * d, r, null);
          }
        });
      } else {
        k.both([[21, 24], [15, 30], [13, 40], [16, 49], [23, 50], [22, 36]], 'wing'); // terlipat seperti jubah
      }
      k.both([[23, 24], [26, 17], [21, 13], [12, 9], [14, 13], [16, 18], [19, 23]], 'ear');
      k.both([[22, 21], [23, 18], [20, 15], [14, 11], [15, 14], [17, 18], [19, 21]], 'earIn');
      k.ell(31.5, 33, 14, 15, 'body');
      k.both([[25, 21], [26, 16], [29, 19]], 'body');                            // jambul bulu
      k.both([[29, 19], [31, 13], [33, 19]], 'body');
      k.both([[27, 46], [30, 46], [30, 52], [27, 52]], 'foot');
    },
    details(k, f, state) {
      const wing = batWing(state, f), bone = ['#3e3150', '#5a4974'], claw = '#d6cde0';
      if (wing) {
        sides.forEach((m) => {
          const S0 = m(wing.S), W = m(wing.W), tips = wing.tips.map(m);
          k.lineOn([S0[0], S0[1] + 1], [W[0], W[1] + 1], bone[0], ['wing']);    // lengan 2 pixel
          k.lineOn(S0, W, bone[1], ['wing']);
          tips.slice(0, -1).forEach((tp) => k.lineOn(W, tp, bone[0], ['wing'])); // jari sayap
          const o = W[0] < 32 ? -1 : 1;                                          // cakar pergelangan
          k.dot(W[0], W[1] - 1, claw); k.dot(W[0] + o, W[1] - 2, claw); k.dot(W[0] + 2 * o, W[1] - 2, claw);
        });
      } else {
        sides.forEach((m) => k.lineOn(m([18, 27]), m([15, 47]), bone[0], ['wing']));
      }
      k.dotBoth(27, 52, claw); k.dotBoth(29, 52, claw);                          // cakar kaki
      [[31, 19], [31, 20], [31, 21]].forEach(([x, y]) => k.dotBoth(x, y, '#5e4a72')); // garis terang di dahi
      [[30, 20], [31, 22], [31, 23]].forEach(([x, y]) => k.dotBoth(x, y, '#463656'));
    },
    drawFace(k, ch, state, blink) {
      const ex = BAT_EXPR[state], line = ch.line;
      const g = ([x0, y0, rows]) => k.glyph(x0, y0, rows, BAT_FACE);
      if (ex.brows) BAT_BROWS[ex.brows].forEach(([x, y]) => k.dotBoth(x, y, line));
      g(BAT_EYES[blink ? 'closed' : ex.eyes]);
      for (let y = 24; y < 36; y++) for (let x = 18; x < 46; x++) {             // rongga mata gelap
        if (k.C[y][x] !== BAT_FACE.W) continue;
        N4.forEach(([a, b]) => {
          if (k.same(x + a, y + b, 'body') && k.C[y + b][x + a] !== BAT_FACE.W) k.C[y + b][x + a] = line;
        });
      }
      g([30, 34, ['.h', 'k.']]);                                                 // hidung
      if (ex.mouth === 'teeth') g([19, 34, ['k.', '.k']]);                       // kerutan sudut seringai
      g(BAT_MOUTH[ex.mouth]);
    },
  },

  dino: {
    line: '#4a2410', shadow: [12, 51, 60], sweat: [27, 7], phones: [11, 20, 8],
    mats: {
      head:  { tones: T_DINO, sphere: [31.5, 24, 17, 14] },
      body:  { tones: T_DINO, sphere: [31.5, 44, 16, 13], seam: ['head'] },
      tail:  { tones: T_DINO.slice(0, 4), seam: ['body'] },
      limb:  { tones: T_DINO.slice(0, 4), seam: ['body'] },
      spike: { tones: ['#c49a10', '#ffd23f', '#ffe98a'] },
    },
    shape(k, f, state) {
      const a = lazy(state) ? 0 : f * 2;
      k.poly([[15, 20], [16, 9], [23, 14]], 'spike');                            // duri kuning
      k.poly([[22, 14], [28, 6], [34, 12]], 'spike');
      k.poly([[33, 12], [40, 7], [44, 16]], 'spike');
      if (lazy(state)) k.poly([[42, 46], [61, 57], [42, 57]], 'tail');           // ekor rebah
      else k.poly([[42, 40], [60, f ? 46 : 52], [44, 55]], 'tail');              // ekor bergoyang
      k.ell(31.5, 44, 16, 13, 'body');
      k.ell(31.5, 24, 17, 14, 'head');
      k.rect(13, 40 - a, 16, 43 - a, 'limb'); k.rect(47, 40 - a, 50, 43 - a, 'limb'); // tangan mungil
      k.ell(23, 56, 5.5, 2.6, 'limb'); k.ell(40, 56, 5.5, 2.6, 'limb');          // kaki
    },
    details(k) {
      k.paintEll(32.5, 47, 10.5, 9.5, '#ecc48a', ['body']);                      // perut krem
      k.paintEll(31.5, 46, 10, 9, '#fde7c0', ['body']);
      [41, 45, 49].forEach((y) => { for (let x = 25; x <= 38; x++) if (k.C[y][x] === '#fde7c0') k.C[y][x] = '#ecc48a'; }); // garis perut
      k.dot(28, 30, '#8a3a10'); k.dot(35, 30, '#8a3a10');                        // lubang hidung
      [21, 24, 38, 41].forEach((x) => k.paintIf(x, 57, '#ffd29a', ['limb']));    // jari kaki
    },
    face: { eyeX: 21, eyeY: 18, mouthY: 32,
            colors: { e: '#2a140a', W: '#ffffff', k: '#c4621a', c: '#ff9aa8', o: '#2a140a', m: '#5a1a0a', g: '#e8607a' } },
  },
};

// ---------- Render satu frame ----------
const grayCache = new Map();
function grayOf(hex) {
  if (grayCache.has(hex)) return grayCache.get(hex);
  const n = parseInt(hex.slice(1, 7), 16);
  const r = (n >> 16) & 255, gg = (n >> 8) & 255, b = n & 255;
  const l = 0.3 * r + 0.59 * gg + 0.11 * b;
  const m = (c) => Math.round(c * 0.25 + l * 0.75).toString(16).padStart(2, '0');
  const out = `#${m(r)}${m(gg)}${m(b)}`;
  grayCache.set(hex, out);
  return out;
}

function renderFrame(c2d, ch, state, i, x0 = 0, y0 = 0) {
  const st = STATES[state];
  const f = i % 2;
  const blink = st.blinkLast && i === st.durs.length - 1;
  let { dx, dy } = motion(state, i);
  dx *= 2; dy *= 2;
  if (ch.float) dy -= 2;
  const lift = ((dy < 0 ? 1 : 0) + (ch.float ? 1 : 0)) * 2;
  dy += ch.oy || 0;

  const buf = drawHD(ch, f, state, i, blink);
  c2d.clearRect(x0, y0, N, N);
  const gray = state === 'offline';
  const color = (c) => (gray ? grayOf(c) : c);

  // bayangan pixel opaque (bukan blur): tengah penuh, ujung dithering
  if (state !== 'drag') {
    const [a, b, sy] = ch.shadow;
    const s0 = a + lift, s1 = b - lift;
    c2d.fillStyle = color('#4a4040');
    for (let r = 0; r < 2; r++) for (let x = s0; x <= s1; x++) {
      const edge = x < s0 + 6 || x > s1 - 6;
      if (edge && (x + r + i) % 2) continue;
      c2d.fillRect(x0 + x, y0 + sy + r, 1, 1);
    }
  }

  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const c = buf[y][x];
    if (!c) continue;
    const X = x + dx, Y = y + dy;
    if (X < 0 || Y < 0 || X >= N || Y >= N) continue;
    c2d.fillStyle = color(c);
    c2d.fillRect(x0 + X, y0 + Y, 1, 1);
  }
}

function frameAt(state, ms) {
  const d = STATES[state].durs;
  let r = ms % d.reduce((a, b) => a + b, 0);
  for (let i = 0; i < d.length; i++) { if (r < d[i]) return i; r -= d[i]; }
  return 0;
}

export { N, STATES, ORDER, CHARACTERS, renderFrame, frameAt };

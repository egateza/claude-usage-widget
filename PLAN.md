# Plan: Claude Usage Widget

Widget desktop lintas platform (Windows, Linux, macOS) yang menampilkan pemakaian kuota Claude:
ikon di system tray, popup detail, dan pet pixel art yang bisa selalu tampil di atas aplikasi lain.

- **Bentuk aplikasi:** hanya **ikon tray** dan **widget pet mengambang**. Tidak ada window aplikasi
  biasa (tanpa title bar, tanpa ikon taskbar/Dock, tanpa jendela utama). Semua interaksi lewat menu
  tray, popup kecil yang menempel ke tray, dan pet itu sendiri.
- **Bahasa/framework:** Rust + Tauri v2, frontend vanilla TypeScript + Vite (tanpa framework UI).
- **Sumber data:**
  - statusline Claude Code (JSON lewat stdin, field `rate_limits`): persentase kuota 5 jam/mingguan.
    Hanya dijalankan oleh CLI di terminal, di folder yang sudah dipercaya.
  - transcript `~/.claude/projects/**/*.jsonl` (`core::activity`), ditulis oleh **semua** klien
    (CLI, ekstensi VS Code, SDK): status aktif/offline dari waktu ubah file, dan event kuota habis
    (`apiErrorParams.rate_limit_info`, format tidak resmi). Dibaca inkremental, hanya bagian akhir file.
    Persentase tidak ada di transcript; widget menampilkan angka terakhir dari statusline.
  - transcript yang sama untuk statistik harian (`core::stats`): respons (unik per `message.id`),
    pemakaian tool (unik per `tool_use.id`), edit kode, token, waktu aktif, sesi.
    Jendela 30 hari, dibaca penuh sekali di thread terpisah (±0,4 dtk release untuk 450 MB),
    lalu inkremental.
- **Desain pet:** prototipe di `D:\prototyper-data\prototypes\claude-usage-widget-mascot`
  (8 karakter × 7 state, grid 64×64, digambar prosedural di canvas).

---

## 1. Arsitektur

```
Claude Code ──stdin JSON──▶ claude-usage-widget statusline      (proses singkat, lalu exit)
                              ├─ tulis  <data_dir>/sessions/<session_id>.json  (atomic)
                              ├─ (opsional) teruskan stdin ke statusline lama user
                              └─ cetak teks statusline ke stdout

App (claude-usage-widget tanpa argumen, berjalan di background)
  ├─ watcher  : pantau <data_dir>/sessions/ (crate notify, debounce ±200 ms)
  ├─ aggregator: gabungkan semua sesi → UsageSnapshot
  ├─ tray     : ikon per level, tooltip, menu
  ├─ window "pet"   : transparan, tanpa border, always-on-top (opsional)
  └─ window "panel" : popup kecil tanpa border yang menempel ke tray (bukan window aplikasi)
        ▲
        └── event Tauri `usage:updated` (payload UsageSnapshot) + command `get_snapshot`
```

### Aturan "tanpa window aplikasi"

- `tauri.conf.json` tidak mendefinisikan window utama; window pet & panel dibuat dari Rust.
- Semua window: `decorations: false`, `skipTaskbar: true`, tidak muncul di Alt-Tab bila memungkinkan.
- macOS: activation policy `Accessory` → tidak ada ikon Dock dan tidak ada menu bar aplikasi.
- Aplikasi **tidak keluar** saat semua window ditutup/disembunyikan (`RunEvent::ExitRequested` →
  `prevent_exit`). Satu-satunya jalan keluar adalah menu tray "Keluar".
- Menjalankan aplikasi lagi saat sudah berjalan (`single-instance`) hanya memunculkan pet/panel,
  tidak membuka instance kedua.
- Linux (GNOME + AppIndicator): klik kiri pada ikon tray tidak bisa ditangkap, hanya membuka menu.
  Karena itu panel juga harus bisa dibuka dari item menu, dan semua pengaturan penting ada di menu.

`<data_dir>` = direktori data per OS dari crate `directories`
(Windows `%APPDATA%\claude-usage-widget`, macOS `~/Library/Application Support/claude-usage-widget`,
Linux `~/.local/share/claude-usage-widget`).

### Struktur repo

```
Cargo.toml                 workspace
locales/                   sumber tunggal teks UI, dipakai Rust dan TypeScript (lihat §6)
  en.json                  bahasa dasar (fallback), semua key wajib ada di sini
  id.json
crates/core/               logika murni, tanpa Tauri (mudah dites)
  src/i18n.rs              loader locale, t(), interpolasi {var}, plural, fallback ke en
  src/statusline.rs        tipe input statusline (serde, semua field Option)
  src/store.rs             tulis/baca file sesi (atomic write: temp + rename)
  src/aggregate.rs         sesi → UsageSnapshot
  src/mood.rs              UsageSnapshot → state pet (idle/alert/panic/sleep/fresh/offline)
  src/claude_settings.rs   pasang/lepas statusLine di ~/.claude/settings.json
  tests/fixtures/*.json    contoh input statusline
src-tauri/                 app Tauri (main.rs: cek argumen `statusline` sebelum Builder)
  src/tray.rs, windows.rs, settings.rs, platform/{macos,linux,windows}.rs
ui/
  shared/                  tipe snapshot, util format waktu
    i18n.ts                t(), plural via Intl.PluralRules, apply ke elemen [data-i18n]
  pet/                     window pet: renderer dari prototipe + state machine
    sprites/kit.ts, shade.ts, face.ts, characters.ts, render.ts, cache.ts
  panel/                   popup detail + pengaturan
```

---

## 2. Model data

**Input** (subset yang dipakai; semua opsional karena bisa `null`/hilang):
`session_id`, `model.display_name`, `workspace.project_dir`, `cost.total_cost_usd`,
`context_window.used_percentage`, `rate_limits.five_hour.{used_percentage,resets_at}`,
`rate_limits.seven_day.{used_percentage,resets_at}`, `version`.

**File sesi** `sessions/<session_id>.json`: input mentah yang relevan + `received_at` (epoch ms).
File lebih tua dari 7 hari dihapus oleh app saat start.

**UsageSnapshot** (dikirim ke UI):

```ts
{
  fiveHour:  { usedPct: number, resetsAt: number } | null,
  sevenDay:  { usedPct: number, resetsAt: number } | null,
  lastUpdate: number | null,          // update statusline terbaru dari sesi mana pun
  online: boolean,                    // lastUpdate < 10 menit lalu
  justReset: boolean,                 // window reset terdeteksi < 60 detik lalu
  sessions: [{ id, project, model, contextPct, costUsd, updatedAt }]  // aktif < 10 menit
}
```

Aturan agregasi:
- `rate_limits` berlaku per akun, jadi ambil dari file sesi **terbaru yang punya** `rate_limits`.
- Jika `resets_at` sudah lewat, window itu dianggap 0% (Claude Code juga membuang window yang sudah reset).
- Reset terdeteksi bila `resets_at` lewat, atau `usedPct` turun ≥ 30 poin dibanding snapshot sebelumnya.

**State pet** (`mood.rs`, juga dipakai untuk ikon tray), `p = max(fiveHour, sevenDay)`:

| Urutan cek | State | Kondisi |
|---|---|---|
| 1 | `drag` | sedang diseret (ditentukan di UI) |
| 2 | `fresh` | `justReset` |
| 3 | `music` / `watch` | ada musik / video yang diputar dan opsi media aktif (hanya pet, ditentukan di UI; ikon tray tetap mood kuota). Menang atas `offline`, beda dengan prototipe: media sering diputar saat Claude Code diam |
| 4 | `offline` | `online == false` |
| 5 | `sleep` | `p >= 100` |
| 6 | `panic` | `p > 80` |
| 7 | `alert` | `p >= 50` |
| 8 | `idle` | selain itu, termasuk `rate_limits` tidak ada |

**Deteksi media** (`src-tauri/src/media.rs`, cek tiap 2 detik selama pet tampil dan opsi aktif; membaca status play,
aplikasi, judul, artis dan album, tidak disimpan): Windows lewat media session sistem (Spotify, browser, dll.), Linux
lewat MPRIS di D-Bus, macOS hanya aplikasi Spotify dan Music lewat AppleScript (API media aplikasi lain ditutup
untuk pihak ketiga sejak macOS 15.4, jadi browser/video tidak terbaca; pertama kali macOS minta izin Automation,
`src-tauri/Info.plist`). Browser melabeli
semua media sebagai musik, jadi dihitung **musik** bila aplikasinya pemutar musik yang dikenal (Spotify, Media Player,
...) atau albumnya terisi (situs musik mengisi album, situs video tidak), selain itu **video**; musik menang bila
keduanya diputar. Lagu di YouTube biasa ikut dianggap video. Judul tampil terus di bubble (`♪ lagu` / `▶ video`,
artis/channel di bawahnya); klik pet memunculkan kalimat sebentar lalu kembali ke judul.

---

## 3. Subcommand `statusline`

- `main.rs` memeriksa `argv[1] == "statusline"` **sebelum** `tauri::Builder`, jadi tidak ada
  webview yang dibuat. Target: selesai < 50 ms.
- Langkah: baca stdin → parse → tulis file sesi → jalankan passthrough (jika ada) → cetak output → exit 0.
- Output default (satu baris, pendek, mengikuti bahasa aktif): `◔ 5j 42% · 7h 18% · ctx 31%`.
- **Passthrough:** jika user sudah punya `statusLine`, perintah lamanya disimpan di config app.
  Stdin yang sama diteruskan ke perintah itu, dan stdout-nya yang dicetak (bukan output default).
- Error apa pun (JSON rusak, disk penuh) tidak boleh membuat exit non-zero; tetap cetak output default.

**Pasang/lepas otomatis** (dari menu tray):
- Pasang: backup `settings.json` → simpan `statusLine` lama ke config app → set
  `{"type":"command","command":"\"<path exe>\" statusline"}`. Edit memakai `serde_json` dengan
  `preserve_order`, jadi key lain tidak berubah. Path memakai `/` agar aman di Git Bash Windows.
- Lepas: kembalikan `statusLine` lama (atau hapus key bila sebelumnya tidak ada).

---

## 4. Window pet

Konfigurasi: `transparent`, `decorations: false`, `shadow: false`, `skipTaskbar`, `resizable: false`,
`visibleOnAllWorkspaces`, ukuran ±160×200 (1x) / ±300×360 (@2x) untuk ruang bubble dan bar info.

- **Renderer:** `ui/pet/sprites/renderer.js` dihasilkan dari `app.js` prototipe dengan
  `node scripts/sync-renderer.cjs <app.js>` (kode gambar apa adanya; teks UI dipindah ke `locales/`). State atau
  karakter baru juga perlu entri di `locales/`, `renderer.d.ts` dan `crates/core/src/config.rs`.
  - Pre-render semua frame karakter aktif sekali ke `ImageBitmap` (via `ImageData`, bukan 4.096 `fillRect`).
  - Loop pakai `setTimeout` sesuai `durs` per frame, **bukan** `requestAnimationFrame` 60 fps.
  - Animasi berhenti saat window disembunyikan (`visibilitychange`).
- **Drag:** pointerdown → lewat ambang 5 px → set state `drag` → `startDragging()`.
  State `drag` selesai saat event `onMoved` berhenti ±300 ms. Posisi disimpan ke settings.
- **Klik:** bubble kata sesuai state (dari `STATES[state].lines`) + lompat.
- **Bar info** 5 jam / mingguan di bawah pet: bisa disembunyikan dari tray.
- **Always-on-top:** `set_always_on_top` dari toggle tray, tersimpan.
- **Click-through:** `set_ignore_cursor_events`, toggle hanya dari tray.

**Penyesuaian per OS**

| OS | Hal yang dikerjakan |
|---|---|
| Windows | Tidak ada khusus. (Game exclusive fullscreen tetap menutupi pet.) |
| macOS | `macOSPrivateApi: true` untuk transparansi; activation policy `Accessory` (tanpa ikon Dock); via `objc2`: window level di atas fullscreen + collection behavior `CanJoinAllSpaces \| FullScreenAuxiliary`. |
| Linux | X11 normal. Wayland: always-on-top tidak dijamin → deteksi `WAYLAND_DISPLAY`, sarankan `GDK_BACKEND=x11` (opsi di settings: "Paksa X11", berlaku setelah restart). Tray butuh ekstensi AppIndicator di GNOME. |

---

## 5. Tray dan panel

**Ikon tray:** kepala pixel-art 16×16 dari karakter pet yang sedang dipilih (8 karakter, palet
sama dengan renderer pet; `crates/core/assets/tray-heads.json`, `core::tray_icon`), dengan ekspresi
mengikuti mood: waspada (keringat kecil), panik (keringat besar), tidur (mata tertutup + "z"),
fresh (mata senang + kilau), offline (abu-abu, redup). Digambar 2× (32 px) agar tajam.
Preview: `cargo run -p cuw-core --example tray_preview -- out.png`.
Tooltip: `5 jam 42% (reset 1j 12m) · Mingguan 18%`. macOS: teks persen di samping ikon.

**Menu:**
- Tampilkan pet ✓
- Selalu di atas ✓ · Click-through ✓ · Reaksi musik & video ✓ · Tampilkan bar info ✓
- Karakter ▸ (8 pilihan) · Ukuran ▸ 1x / @2x
- Bahasa ▸ Otomatis / English / Indonesia
- Buka panel
- Pasang statusline / Lepas statusline
- Jalankan saat login ✓
- Periksa pembaruan (menjadi "Pasang pembaruan vX" bila ada) · Yang baru
- Keluar

**Panel** = popup kecil ala menu tray, bukan window aplikasi: tanpa border, tidak bisa di-resize,
tidak ada di taskbar. Dibuka dengan klik kiri tray atau item menu "Buka panel", posisi menempel
di sudut kanan area kerja monitor tempat ikon tray (`src-tauri/src/panel.rs`: kanan bawah di atas
taskbar, kanan atas bila tray di atas seperti macOS; tanpa plugin positioner), otomatis tertutup saat kehilangan fokus. Isinya:
bar 5 jam & mingguan + hitung mundur reset; statistik per hari (terinspirasi tampilan plugin
claude-companion, tanpa memakai kodenya): kartu Respons / Pemakaian tool / Edit kode / Waktu aktif,
komposisi token, rincian tool, grafik 7 hari yang bisa diklik;
daftar sesi aktif (sumber, project, model, context %, biaya), dan petunjuk bila statusline belum
terpasang atau `rate_limits` kosong (mis. login dengan API key, bukan langganan).

**Pembaruan otomatis** (`src-tauri/src/updater.rs`, plugin `updater`): build rilis memeriksa
`latest.json` di rilis GitHub terbaru 10 detik setelah start lalu tiap 6 jam; bila ada versi baru:
notifikasi OS sekali per versi, banner "Perbarui sekarang" di panel, dan item menu tray. Pemasangan
hanya setelah diklik (unduh dengan progres, verifikasi tanda tangan minisign, installer NSIS mode
passive, lalu restart). Pemeriksaan otomatis yang gagal diam saja; pemeriksaan manual menampilkan hasilnya.

**Yang baru** (`changelog.json`, `core::changelog`, `src-tauri/src/whats_new.rs`): catatan per versi
dalam semua bahasa, tertanam di app. Kartu di panel muncul sekali setelah versi berubah (semua versi
sejak `lastSeenVersion` di config), tidak muncul pada instalasi baru, dan bisa dibuka lagi dari menu tray.
Test memastikan versi saat ini punya catatan di semua bahasa.

Klik kanan di pet dan panel tidak membuka menu bawaan WebView.

**Plugin Tauri:** `single-instance`, `autostart`, `updater`, `notification`. Settings disimpan di `config.json` milik app (`core::config`), bukan plugin `store`, karena subcommand statusline juga membacanya.

---

## 6. Internasionalisasi (i18n)

Bahasa awal: **English** (dasar/fallback) dan **Indonesia**. Menambah bahasa cukup dengan
menambah satu file di `locales/` lalu mendaftarkannya di daftar bahasa, tanpa mengubah kode lain.

**Teks yang diterjemahkan dan di mana dipakai**

| Bagian | Diproses di | Contoh key |
|---|---|---|
| Menu & tooltip tray, notifikasi OS | Rust (`core::i18n`) | `tray.show_pet`, `tray.tooltip` |
| Output subcommand statusline | Rust | `statusline.short` |
| Panel, label state, bubble pet, nama karakter | TypeScript (`ui/shared/i18n.ts`) | `state.panic.label`, `pet.lines.panic`, `character.dog` |

**Format file** (JSON datar dengan key bertitik, satu file per bahasa):

```json
{
  "tray.show_pet": "Show pet",
  "tray.tooltip": "5h {five}% (resets in {reset}) · Weekly {week}%",
  "time.hours_minutes": "{h}h {m}m",
  "sessions.count_one": "{count} active session",
  "sessions.count_other": "{count} active sessions",
  "pet.lines.panic": ["Almost out!", "Save tokens!!", "Aaaa >_<"]
}
```

- Interpolasi `{nama}`; plural dengan akhiran `_one` / `_other` (kategori `Intl.PluralRules`;
  di Rust cukup aturan one/other, cukup untuk en & id).
- Nilai array dipakai untuk variasi kalimat bubble pet.
- Key yang tidak ada di bahasa aktif jatuh ke `en`; key yang tidak ada sama sekali ditampilkan
  apa adanya (mudah terlihat saat dev) dan dicatat ke log.

**Pemuatan**
- Rust: file di-embed saat compile (`include_str!`) → tidak ada file eksternal yang bisa hilang;
  subcommand statusline tetap cepat.
- TypeScript: diimpor oleh Vite dari folder `locales/` yang sama.
- Tanggal, angka, dan "x menit lalu": `Intl.DateTimeFormat` / `Intl.RelativeTimeFormat` di UI;
  di Rust memakai key format seperti `time.hours_minutes`.

**Pemilihan bahasa**
- Default "Otomatis": bahasa OS via crate `sys-locale` (`id-*` → id, selain itu → en).
- Bisa diganti dari menu tray / panel; tersimpan di settings dan juga ditulis ke config yang
  dibaca subcommand statusline.
- Saat berganti: Rust membangun ulang menu tray lalu memancarkan event `locale:changed`;
  window pet & panel memuat ulang teks tanpa restart.

**Penjagaan kualitas**
- Tidak ada teks UI yang ditulis langsung di kode; semua lewat `t()` / atribut `data-i18n`.
- Test (Rust, jalan di CI): setiap file locale punya key yang sama persis dengan `en.json`,
  placeholder `{...}` cocok per key, dan JSON valid.

---

## 7. Tahapan

Setiap fase selesai bila kriteria "Selesai jika" terpenuhi di Windows; macOS/Linux diuji di fase 6.

Status (2026-12-17): fase 0, 1, 2 selesai; fase 4 inti selesai; statistik transcript di panel selesai (bagian fase 3); transparansi, drag, dan klik sudah diuji di Windows (toggle tray belum dikonfirmasi). Urutan dikerjakan: 0 → 1 → 2 → 4 → 3.

| Fase | Isi | Selesai jika |
|---|---|---|
| **0. Kerangka** ✅ | Workspace Cargo, `crates/core`, Tauri v2 + Vite TS, lint/format, CI build 3 OS, infrastruktur i18n (`locales/`, `core::i18n`, `ui/shared/i18n.ts`, test kesamaan key) | `cargo test` dan `npm run tauri dev` jalan; CI hijau; teks contoh tampil dalam en & id |
| **1. Statusline** ✅ | Tipe input, store atomic, subcommand, output default, pasang/lepas + passthrough, unit test dengan fixture | Setelah dipasang, Claude Code menampilkan statusline dan file sesi ter-update tiap pesan |
| **2. Agregasi** ✅ | Watcher, aggregator, mood, event `usage:updated`, command `get_snapshot` | Snapshot di devtools berubah real-time; test mood & reset lulus |
| **3. Tray + panel** | Ikon per state, tooltip, menu, panel detail, settings tersimpan, autostart, single-instance | Semua item menu berfungsi dan bertahan setelah restart |
| **4. Pet** ✅ (inti) | Port renderer, frame cache, state dari snapshot, klik/bubble, drag window, always-on-top, click-through, ganti karakter/ukuran | Pet transparan tampil di atas aplikasi lain; CPU idle < 1% |
| **5. Polish** | Bubble otomatis saat masuk panic/sleep/fresh, notifikasi OS di 80% & 100% (opsional), hitung mundur sleep | — |
| **6. Lintas platform & rilis** | Penyesuaian macOS/Linux (tabel §4), bundle `.msi`/`.dmg`/`.deb`+`.AppImage` via GitHub Actions | Diuji manual di ketiga OS |

---

## 8. Risiko dan hal yang perlu diverifikasi

1. ~~**Windows + `windows_subsystem = "windows"`**~~ **Terverifikasi (fase 1):** dengan stdin/stdout
   berupa pipe (cara Claude Code memanggil), output sampai lewat Git Bash maupun
   `powershell -Command`. Catatan: perintah CLI `install-statusline` / `uninstall-statusline` yang
   diketik langsung di terminal PowerShell/cmd interaktif tidak ditunggu (sifat program GUI);
   jalur utama tetap menu tray.
2. ~~**Startup cepat**~~ **Terverifikasi (fase 1):** binary release 3,4 MB, ±47 ms per panggilan
   termasuk overhead shell. Sidecar terpisah tidak diperlukan.
3. **`rate_limits` kosong** untuk login API key dan di awal sesi → UI harus tetap wajar (state idle + petunjuk). Terverifikasi: akun **Claude Team** juga menerima `rate_limits`. Statusline hanya jalan di folder yang sudah dipercaya (trust dialog).
4. **Wayland & macOS fullscreen:** perilaku always-on-top paling rentan; uji lebih awal di fase 4 dengan spike kecil.
5. **Area transparan window pet masih menangkap klik** di Windows (kotak tak terlihat di sekitar sprite). Opsi nanti: hit-test kursor dari Rust (`cursor_position`) dan `set_ignore_cursor_events` otomatis saat kursor tidak di atas sprite.
6. **Distribusi:** macOS butuh signing + notarization (akun Apple Developer); Windows tanpa signing memicu SmartScreen.

---

## 9. Keputusan yang masih terbuka

- Nama aplikasi dan nama binary (sementara `claude-usage-widget`).
- Karakter default.
- Notifikasi OS di 80% / 100%: perlu atau cukup lewat pet.
- Target distribusi: pemakaian pribadi atau rilis publik (menentukan perlu signing atau tidak).

# Claude Usage Widget

Claude usage in your system tray, with a floating pixel pet. Runs on Windows, macOS and Linux.
There is no app window: only the tray icon, a small popup panel and the pet.

Data comes from Claude Code's statusline: the widget registers itself as the statusline command,
records the `rate_limits` (5-hour and weekly) and session info Claude Code sends, and keeps your
previous statusline working by running it for you.

Claude Code sends those limits to a statusline only in the terminal CLI. For VS Code, SDK and other
sessions the widget asks Claude's usage endpoint (the data behind `/usage`) every few minutes, signed
in with the token Claude Code keeps in `~/.claude/.credentials.json`. The token is only read, never
refreshed or stored; when it has expired the widget waits for Claude Code to renew it. The endpoint
is not documented, and on macOS Claude Code keeps the token in the Keychain, so there only the
statusline is used.

It also reads the Claude Code transcripts (`~/.claude/projects/**/*.jsonl`, written by every
client: CLI, VS Code, SDK) to tell whether Claude Code is in use and to show daily statistics:
responses, tool uses, code edits, active time and tokens.

The pet also reacts to what your computer plays: it dances with headphones to music and eats popcorn
during videos, with the title above it. Windows and Linux read the system media sessions (browsers
included); macOS only sees the Spotify and Music apps. Titles are never stored; turn it off with
"React to music & videos" in the tray menu.

See [PLAN.md](PLAN.md) for the design and roadmap.

## Development

Requirements: Rust (stable), Node.js 22+, and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm install
npm run tauri dev        # run the tray app with hot reload
cargo test --workspace   # Rust tests (core logic, i18n key parity)
npm run build            # typecheck + build the web UI
node scripts/sync-renderer.cjs <prototype app.js>   # regenerate the pet renderer from the mascot prototype
npx tauri build          # release build and installers (needs the signing key, see Releasing)
```

Dev tools that print what the widget reads from your real transcripts:

```sh
cargo run -p cuw-core --example activity           # active sessions, limit hits
cargo run -p cuw-core --example stats --release    # daily statistics (JSON)
cargo run -p cuw-core --example tray_preview -- tray.png   # every tray icon (character × mood)
```

### Command line

```sh
claude-usage-widget                       # start the tray app
claude-usage-widget statusline            # called by Claude Code (JSON on stdin)
claude-usage-widget install-statusline    # same as the tray menu toggle
claude-usage-widget uninstall-statusline
```

On Windows the release binary is a GUI program, so `install-statusline` typed in an interactive
terminal returns before it finishes; prefer the tray menu.

Environment overrides, mainly for testing:

- `CUW_DATA_DIR`: widget data folder (default: the OS data dir + `claude-usage-widget`)
- `CLAUDE_CONFIG_DIR`: Claude Code config folder (default: `~/.claude`)

## Releasing

Updates are signed: the in-app updater only installs bundles signed with the key whose public half
is in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). The private key lives outside the
repository (`~/.tauri/claude-usage-widget.key`); keep a backup, because without it existing installs
can't be updated.

1. Bump the version in `Cargo.toml`, `package.json` and `src-tauri/tauri.conf.json`, and add the
   release notes in every language to `changelog.json` (`cargo test` checks this).
2. Build with the signing key (PowerShell):
   ```powershell
   $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$HOME\.tauri\claude-usage-widget.key"
   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
   npx tauri build
   ```
3. `node scripts/release.cjs` copies the installers to `target/release/upload/` and writes
   `latest.json` there.
4. Tag `vX.Y.Z`, push, and upload everything in `target/release/upload/` to a GitHub release
   (`gh release create vX.Y.Z target/release/upload/* ...`). Installed widgets find it through
   `releases/latest/download/latest.json`.

## Layout

```
locales/        UI text for Rust and TypeScript (en is the fallback)
crates/core/    GUI-free logic: statusline parsing, usage endpoint parsing, session store,
                settings.json install, i18n,
                transcript activity and statistics
src-tauri/      tray app and the `statusline` subcommand entry point
ui/             web UI for the widget windows (one page per window)
```

## Adding a language

1. Copy `locales/en.json` to `locales/<code>.json` and translate the values.
2. Register it in `CATALOGS` in `crates/core/src/i18n.rs` and in `catalogs` in `ui/shared/i18n.ts`.
3. Add a `language.<code>` key to every locale file.
4. Run `cargo test`: it fails if any key or `{placeholder}` is missing.

# Claude Usage Widget

Claude usage in your system tray, with a floating pixel pet. Runs on Windows, macOS and Linux.
There is no app window: only the tray icon, a small popup panel and the pet.

Data comes from Claude Code's statusline: the widget registers itself as the statusline command,
records the `rate_limits` (5-hour and weekly) and session info Claude Code sends, and keeps your
previous statusline working by running it for you.

It also reads the Claude Code transcripts (`~/.claude/projects/**/*.jsonl`, written by every
client: CLI, VS Code, SDK) to tell whether Claude Code is in use and to show daily statistics:
responses, tool uses, code edits, active time and tokens.

See [PLAN.md](PLAN.md) for the design and roadmap.

## Development

Requirements: Rust (stable), Node.js 22+, and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm install
npm run tauri dev        # run the tray app with hot reload
cargo test --workspace   # Rust tests (core logic, i18n key parity)
npm run build            # typecheck + build the web UI
npx tauri build          # release build and installers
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

## Layout

```
locales/        UI text for Rust and TypeScript (en is the fallback)
crates/core/    GUI-free logic: statusline parsing, session store, settings.json install, i18n,
                transcript activity and statistics
src-tauri/      tray app and the `statusline` subcommand entry point
ui/             web UI for the widget windows (one page per window)
```

## Adding a language

1. Copy `locales/en.json` to `locales/<code>.json` and translate the values.
2. Register it in `CATALOGS` in `crates/core/src/i18n.rs` and in `catalogs` in `ui/shared/i18n.ts`.
3. Add a `language.<code>` key to every locale file.
4. Run `cargo test`: it fails if any key or `{placeholder}` is missing.

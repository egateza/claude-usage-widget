//! What some app is playing, so the pet can dance to music (headphones) or
//! watch a video (popcorn), with the title above it.
//!
//! - Windows: the system media sessions (what the volume flyout shows:
//!   Spotify, browsers, media players, ...).
//! - Linux: MPRIS players on the session bus.
//! - macOS: the Spotify and Music apps through AppleScript. Other apps'
//!   media is closed to third-party apps since macOS 15.4, so browsers and
//!   video players are not seen there.
//!
//! Music or video: browsers label everything as music, so media counts as
//! music when it comes from a known music app or names an album (music sites
//! such as Spotify and YouTube Music fill in the album, video sites leave it
//! empty), and as video otherwise.
//!
//! Read: play state, app id, title, artist, album. Title and artist go to the
//! pet window; nothing is stored.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::AppState;
use crate::pet::PET;

/// Event to the pet window; payload is the [`NowPlaying`] or `null`.
pub const EVENT_MEDIA: &str = "media:changed";
const POLL: Duration = Duration::from_secs(2);
const SUPPORTED: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Music,
    // macOS only sees music apps.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Video,
}

/// Media that is playing. Title and artist (for a video: often the channel)
/// are empty when the app does not tell them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NowPlaying {
    pub kind: MediaKind,
    pub title: String,
    pub artist: String,
}

static CURRENT: Mutex<Option<NowPlaying>> = Mutex::new(None);

/// What plays now, if the pet should react to it.
pub fn now_playing() -> Option<NowPlaying> {
    CURRENT.lock().unwrap().clone()
}

/// Polls the play state while the pet is shown with its media option on.
pub fn start(app: &AppHandle) {
    if !SUPPORTED {
        return;
    }
    let app = app.clone();
    let _ = thread::Builder::new().name("media".into()).spawn(move || {
        let mut probe: platform::Probe = Default::default();
        loop {
            let wanted = {
                let state = app.state::<AppState>();
                let cfg = state.config.lock().unwrap();
                cfg.pet.visible && cfg.pet.media
            };
            let now = if wanted { probe.now_playing() } else { None };
            let changed = {
                let mut current = CURRENT.lock().unwrap();
                let changed = *current != now;
                *current = now.clone();
                changed
            };
            if changed {
                let _ = app.emit_to(PET, EVENT_MEDIA, now);
            }
            thread::sleep(POLL);
        }
    });
}

#[cfg(any(windows, target_os = "linux", test))]
/// Music apps whose media counts even without an album. Matched against the
/// lowercased app id (Windows) or MPRIS bus name (Linux). Apps that also play
/// video (VLC, mpv, ...) are left out: for them the album decides.
const MUSIC_APPS: &[&str] = &[
    "spotify",
    "applemusic",
    "zunemusic", // Windows Media Player
    "itunes",
    "tidal",
    "deezer",
    "amazonmusic",
    "foobar2000",
    "aimp",
    "musicbee",
    "winamp",
    "dopamine",
    "rhythmbox",
    "lollypop",
    "elisa",
    "clementine",
    "strawberry",
    "audacious",
    "amarok",
    "quodlibet",
    "tauon",
    "deadbeef",
    "cmus",
    "mpd",
];

/// Music or video, from the app, the album and the app's own media type.
#[cfg(any(windows, target_os = "linux", test))]
fn kind(app: &str, album: &str, video: bool) -> MediaKind {
    let app = app.to_lowercase();
    if !video && (!album.trim().is_empty() || MUSIC_APPS.iter().any(|m| app.contains(m))) {
        MediaKind::Music
    } else {
        MediaKind::Video
    }
}

/// Music wins when several sessions play at once.
#[cfg(any(windows, target_os = "linux", test))]
fn pick(found: &mut Option<NowPlaying>, item: NowPlaying) -> bool {
    let music = item.kind == MediaKind::Music;
    if music || found.is_none() {
        *found = Some(item);
    }
    music
}

#[cfg(windows)]
mod platform {
    use super::{NowPlaying, kind, pick};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Media::MediaPlaybackType;
    use windows::core::HSTRING;

    #[derive(Default)]
    pub struct Probe {
        manager: Option<Manager>,
    }

    impl Probe {
        pub fn now_playing(&mut self) -> Option<NowPlaying> {
            self.query().unwrap_or_else(|_| {
                self.manager = None; // ask for a fresh one next time
                None
            })
        }

        fn query(&mut self) -> windows::core::Result<Option<NowPlaying>> {
            let manager = match &self.manager {
                Some(m) => m,
                None => self.manager.insert(Manager::RequestAsync()?.join()?),
            };
            let mut found = None;
            for session in &manager.GetSessions()? {
                let info = session.GetPlaybackInfo()?;
                if info.PlaybackStatus()? != Status::Playing {
                    continue;
                }
                // Missing type or properties are not an error: the app chose
                // not to tell.
                let video = info
                    .PlaybackType()
                    .and_then(|t| t.Value())
                    .is_ok_and(|t| t == MediaPlaybackType::Video);
                if pick(&mut found, media(&session, video)) {
                    break;
                }
            }
            Ok(found)
        }
    }

    fn media(session: &Session, video: bool) -> NowPlaying {
        let app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let text = |r: windows::core::Result<HSTRING>| {
            r.map(|s| s.to_string_lossy().trim().to_owned())
                .unwrap_or_default()
        };
        let (title, artist, album) = session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
            .map(|p| (text(p.Title()), text(p.Artist()), text(p.AlbumTitle())))
            .unwrap_or_default();
        NowPlaying {
            kind: kind(&app, &album, video),
            title,
            artist,
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::HashMap;

    use super::{NowPlaying, kind, pick};
    use zbus::blocking::Connection;
    use zbus::blocking::fdo::DBusProxy;
    use zbus::zvariant::{OwnedValue, Value};

    #[derive(Default)]
    pub struct Probe {
        conn: Option<Connection>,
    }

    impl Probe {
        pub fn now_playing(&mut self) -> Option<NowPlaying> {
            self.query().unwrap_or_else(|_| {
                self.conn = None;
                None
            })
        }

        fn query(&mut self) -> zbus::Result<Option<NowPlaying>> {
            let conn = match &self.conn {
                Some(c) => c,
                None => self.conn.insert(Connection::session()?),
            };
            let names = DBusProxy::new(conn)?.list_names()?;
            let mut found = None;
            for name in names
                .iter()
                .filter(|n| n.as_str().starts_with("org.mpris.MediaPlayer2."))
            {
                // A player that does not answer is skipped, not an error.
                let Ok(reply) = conn.call_method(
                    Some(name.as_str()),
                    "/org/mpris/MediaPlayer2",
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &("org.mpris.MediaPlayer2.Player",),
                ) else {
                    continue;
                };
                let props: HashMap<String, OwnedValue> = reply.body().deserialize()?;
                let playing = props
                    .get("PlaybackStatus")
                    .is_some_and(|v| matches!(&**v, Value::Str(s) if s.as_str() == "Playing"));
                if playing && pick(&mut found, media(name.as_str(), props.get("Metadata"))) {
                    break;
                }
            }
            Ok(found)
        }
    }

    /// Title, artists and album from MPRIS metadata (`xesam:*`).
    fn media(player: &str, metadata: Option<&OwnedValue>) -> NowPlaying {
        let (mut title, mut artist, mut album) = (String::new(), String::new(), String::new());
        let dict = match metadata.map(|v| &**v) {
            Some(Value::Dict(dict)) => dict.iter().collect(),
            _ => Vec::new(),
        };
        for (key, value) in dict {
            let value = match value {
                Value::Value(inner) => &**inner,
                v => v,
            };
            match (key, value) {
                (Value::Str(k), Value::Str(s)) if k.as_str() == "xesam:title" => {
                    title = s.as_str().trim().to_owned();
                }
                (Value::Str(k), Value::Str(s)) if k.as_str() == "xesam:album" => {
                    album = s.as_str().trim().to_owned();
                }
                (Value::Str(k), Value::Array(a)) if k.as_str() == "xesam:artist" => {
                    artist = a
                        .iter()
                        .filter_map(|v| match v {
                            Value::Str(s) => Some(s.as_str().trim()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                }
                _ => {}
            }
        }
        NowPlaying {
            kind: kind(player, &album, false),
            title,
            artist,
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::{Command, Stdio};

    use super::{MediaKind, NowPlaying};

    /// Process name and AppleScript name of the players that can be asked.
    const PLAYERS: &[(&str, &str)] = &[("Spotify", "Spotify"), ("Music", "Music")];

    #[derive(Default)]
    pub struct Probe;

    impl Probe {
        pub fn now_playing(&mut self) -> Option<NowPlaying> {
            // Only ask running players: AppleScript would launch the others.
            PLAYERS
                .iter()
                .filter(|(process, _)| running(process))
                .find_map(|(_, app)| ask(app))
        }
    }

    fn running(process: &str) -> bool {
        Command::new("pgrep")
            .args(["-x", process])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// The first time, macOS asks the user to let the widget control the
    /// player (NSAppleEventsUsageDescription in Info.plist). If they say no,
    /// this fails quietly.
    fn ask(app: &str) -> Option<NowPlaying> {
        let script = format!(
            "tell application \"{app}\"\n\
             if player state is not playing then return \"\"\n\
             set t to current track\n\
             return \"playing\" & linefeed & (name of t) & linefeed & (artist of t)\n\
             end tell"
        );
        let out = Command::new("osascript")
            .args(["-e", &script])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        if lines.next()? != "playing" {
            return None;
        }
        Some(NowPlaying {
            kind: MediaKind::Music,
            title: lines.next().unwrap_or_default().trim().to_owned(),
            artist: lines.next().unwrap_or_default().trim().to_owned(),
        })
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    use super::NowPlaying;

    #[derive(Default)]
    pub struct Probe;

    impl Probe {
        pub fn now_playing(&mut self) -> Option<NowPlaying> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MediaKind, MediaKind::*, NowPlaying, kind, pick};

    #[test]
    fn music_needs_an_album_or_a_music_app() {
        // Spotify in a browser: album set.
        assert_eq!(kind("Brave", "SOULITIKA", false), Music);
        // A YouTube video in a browser: no album.
        assert_eq!(kind("Brave", "", false), Video);
        assert_eq!(kind("Chrome", "  ", false), Video);
        // Music apps count without an album (ads, podcasts, local files).
        assert_eq!(kind("Spotify.exe", "", false), Music);
        assert_eq!(kind("org.mpris.MediaPlayer2.spotify", "", false), Music);
        assert_eq!(
            kind(
                "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic",
                "",
                false
            ),
            Music
        );
        // A video player without an album: video.
        assert_eq!(kind("org.mpris.MediaPlayer2.vlc", "", false), Video);
        // Marked as video by the app: never music.
        assert_eq!(kind("Spotify.exe", "Album", true), Video);
    }

    #[test]
    fn music_wins_over_video() {
        let item = |kind: MediaKind, title: &str| NowPlaying {
            kind,
            title: title.into(),
            artist: String::new(),
        };
        let mut found = None;
        assert!(!pick(&mut found, item(Video, "a")));
        assert!(!pick(&mut found, item(Video, "b")));
        assert_eq!(found.as_ref().unwrap().title, "a");
        assert!(pick(&mut found, item(Music, "c")));
        assert_eq!(found.unwrap().title, "c");
    }
}

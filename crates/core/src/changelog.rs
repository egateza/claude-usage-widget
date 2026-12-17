//! "What's new": release notes per version, bundled from `changelog.json`.
//!
//! Every release adds an entry with notes in every supported locale (checked
//! by tests), so the panel can show them offline after an update.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Serialize;

use crate::i18n;

/// Version of this build.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Notes for one release in one language.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
}

type Entries = Vec<((u64, u64, u64), String, HashMap<String, Vec<String>>)>;

/// All entries, newest first.
fn entries() -> &'static Entries {
    static ENTRIES: OnceLock<Entries> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let raw: HashMap<String, HashMap<String, Vec<String>>> =
            serde_json::from_str(include_str!("../../../changelog.json"))
                .expect("changelog.json is valid");
        let mut list: Entries = raw
            .into_iter()
            .filter_map(|(v, notes)| Some((parse(&v)?, v, notes)))
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.0));
        list
    })
}

/// `"1.2.3"` as a comparable tuple; pre-release suffixes are ignored.
pub fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// Releases newer than `after` up to and including `upto`, newest first,
/// in `locale` (falling back to English). With no `after`, only `upto`.
pub fn between(after: Option<&str>, upto: &str, locale: &str) -> Vec<Release> {
    let Some(top) = parse(upto) else {
        return Vec::new();
    };
    let floor = after.and_then(parse);
    entries()
        .iter()
        .filter(|(v, _, _)| *v <= top && floor.map_or(*v == top, |f| *v > f))
        .filter_map(|(_, version, notes)| {
            let notes = notes
                .get(i18n::resolve(locale))
                .or_else(|| notes.get(i18n::FALLBACK))?;
            Some(Release {
                version: version.clone(),
                notes: notes.clone(),
            })
        })
        .collect()
}

/// Whether this build has release notes.
pub fn has_notes(version: &str) -> bool {
    parse(version).is_some_and(|v| entries().iter().any(|(e, _, _)| *e == v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_release_is_translated_and_current_is_listed() {
        assert!(has_notes(CURRENT), "add {CURRENT} to changelog.json");
        for (_, version, notes) in entries() {
            for code in i18n::supported() {
                let list = notes
                    .get(code)
                    .unwrap_or_else(|| panic!("{version}: no {code}"));
                assert!(!list.is_empty(), "{version}: empty {code}");
                assert_eq!(
                    list.len(),
                    notes[i18n::FALLBACK].len(),
                    "{version}: {code} count"
                );
            }
        }
    }

    #[test]
    fn picks_releases_since_last_seen() {
        let versions = |after, upto| -> Vec<String> {
            between(after, upto, "en")
                .into_iter()
                .map(|r| r.version)
                .collect()
        };
        assert_eq!(versions(Some("0.1.0"), "0.2.0"), ["0.2.0"]);
        assert_eq!(versions(Some("0.0.1"), "0.2.0"), ["0.2.0", "0.1.0"]);
        assert_eq!(versions(None, "0.1.0"), ["0.1.0"]);
        assert!(versions(Some("0.2.0"), "0.2.0").is_empty());
        assert_eq!(parse("v1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse("1.2"), None);
    }

    #[test]
    fn localized_with_english_fallback() {
        let id = between(None, "0.1.0", "id");
        let en = between(None, "0.1.0", "xx");
        assert_ne!(id[0].notes, en[0].notes);
        assert_eq!(en, between(None, "0.1.0", "en"));
    }
}

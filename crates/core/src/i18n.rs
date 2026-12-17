//! Translations shared with the TypeScript UI.
//!
//! Catalogs are the flat JSON files in `/locales`, embedded at compile time so
//! the binary never depends on external files. Values are strings with
//! `{name}` placeholders, or arrays of strings (variants, e.g. pet lines).
//! Plurals use `_one` / `_other` key suffixes. Missing keys fall back to
//! English, then to the key itself.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Map, Value};

/// Locale used when a key or a whole locale is missing.
pub const FALLBACK: &str = "en";

/// Supported locales and their embedded catalogs. Add a language by adding a
/// file to `/locales` and a line here (and in `ui/shared/i18n.ts`).
pub const CATALOGS: &[(&str, &str)] = &[
    ("en", include_str!("../../../locales/en.json")),
    ("id", include_str!("../../../locales/id.json")),
];

/// Codes of the supported locales, in menu order.
pub fn supported() -> impl Iterator<Item = &'static str> {
    CATALOGS.iter().map(|(code, _)| *code)
}

fn catalogs() -> &'static HashMap<&'static str, Map<String, Value>> {
    static PARSED: OnceLock<HashMap<&'static str, Map<String, Value>>> = OnceLock::new();
    PARSED.get_or_init(|| {
        CATALOGS
            .iter()
            .map(|(code, raw)| {
                let map = serde_json::from_str(raw)
                    .unwrap_or_else(|e| panic!("locales/{code}.json is invalid: {e}"));
                (*code, map)
            })
            .collect()
    })
}

/// Maps a BCP 47 tag such as `id-ID` or `en_US.UTF-8` to a supported locale.
pub fn match_tag(tag: &str) -> Option<&'static str> {
    let lang = tag.split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
    supported().find(|code| *code == lang)
}

/// Resolves a preference (`"auto"` or a locale code) to a supported locale.
pub fn resolve(pref: &str) -> &'static str {
    if pref != "auto"
        && let Some(code) = match_tag(pref)
    {
        return code;
    }
    sys_locale::get_locale()
        .as_deref()
        .and_then(match_tag)
        .unwrap_or(FALLBACK)
}

/// Translator bound to one locale.
#[derive(Debug, Clone, Copy)]
pub struct I18n {
    locale: &'static str,
}

impl I18n {
    /// `locale` should come from [`resolve`]; unknown codes act as English.
    pub fn new(locale: &str) -> Self {
        Self {
            locale: match_tag(locale).unwrap_or(FALLBACK),
        }
    }

    pub fn locale(&self) -> &'static str {
        self.locale
    }

    fn lookup(&self, key: &str) -> Option<&'static Value> {
        let all = catalogs();
        all.get(self.locale)
            .and_then(|m| m.get(key))
            .or_else(|| all.get(FALLBACK).and_then(|m| m.get(key)))
    }

    /// Translates `key`, filling `{name}` placeholders from `args`.
    /// For array values the first entry is used.
    pub fn t(&self, key: &str, args: &[(&str, &str)]) -> String {
        let text = match self.lookup(key) {
            Some(Value::String(s)) => s.as_str(),
            Some(Value::Array(items)) => items.first().and_then(Value::as_str).unwrap_or(key),
            _ => key,
        };
        format(text, args)
    }

    /// Plural form: looks up `key_one` or `key_other` depending on `count`,
    /// and fills `{count}` plus `args`.
    pub fn t_count(&self, key: &str, count: i64, args: &[(&str, &str)]) -> String {
        let category = self.plural_category(count);
        let full = format!("{key}_{category}");
        let full = if self.lookup(&full).is_some() {
            full
        } else {
            format!("{key}_other")
        };
        let count_text = count.to_string();
        let mut all: Vec<(&str, &str)> = vec![("count", &count_text)];
        all.extend_from_slice(args);
        self.t(&full, &all)
    }

    /// All variants of an array value (a string value gives one variant).
    pub fn variants(&self, key: &str) -> Vec<String> {
        match self.lookup(key) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => vec![key.to_owned()],
        }
    }

    /// CLDR plural category; only what the supported languages need.
    fn plural_category(&self, count: i64) -> &'static str {
        match self.locale {
            // Indonesian has no grammatical plural.
            "id" => "other",
            _ if count == 1 => "one",
            _ => "other",
        }
    }
}

/// Replaces each `{name}` in `text` with its value from `args`. Unknown
/// placeholders are left as they are.
pub fn format(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match args.iter().find(|(k, _)| *k == name) {
                    Some((_, v)) => out.push_str(v),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Placeholder names used in `text`, sorted and de-duplicated.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let name = &after[..close];
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            names.push(name.to_owned());
        }
        rest = &after[close + 1..];
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value_placeholders(v: &Value) -> Vec<String> {
        let mut all: Vec<String> = match v {
            Value::String(s) => placeholders(s),
            Value::Array(items) => items
                .iter()
                .filter_map(Value::as_str)
                .flat_map(placeholders)
                .collect(),
            _ => Vec::new(),
        };
        all.sort();
        all.dedup();
        all
    }

    #[test]
    fn every_locale_has_the_same_keys_and_placeholders_as_english() {
        let all = catalogs();
        let en = &all[FALLBACK];
        for (code, map) in all {
            for (key, value) in en {
                let other = map
                    .get(key)
                    .unwrap_or_else(|| panic!("locales/{code}.json is missing key {key}"));
                assert_eq!(
                    value_placeholders(value),
                    value_placeholders(other),
                    "placeholders differ for {key} in locales/{code}.json"
                );
                assert!(
                    matches!(other, Value::String(_) | Value::Array(_)),
                    "{key} in locales/{code}.json must be a string or an array"
                );
            }
            for key in map.keys() {
                assert!(
                    en.contains_key(key),
                    "locales/{code}.json has extra key {key}"
                );
            }
        }
    }

    #[test]
    fn formats_placeholders() {
        assert_eq!(format("{a} and {b}", &[("a", "1"), ("b", "2")]), "1 and 2");
        assert_eq!(format("{a} {missing}", &[("a", "1")]), "1 {missing}");
        assert_eq!(format("open { brace", &[]), "open { brace");
    }

    #[test]
    fn translates_with_fallbacks() {
        let id = I18n::new("id");
        assert_eq!(id.t("tray.quit", &[]), "Keluar");
        assert_eq!(I18n::new("en").t("tray.quit", &[]), "Quit");
        assert_eq!(I18n::new("xx").locale(), "en");
        assert_eq!(id.t("no.such.key", &[]), "no.such.key");
        assert_eq!(id.t("statusline.five_hour", &[("pct", "42")]), "5j 42%");
    }

    #[test]
    fn plurals() {
        let en = I18n::new("en");
        assert_eq!(en.t_count("panel.sessions", 1, &[]), "1 active session");
        assert_eq!(en.t_count("panel.sessions", 3, &[]), "3 active sessions");
        assert_eq!(
            I18n::new("id").t_count("panel.sessions", 1, &[]),
            "1 sesi aktif"
        );
    }

    #[test]
    fn matches_os_tags() {
        assert_eq!(match_tag("id-ID"), Some("id"));
        assert_eq!(match_tag("en_US.UTF-8"), Some("en"));
        assert_eq!(match_tag("fr-FR"), None);
        assert_eq!(resolve("id"), "id");
    }
}

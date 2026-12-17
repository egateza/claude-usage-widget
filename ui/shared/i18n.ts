// Translations shared with Rust: the same flat JSON files in /locales.
// Values are strings with {name} placeholders or arrays of variants.
// Plurals use _one / _other suffixes chosen by Intl.PluralRules.
// Missing keys fall back to English, then to the key itself.

import en from "../../locales/en.json";
import id from "../../locales/id.json";

type Catalog = Record<string, string | string[]>;
type Args = Record<string, string | number>;

/** Supported locales; keep in sync with CATALOGS in crates/core/src/i18n.rs. */
const catalogs: Record<string, Catalog> = { en, id };
export const FALLBACK = "en";
export const SUPPORTED = Object.keys(catalogs);

let locale = FALLBACK;

export function getLocale(): string {
  return locale;
}

export function setLocale(code: string): void {
  locale = code in catalogs ? code : FALLBACK;
  document.documentElement.lang = locale;
}

function lookup(key: string): string | string[] | undefined {
  return catalogs[locale]?.[key] ?? catalogs[FALLBACK][key];
}

export function format(text: string, args: Args = {}): string {
  return text.replace(/\{(\w+)\}/g, (match, name: string) =>
    name in args ? String(args[name]) : match,
  );
}

/** Translates `key`; for variant arrays the first entry is used. */
export function t(key: string, args: Args = {}): string {
  const value = lookup(key);
  const text = Array.isArray(value) ? value[0] : value;
  if (text === undefined) {
    console.warn(`[i18n] missing key: ${key}`);
    return key;
  }
  return format(text, args);
}

/** Plural form: `key_one`, `key_other`, ... with `{count}` filled in. */
export function tCount(key: string, count: number, args: Args = {}): string {
  const category = new Intl.PluralRules(locale).select(count);
  const full = lookup(`${key}_${category}`) !== undefined ? `${key}_${category}` : `${key}_other`;
  return t(full, { count, ...args });
}

/** All variants of a key (e.g. pet speech lines). */
export function variants(key: string): string[] {
  const value = lookup(key);
  if (value === undefined) return [key];
  return Array.isArray(value) ? value : [value];
}

/** Fills every element with `data-i18n="key"` under `root`. */
export function applyTo(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n!);
  });
}

/** "in 1 hour", "5 minutes ago", ... in the active locale. */
export function relativeTime(targetMs: number, nowMs: number = Date.now()): string {
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const diff = (targetMs - nowMs) / 1000;
  const abs = Math.abs(diff);
  if (abs < 60) return rtf.format(Math.round(diff), "second");
  if (abs < 3600) return rtf.format(Math.round(diff / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(diff / 3600), "hour");
  return rtf.format(Math.round(diff / 86400), "day");
}

export function formatPercent(pct: number): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(pct) + "%";
}

export function formatUsd(amount: number): string {
  return new Intl.NumberFormat(locale, { style: "currency", currency: "USD" }).format(amount);
}

/** 1,284 / 12.9K / 4.2M */
export function formatCompact(n: number): string {
  return new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 1 }).format(n);
}

export function formatNumber(n: number): string {
  return new Intl.NumberFormat(locale).format(n);
}

/** Formats a local `YYYY-MM-DD` date, e.g. "Wed, 16 Dec". */
export function formatDay(date: string, options: Intl.DateTimeFormatOptions): string {
  const [y, m, d] = date.split("-").map(Number);
  return new Intl.DateTimeFormat(locale, options).format(new Date(y, m - 1, d));
}

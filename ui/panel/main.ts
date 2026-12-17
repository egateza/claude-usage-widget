import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  applyTo, formatCompact, formatDay, formatNumber, formatPercent, formatUsd, relativeTime,
  setLocale, t, tCount,
} from "../shared/i18n";
import {
  EVENT_LOCALE, EVENT_STATS, EVENT_STATUS, EVENT_USAGE, type DayStats, type RateWindow,
  type StatsSnapshot, type Status, type UsageSnapshot,
} from "../shared/types";

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector<T>(sel)!;

function levelColor(pct: number): string {
  if (pct >= 100) return "var(--off)";
  if (pct > 80) return "var(--bad)";
  if (pct >= 50) return "var(--warn)";
  return "var(--ok)";
}

function renderMeter(el: HTMLElement, w: RateWindow | null, now: number): void {
  el.hidden = !w;
  if (!w) return;
  el.querySelector<HTMLElement>(".pct")!.textContent = formatPercent(w.usedPct);
  const fill = el.querySelector<HTMLElement>(".fill")!;
  fill.style.width = `${Math.min(100, w.usedPct)}%`;
  fill.style.background = levelColor(w.usedPct);
  el.querySelector<HTMLElement>(".reset")!.textContent =
    w.resetsAt ? t("panel.resets", { time: relativeTime(w.resetsAt * 1000, now) }) : "";
}

let status: Status | null = null;
let snapshot: UsageSnapshot | null = null;
let stats: StatsSnapshot | null = null;
/** Day picked in the week chart; null follows today (also across midnight). */
let selected: string | null = null;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K, className = "", text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function duration(minutes: number): string {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? t("stats.duration", { h, m }) : t("stats.duration_min", { m });
}

function dayTitle(date: string, today: string): string {
  if (date === today) return t("stats.today");
  const [y, m, d] = today.split("-").map(Number);
  const yesterday = new Date(y, m - 1, d - 1);
  const key = [
    yesterday.getFullYear(),
    String(yesterday.getMonth() + 1).padStart(2, "0"),
    String(yesterday.getDate()).padStart(2, "0"),
  ].join("-");
  if (date === key) return t("stats.yesterday");
  return formatDay(date, { weekday: "long", day: "numeric", month: "long" });
}

const TOKEN_PARTS = [
  ["inputTokens", "stats.input", "--s1"],
  ["outputTokens", "stats.output", "--s2"],
  ["cacheWriteTokens", "stats.cache_write", "--s3"],
  ["cacheReadTokens", "stats.cache_read", "--s4"],
] as const;

function renderDay(day: DayStats, today: string): void {
  $("#day-title").textContent = dayTitle(day.date, today);
  $("#s-responses").textContent = formatNumber(day.responses);
  $("#s-tools").textContent = formatNumber(day.toolUses);
  $("#s-edits").textContent = formatNumber(day.codeEdits);
  $("#s-active").textContent = duration(day.activeMinutes);
  const empty = day.responses === 0 && day.activeMinutes === 0;
  $("#day-empty").hidden = !empty;
  $("#day-detail").hidden = empty;
  if (empty) return;

  // Tokens: one whole split into its four kinds; values stay readable in the legend.
  const total = TOKEN_PARTS.reduce((sum, [field]) => sum + day[field], 0);
  $("#s-tokens").textContent = formatCompact(total);
  const bar = $("#token-bar");
  const legend = $("#token-legend");
  bar.replaceChildren();
  legend.replaceChildren();
  for (const [field, label, color] of TOKEN_PARTS) {
    const value = day[field];
    if (value > 0 && total > 0) {
      const part = el("span");
      part.style.flex = `${value / total} 1 0`;
      part.style.minWidth = "2px";
      part.style.background = `var(${color})`;
      part.title = `${t(label)}: ${formatNumber(value)}`;
      bar.append(part);
    }
    const item = el("li");
    const swatch = el("i");
    swatch.style.background = `var(${color})`;
    item.append(swatch, el("span", "", t(label)), el("b", "", formatCompact(value)));
    item.title = formatNumber(value);
    legend.append(item);
  }

  const tools = $("#tool-bars");
  tools.replaceChildren();
  const rows = day.tools.map((tool) => [tool.name, tool.count] as const);
  if (day.otherTools) rows.push([t("stats.other_tools"), day.otherTools]);
  const max = Math.max(1, ...rows.map(([, n]) => n));
  for (const [name, count] of rows) {
    const label = el("span", "name", name.replace(/^mcp__/, ""));
    label.title = name;
    const track = el("span", "track");
    const fill = el("i");
    fill.style.width = `${(count / max) * 100}%`;
    track.append(fill);
    tools.append(label, track, el("span", "n", formatNumber(count)));
  }
  if (!rows.length) tools.append(el("span", "hint", t("stats.no_tools")));
}

function renderStats(): void {
  $("#stats-loading").hidden = !!stats;
  $("#stats-body").hidden = !stats;
  if (!stats) return;

  const days = stats.days;
  if (selected && !days.some((d) => d.date === selected)) selected = null;
  const current = selected ?? stats.today;
  const day = days.find((d) => d.date === current) ?? days[days.length - 1];
  if (day) renderDay(day, stats.today);

  const week = $("#week-chart");
  week.replaceChildren();
  const max = Math.max(1, ...days.map((d) => d.responses));
  for (const d of days) {
    const button = el("button");
    button.type = "button";
    button.setAttribute("aria-pressed", String(d.date === day?.date));
    const tip = tCount("stats.day_responses", d.responses, {
      date: formatDay(d.date, { weekday: "short", day: "numeric", month: "short" }),
    });
    button.title = tip;
    button.setAttribute("aria-label", tip);
    const plot = el("span", "plot");
    if (d.responses > 0) {
      const fill = el("i");
      fill.style.height = `${Math.max(4, (d.responses / max) * 100)}%`;
      plot.append(fill);
    }
    button.append(
      el("span", "val", formatCompact(d.responses)),
      plot,
      el("span", "day", formatDay(d.date, { weekday: "short" })),
    );
    button.addEventListener("click", () => {
      selected = d.date === stats?.today ? null : d.date;
      renderStats();
    });
    week.append(button);
  }
}

function render(): void {
  if (!status) return;
  const s = status;
  const now = Date.now();
  setLocale(s.locale);
  applyTo();

  const statusline = $("#statusline");
  statusline.textContent = t(s.statuslineInstalled ? "panel.statusline_on" : "panel.statusline_off");
  statusline.classList.toggle("on", s.statuslineInstalled);
  $("#hint").hidden = s.statuslineInstalled;
  $("#error").hidden = !s.lastError;
  $("#error").textContent = s.lastError ? t("cli.error", { message: s.lastError }) : "";

  const hasLimits = !!(snapshot?.fiveHour || snapshot?.sevenDay);
  $("#nodata").hidden = !!snapshot?.lastUpdate;
  $("#limits").hidden = !hasLimits;
  $("#nolimits").hidden = !snapshot?.lastUpdate || hasLimits;
  renderMeter($("#five"), snapshot?.fiveHour ?? null, now);
  renderMeter($("#week"), snapshot?.sevenDay ?? null, now);
  $("#quota-updated").textContent = snapshot?.quotaUpdatedAt
    ? t("panel.quota_updated", { time: relativeTime(snapshot.quotaUpdatedAt, now) })
    : "";

  // Active sessions from every client; statusline details where available.
  const active = snapshot?.activeSessions ?? [];
  const details = new Map((snapshot?.sessions ?? []).map((r) => [r.sessionId, r]));
  const list = $("#session");
  list.hidden = !snapshot?.lastUpdate;
  list.replaceChildren();
  if (!active.length && snapshot?.lastUpdate) {
    const el = document.createElement("span");
    el.className = "hint";
    el.textContent = t("panel.active_none");
    list.append(el);
  }
  for (const a of active.slice(0, 4)) {
    const r = details.get(a.sessionId);
    const known = ["cli", "claude-vscode", "sdk-cli"];
    const source = t(`entrypoint.${known.includes(a.entrypoint ?? "") ? a.entrypoint : "other"}`);
    const project = a.project?.split(/[\\/]/).filter(Boolean).pop();
    const row = document.createElement("div");
    row.className = "srow";
    const title = document.createElement("b");
    title.textContent = [source, project].filter(Boolean).join(" · ");
    const meta = document.createElement("small");
    meta.textContent = [
      r?.model,
      r?.contextPct != null ? t("panel.context", { pct: Math.round(r.contextPct) }) : null,
      r?.costUsd != null ? formatUsd(r.costUsd) : null,
      relativeTime(a.lastActivity, now),
    ].filter(Boolean).join(" · ");
    row.append(title, meta);
    list.append(row);
  }

  renderStats();

  $("#count").textContent = tCount("panel.sessions", active.length);
  $("#datadir").textContent = t("panel.data_dir", { path: s.dataDir });
}

async function refresh(): Promise<void> {
  [status, snapshot, stats] = await Promise.all([
    invoke<Status>("get_status"),
    invoke<UsageSnapshot | null>("get_snapshot"),
    invoke<StatsSnapshot | null>("get_stats"),
  ]);
  render();
}

// Usage arrives live from the file watcher; relative times are re-rendered each 30 s.
void listen<UsageSnapshot>(EVENT_USAGE, (e) => {
  snapshot = e.payload;
  render();
});
void listen<StatsSnapshot>(EVENT_STATS, (e) => {
  stats = e.payload;
  render();
});
void listen(EVENT_LOCALE, () => void refresh());
void listen(EVENT_STATUS, () => void refresh());
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") void refresh();
});
setInterval(render, 30_000);
void refresh();

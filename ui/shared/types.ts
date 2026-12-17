// Mirrors the Rust types sent over IPC (crates/core/src/store.rs, src-tauri/src/commands.rs).

export interface RateWindow {
  usedPct: number;
  /** Unix epoch seconds. */
  resetsAt: number | null;
}

export interface SessionRecord {
  sessionId: string;
  /** Unix epoch milliseconds. */
  receivedAt: number;
  model: string | null;
  projectDir: string | null;
  version: string | null;
  costUsd: number | null;
  contextPct: number | null;
  fiveHour: RateWindow | null;
  sevenDay: RateWindow | null;
}

export interface Status {
  version: string;
  locale: string;
  statuslineInstalled: boolean;
  lastError: string | null;
  dataDir: string;
}

export type Mood = "idle" | "alert" | "panic" | "sleep" | "fresh" | "offline";

/** crates/core/src/aggregate.rs */
/** crates/core/src/activity.rs */
export interface SessionActivity {
  sessionId: string;
  project: string | null;
  /** cli, claude-vscode, sdk-cli, ... */
  entrypoint: string | null;
  lastActivity: number;
}

export interface LimitHit {
  kind: string;
  resetsAt: number;
  at: number;
}

export interface UsageSnapshot {
  fiveHour: RateWindow | null;
  sevenDay: RateWindow | null;
  /** Newest statusline update or transcript write, any client. */
  lastUpdate: number | null;
  /** When a statusline last reported the percentages. */
  quotaUpdatedAt: number | null;
  online: boolean;
  justReset: boolean;
  mood: Mood;
  peakPct: number | null;
  /** Statusline records from the last 10 minutes, newest first. */
  sessions: SessionRecord[];
  /** Sessions of any client active in the last 10 minutes, newest first. */
  activeSessions: SessionActivity[];
  limitHits: LimitHit[];
  now: number;
}

/** crates/core/src/config.rs */
export interface PetSettings {
  visible: boolean;
  character: string;
  scale: number;
  alwaysOnTop: boolean;
  clickThrough: boolean;
  /** When the usage bars show. */
  info: "hover" | "always" | "never";
  position: [number, number] | null;
  /** React to media: dance to music, watch videos. */
  media: boolean;
}

export interface PetView {
  locale: string;
  settings: PetSettings;
  snapshot: UsageSnapshot | null;
  /** What some app plays (src-tauri/src/media.rs), when the pet reacts to it. */
  nowPlaying: NowPlaying | null;
}

/** src-tauri/src/media.rs. Title and artist (for a video: often the channel) are empty when the app does not tell them. */
export interface NowPlaying {
  kind: "music" | "video";
  title: string;
  artist: string;
}

/** crates/core/src/stats.rs */
export interface ToolCount {
  name: string;
  count: number;
}

export interface DayStats {
  /** YYYY-MM-DD, local time. */
  date: string;
  responses: number;
  toolUses: number;
  codeEdits: number;
  activeMinutes: number;
  sessions: number;
  inputTokens: number;
  outputTokens: number;
  cacheWriteTokens: number;
  cacheReadTokens: number;
  tools: ToolCount[];
  otherTools: number;
}

export interface StatsSnapshot {
  today: string;
  /** Last 7 days, oldest first, today last. */
  days: DayStats[];
}

export const EVENT_LOCALE = "locale:changed";
export const EVENT_STATUS = "status:changed";
export const EVENT_USAGE = "usage:updated";
export const EVENT_PET_SETTINGS = "pet:settings";
/** Payload: NowPlaying or null. */
export const EVENT_MEDIA = "media:changed";
export const EVENT_STATS = "stats:updated";
export const EVENT_UPDATE = "update:changed";
export const EVENT_WHATS_NEW = "whatsnew:changed";

/** src-tauri/src/updater.rs */
export type UpdateStatus =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "upToDate" }
  | { state: "available"; version: string }
  | { state: "downloading"; percent: number | null }
  | { state: "installing" }
  | { state: "error"; message: string };

/** src-tauri/src/whats_new.rs */
export interface WhatsNew {
  version: string;
  /** Newest first; empty when the card is not shown. */
  releases: { version: string; notes: string[] }[];
}

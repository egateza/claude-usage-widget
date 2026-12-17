import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { formatPercent, relativeTime, setLocale, t, variants } from "../shared/i18n";
import { EVENT_LOCALE, EVENT_PET_SETTINGS, EVENT_USAGE, type PetSettings, type PetView, type RateWindow, type UsageSnapshot } from "../shared/types";
import { CHARACTERS, N, STATES, renderFrame, type PetState } from "./sprites/renderer.js";

const win = getCurrentWindow();
const canvas = document.querySelector<HTMLCanvasElement>("#pet")!;
const ctx = canvas.getContext("2d")!;
const bubble = document.querySelector<HTMLElement>("#bubble")!;

// No browser menu (Back, Reload, Inspect, ...) on right click.
document.addEventListener("contextmenu", (e) => e.preventDefault());

let settings: PetSettings;
let snapshot: UsageSnapshot | null = null;
let dragging = false;
let state: PetState = "offline";
let frame = 0;
let timer: number | undefined;

// ---------- Frame cache ----------
// Each frame is drawn once per character into its own small canvas; the loop
// then only copies it, instead of redrawing 4096 pixels.
const cache = new Map<string, HTMLCanvasElement[]>();

function frames(st: PetState): HTMLCanvasElement[] {
  const key = `${settings.character}:${st}`;
  let list = cache.get(key);
  if (!list) {
    const character = CHARACTERS[settings.character] ?? CHARACTERS.cat;
    list = STATES[st].durs.map((_, i) => {
      const c = document.createElement("canvas");
      c.width = c.height = N;
      renderFrame(c.getContext("2d")!, character, st, i);
      return c;
    });
    cache.set(key, list);
  }
  return list;
}

// ---------- Animation loop (only wakes when the frame changes) ----------
function draw(): void {
  ctx.clearRect(0, 0, N, N);
  ctx.drawImage(frames(state)[frame], 0, 0);
}

function schedule(): void {
  window.clearTimeout(timer);
  if (document.visibilityState === "hidden") return;
  timer = window.setTimeout(() => {
    frame = (frame + 1) % STATES[state].durs.length;
    draw();
    schedule();
  }, STATES[state].durs[frame]);
}

function setState(next: PetState): void {
  if (next === state) return;
  const prev = state;
  state = next;
  frame = 0;
  draw();
  schedule();
  // Speak up when things change in a way worth noticing.
  if (prev !== "drag" && (next === "panic" || next === "sleep" || next === "fresh")) say();
}

function wantedState(): PetState {
  if (dragging) return "drag";
  return snapshot?.mood ?? "offline";
}

// ---------- Speech bubble ----------
let bubbleTimer: number | undefined;
function say(text?: string): void {
  const lines = variants(`pet.lines.${state}`);
  bubble.textContent = text ?? lines[Math.floor(Math.random() * lines.length)];
  bubble.hidden = false;
  bubble.style.animation = "none";
  void bubble.offsetWidth;
  bubble.style.animation = "";
  window.clearTimeout(bubbleTimer);
  bubbleTimer = window.setTimeout(() => (bubble.hidden = true), 2600);
}

function jump(): void {
  if (state === "sleep" || state === "offline") return;
  canvas.classList.remove("jump");
  void canvas.offsetWidth;
  canvas.classList.add("jump");
}
canvas.addEventListener("animationend", () => canvas.classList.remove("jump"));

// ---------- Usage bars ----------
function levelColor(pct: number): string {
  if (pct >= 100) return "var(--off)";
  if (pct > 80) return "var(--bad)";
  if (pct >= 50) return "var(--warn)";
  return "var(--ok)";
}

function renderMeter(id: string, labelKey: string, w: RateWindow | null): void {
  const el = document.getElementById(id)!;
  el.hidden = !w;
  if (!w) return;
  el.querySelector(".label")!.textContent = t(labelKey);
  el.querySelector(".pct")!.textContent = formatPercent(w.usedPct);
  const fill = el.querySelector<HTMLElement>(".fill")!;
  fill.style.width = `${Math.min(100, w.usedPct)}%`;
  fill.style.background = levelColor(w.usedPct);
  el.title = w.resetsAt ? t("pet.reset_in", { time: relativeTime(w.resetsAt * 1000) }) : "";
}

function renderInfo(): void {
  const five = snapshot?.fiveHour ?? null;
  const week = snapshot?.sevenDay ?? null;
  renderMeter("five", "pet.bar_five", five);
  renderMeter("week", "pet.bar_week", week);
  const note = document.getElementById("note")!;
  const sleeping = state === "sleep";
  const reset = [five, week].filter((w): w is RateWindow => !!w && w.usedPct >= 100 && !!w.resetsAt)
    .map((w) => w.resetsAt! * 1000).sort((a, b) => b - a)[0];
  if (sleeping && reset) {
    note.textContent = t("pet.reset_in", { time: relativeTime(reset) });
    note.hidden = false;
  } else if (!five && !week) {
    note.textContent = t(snapshot?.online ? "pet.no_limits" : "state.offline");
    note.hidden = false;
  } else {
    note.hidden = true;
  }
}

// ---------- Settings ----------
function applySettings(next: PetSettings): void {
  if (settings && next.character !== settings.character) cache.clear();
  settings = next;
  document.documentElement.style.setProperty("--scale", String(next.scale));
  document.body.dataset.info = next.info;
  draw();
}

// ---------- Click and drag ----------
// Dragging moves the OS window. The OS takes over the mouse, so the end of a
// drag is detected from window-moved events going quiet (only for the
// animation; snapping back on screen and saving happen in src-tauri/src/pet.rs).
let press: { x: number; y: number } | null = null;
let dragEndTimer: number | undefined;

function endDragSoon(ms: number): void {
  window.clearTimeout(dragEndTimer);
  dragEndTimer = window.setTimeout(() => {
    if (!dragging) return;
    dragging = false; // the app keeps the window on screen and saves its position
    setState(wantedState());
    jump();
  }, ms);
}

canvas.addEventListener("pointerdown", (e) => {
  if (e.button === 0) press = { x: e.clientX, y: e.clientY };
});
canvas.addEventListener("pointermove", (e) => {
  if (!press || dragging || !(e.buttons & 1)) return;
  if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4) return;
  press = null;
  dragging = true;
  setState("drag");
  endDragSoon(600);
  void win.startDragging();
});
canvas.addEventListener("pointerup", () => {
  if (press && !dragging) {
    say();
    jump();
  }
  press = null;
});
void win.onMoved(() => {
  if (dragging) endDragSoon(300);
});

// ---------- Wiring ----------
function update(): void {
  setState(wantedState());
  renderInfo();
}

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    draw();
    schedule();
  } else {
    window.clearTimeout(timer);
  }
});

// Keep relative times ("resets in 12 min") fresh.
window.setInterval(renderInfo, 30_000);

void listen<UsageSnapshot>(EVENT_USAGE, (e) => {
  snapshot = e.payload;
  update();
});
void listen<PetSettings>(EVENT_PET_SETTINGS, (e) => applySettings(e.payload));
void listen<string>(EVENT_LOCALE, (e) => {
  setLocale(e.payload);
  renderInfo();
});

const view = await invoke<PetView>("get_pet_view");
setLocale(view.locale);
applySettings(view.settings);
snapshot = view.snapshot;
state = wantedState();
draw();
schedule();
renderInfo();
await invoke("pet_ready");

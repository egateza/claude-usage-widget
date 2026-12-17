// Types for renderer.js, which stays plain JavaScript so it can be re-synced with the prototype.

export type PetState = "idle" | "alert" | "panic" | "sleep" | "fresh" | "offline" | "music" | "watch" | "drag";

/** Frame size in sprite pixels (square). */
export const N: number;
export const STATES: Record<PetState, { durs: number[]; blinkLast?: boolean }>;
export const ORDER: PetState[];
export const CHARACTERS: Record<string, object>;

/** Draws frame `i` of `state` into a 64×64 area of `ctx` at (x0, y0). */
export function renderFrame(
  ctx: CanvasRenderingContext2D,
  character: object,
  state: PetState,
  i: number,
  x0?: number,
  y0?: number,
): void;

/** Frame index of `state` after `ms` milliseconds of looping. */
export function frameAt(state: PetState, ms: number): number;

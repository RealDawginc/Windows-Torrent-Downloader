import type { Torrent } from "./api";

export type Speeds = { down: number[]; up: number[] };

/** One figure a second, so this is two minutes. */
export const MOST = 120;

const kept = new Map<string, Speeds>();
let lastTime = -Infinity;

/** Notes every torrent's speeds. Extra calls within the same second are skipped, to keep the seconds even. */
export function record(all: Torrent[], now: number): void {
  if (now - lastTime < 900) return;
  lastTime = now;
  for (const id of kept.keys()) if (!all.some((t) => t.id === id)) kept.delete(id);
  for (const t of all) {
    const s = kept.get(t.id) ?? { down: [], up: [] };
    if (!s.down.length && t.state !== "downloading" && t.state !== "sharing") continue;
    s.down = [...s.down, t.down_bps].slice(-MOST);
    s.up = [...s.up, t.up_bps].slice(-MOST);
    kept.set(t.id, s);
  }
}

export function speedsOf(id: string): Speeds {
  return kept.get(id) ?? { down: [], up: [] };
}

/** An SVG line through `values`, the newest at the right edge, `max` at the top. */
export function linePath(values: number[], max: number, height: number): string {
  const from = MOST - values.length;
  return values.map((v, i) => `${i ? "L" : "M"}${from + i} ${(height - (v / max) * height).toFixed(2)}`).join("");
}

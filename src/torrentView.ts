import type { Torrent } from "./api";
import { formatBytes, formatEta, formatSpeed } from "./format";

export type Filters = { state: string; sort: string };

/** What a torrent is doing: its state, or what WTD does with it once finished. */
export function phase(t: Torrent): Torrent["state"] | "unpacking" | "installing" {
  return t.installing !== null ? "installing" : t.unpacking !== null ? "unpacking" : t.state;
}

/** Whether there's no telling how much of the torrent is there or done. */
export function unknown(t: Torrent): boolean {
  return t.checking || t.installing !== null;
}

/** A torrent's name as a folder name Windows accepts. */
export function folderName(name: string): string {
  return name.replace(/[<>:"/\\|?*\x00-\x1f]+/g, " ").replace(/\s+/g, " ").slice(0, 80).replace(/[. ]+$/, "").trim() || "Game";
}

export function percent(t: { bytes_done: number; bytes_total: number; unpacking: number | null }): number {
  if (t.unpacking !== null) return t.unpacking;
  return t.bytes_total > 0 ? Math.min(100, (t.bytes_done / t.bytes_total) * 100) : 0;
}

/** The line under a torrent's name. */
export function detail(t: Torrent): string {
  if (t.installing !== null) return t.installing ? `Installing · ${formatBytes(t.installing)} written` : "Installing";
  if (t.unpacking !== null) return `Unpacking · ${t.unpacking}%`;
  const amount = `${formatBytes(t.bytes_done)} of ${formatBytes(t.bytes_total)}`;
  const parts = {
    checking: ["Checking files", formatBytes(t.bytes_total)],
    downloading:
      t.down_bps > 0
        ? ["Downloading", formatSpeed(t.down_bps), t.eta_secs !== null && `${formatEta(t.eta_secs)} left`, amount]
        : [t.peers > 0 ? "Waiting for data" : "Looking for peers", amount],
    sharing: ["Sharing", t.up_bps > 0 && formatSpeed(t.up_bps), formatBytes(t.bytes_total)],
    paused: ["Paused", t.checking ? "Checking files" : amount],
    done: ["Finished", formatBytes(t.bytes_total)],
    failed: [`Failed: ${t.error ?? "unknown error"}`],
  }[t.state];
  return parts.filter(Boolean).join(" · ");
}

/** The torrents to show, in order. `all` comes newest first. */
export function visible(all: Torrent[], filters: Filters, search: string): Torrent[] {
  const q = search.trim().toLowerCase();
  const finished = (t: Torrent) => t.state === "done" || t.state === "sharing";
  const list = all.filter((t) => (filters.state === "all" || finished(t) === (filters.state === "finished")) && t.name.toLowerCase().includes(q));
  if (filters.sort === "name") list.sort((a, b) => a.name.localeCompare(b.name));
  if (filters.sort === "size") list.sort((a, b) => b.bytes_total - a.bytes_total);
  return list;
}

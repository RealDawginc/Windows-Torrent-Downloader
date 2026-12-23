import { describe, expect, it } from "vitest";
import type { Torrent } from "./api";
import { detail, folderName, percent, phase, unknown, visible } from "./torrentView";

const MB = 1024 * 1024;
const t = (o: Partial<Torrent>): Torrent => ({
  id: "x", order: 0, name: "Debian", state: "downloading", checking: false, bytes_done: 5 * MB, bytes_total: 10 * MB, down_bps: 0, up_bps: 0, eta_secs: null, peers: 0, uploaded: 0, folder: "", error: null, unpacking: null, installing: null, ...o,
});

describe("detail", () => {
  it("shows speed and time left while downloading", () => {
    expect(detail(t({ down_bps: 2 * MB, eta_secs: 180 }))).toBe("Downloading · 2.0 MB/s · 3 min left · 5 MB of 10 MB");
  });
  it("says why nothing is arriving", () => {
    expect(detail(t({}))).toBe("Looking for peers · 5 MB of 10 MB");
    expect(detail(t({ peers: 2 }))).toBe("Waiting for data · 5 MB of 10 MB");
  });
  it("shows the error of a failed torrent", () => {
    expect(detail(t({ state: "failed", error: "disk full" }))).toBe("Failed: disk full");
  });
});

it("percent copes with an empty torrent", () => {
  expect(percent(t({}))).toBe(50);
  expect(percent(t({ bytes_total: 0 }))).toBe(0);
});

describe("visible", () => {
  const all = [t({ id: "b", name: "Ubuntu", bytes_total: 9 }), t({ id: "a", name: "Debian", state: "done", bytes_total: 5 }), t({ id: "c", name: "Arch", state: "sharing", bytes_total: 7 })];
  const ids = (state: string, sort: string, q = "") => visible(all, { state, sort }, q).map((x) => x.id).join("");
  it("filters, searches and sorts", () => {
    expect(ids("all", "added")).toBe("bac");
    expect(ids("finished", "added")).toBe("ac");
    expect(ids("unfinished", "added")).toBe("b");
    expect(ids("all", "name")).toBe("cab");
    expect(ids("all", "size")).toBe("bca");
    expect(ids("all", "added", " DEB ")).toBe("a");
  });
});

it("shows unpacking and installing over the state", () => {
  expect(detail(t({ state: "done", unpacking: 42 }))).toBe("Unpacking · 42%");
  expect(percent(t({ state: "done", unpacking: 42 }))).toBe(42);
  expect(detail(t({ state: "done", installing: 3 * MB }))).toBe("Installing · 3 MB written");
  expect(detail(t({ state: "done", installing: 0 }))).toBe("Installing");
  expect([phase(t({ unpacking: 0 })), phase(t({ installing: 0 })), phase(t({}))]).toEqual(["unpacking", "installing", "downloading"]);
});

it("folderName keeps names Windows accepts", () => {
  expect(folderName("Игра: Gold/Edition v1.2.")).toBe("Игра Gold Edition v1.2");
  expect(folderName("..\\..")).toBe("Game");
  expect(folderName("???")).toBe("Game");
});

it("doesn't pass off checking the files as progress", () => {
  const paused = t({ state: "paused", checking: true, bytes_done: 10 * MB });
  expect(detail(paused)).toBe("Paused · Checking files");
  expect(unknown(paused)).toBe(true);
  expect(unknown({ ...paused, checking: false })).toBe(false);
});

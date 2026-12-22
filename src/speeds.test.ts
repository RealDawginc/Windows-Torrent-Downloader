import { expect, it } from "vitest";
import type { Torrent } from "./api";
import { linePath, MOST, record, speedsOf } from "./speeds";

const t = (id: string, down_bps: number, state = "downloading") => ({ id, down_bps, up_bps: 1, state }) as Torrent;

it("keeps two minutes of even seconds, and forgets removed torrents", () => {
  for (let s = 0; s < MOST + 5; s++) {
    record([t("a", s), t("b", 0, "paused")], s * 1000);
    record([t("a", 999)], s * 1000 + 100); // a click made the list refresh early
  }
  expect(speedsOf("a").down).toHaveLength(MOST);
  expect(speedsOf("a").down[MOST - 1]).toBe(MOST + 4);
  expect(speedsOf("b").down).toEqual([]);
  record([], 1e6);
  expect(speedsOf("a").down).toEqual([]);
});

it("draws the newest at the right and the highest at the top", () => {
  expect(linePath([0, 5, 10], 10, 40)).toBe("M117 40.00L118 20.00L119 0.00");
  expect(linePath([], 10, 40)).toBe("");
});

import { describe, expect, it } from "vitest";
import { parseHash, toHash } from "./router";

describe("parseHash", () => {
  it("round-trips a torrent's page", () => {
    expect(parseHash("#/torrent/abc")).toEqual({ page: "torrent", param: "abc" });
    expect(toHash(parseHash("#/torrent/abc"))).toBe("#/torrent/abc");
  });

  it("round-trips a top-level page", () => {
    expect(toHash(parseHash("#/downloads"))).toBe("#/downloads");
  });

  it("falls back to the torrents", () => {
    for (const hash of ["", "#/nope", "#/torrent"]) expect(parseHash(hash)).toEqual({ page: "torrents" });
  });
});

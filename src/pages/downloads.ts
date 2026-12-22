import { watchTorrents } from "../api";
import { h, type PageRender } from "./page";
import { torrentList } from "./torrentList";

export const renderDownloads: PageRender = (el) => {
  const active = torrentList();
  const waiting = torrentList();
  const title = h("div", { class: "section-title" }, "Paused");
  const empty = h("p", { class: "empty" }, "Nothing downloading. Add a torrent from Torrents.");
  title.style.display = empty.style.display = "none";
  el.append(h("h1", {}, "Downloads"), empty, active.el, title, waiting.el);
  return watchTorrents((all) => {
    const now = all.filter((t) => t.state === "downloading" || t.state === "checking");
    const later = all.filter((t) => t.state === "paused" || t.state === "failed");
    active.show(now);
    waiting.show(later);
    title.style.display = later.length ? "" : "none";
    empty.style.display = now.length || later.length ? "none" : "";
  });
};

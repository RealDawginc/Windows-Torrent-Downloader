import { watchTorrents, type Torrent } from "../api";
import { visible, type Filters } from "../torrentView";
import { addTorrent } from "./addTorrent";
import { dropdown } from "./dropdown";
import { button, card, h, icon, ICONS, type PageRender } from "./page";
import { torrentList } from "./torrentList";

const filters: Filters = { state: "all", sort: "added" };

export const renderTorrents: PageRender = (el) => {
  let all: Torrent[] = [];
  const search = document.getElementById("search") as HTMLInputElement;
  const list = torrentList();
  const none = h("p", { class: "empty" }, "No torrents match.");
  const first = card({
    icon: icon(ICONS.add, "icon card-icon"),
    primary: "Add your first torrent",
    secondary: "Paste a magnet link or choose a .torrent file.",
    right: [button("Add a torrent", () => void addTorrent(), "btn accent")],
  });
  first.style.display = none.style.display = "none"; // until the list has loaded

  const draw = () => {
    const shown = visible(all, filters, search.value);
    list.show(shown);
    first.style.display = all.length ? "none" : "";
    none.style.display = all.length && !shown.length ? "" : "none";
  };
  const toolbar = h(
    "div",
    { class: "toolbar" },
    dropdown([["all", "All torrents"], ["unfinished", "Not finished"], ["finished", "Finished"]], filters.state, (v) => ((filters.state = v), draw()), "Show"),
    dropdown([["added", "Newest first"], ["name", "Sort by name"], ["size", "Sort by size"]], filters.sort, (v) => ((filters.sort = v), draw()), "Sort"),
    h("span", { class: "spacer" }),
    button("Add a torrent", () => void addTorrent(), "btn accent"),
  );
  el.append(h("h1", {}, "Torrents"), toolbar, h("div", { class: "cards" }, first), none, list.el);

  window.addEventListener("wtd:search", draw);
  const stop = watchTorrents((t) => {
    all = t;
    draw();
  });
  return () => {
    window.removeEventListener("wtd:search", draw);
    stop();
  };
};

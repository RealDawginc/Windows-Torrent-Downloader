import { api, type Extras, type Torrent } from "../api";
import { navigate } from "../router";
import { opensTile } from "../tileKeys";
import { detail, percent, phase, unknown } from "../torrentView";
import { installTorrent } from "./install";
import { speedGraph } from "./speedGraph";
import { animate, button, errText, h, icon, iconButton, ICONS, POP, RISE, toast } from "./page";

export function act(p: Promise<unknown>): void {
  p.catch((e) => toast(errText(e), true));
}

/** What can be done with a torrent, asked once each time it gets to its present phase. */
export function extrasOf(t: Torrent): Promise<Extras | null> {
  const finished = phase(t) === "done" || phase(t) === "sharing";
  return finished ? api.extras(t.id).catch(() => null) : Promise.resolve(null);
}

type Card = { el: HTMLElement; update: (t: Torrent) => void };

function torrentCard(id: string): Card {
  const glyph = icon("", "icon card-icon");
  const name = h("div", { class: "primary" });
  const line = h("div", { class: "secondary" });
  const bar = h("div");
  const progress = h("div", { class: "progress" }, bar);
  const controls = h("div", { class: "controls" });
  const graph = speedGraph(id, true);
  const el = h("div", { tabindex: "0" }, glyph, h("div", { class: "text" }, name, line, progress), graph.el, controls);
  const open = () => navigate({ page: "torrent", param: id });
  el.addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest("button")) open();
  });
  el.addEventListener("keydown", (e) => opensTile(e.key, e.target, el) && open());

  let now = "";
  let last: Torrent;

  function drawControls(extras: Extras | null): void {
    const at = phase(last);
    const folder = iconButton(ICONS.folder, "Open folder", () => act(api.openFolder(id)));
    const buttons =
      at === "installing"
        ? [folder]
        : at === "unpacking"
          ? [iconButton(ICONS.cancel, "Stop unpacking", () => act(api.stopUnpacking(id)))]
          : at === "paused" || at === "failed"
            ? [iconButton(ICONS.play, at === "failed" ? "Retry" : "Resume", () => act(api.resume(id)))]
            : [
                extras && (extras.setup || extras.can_unpack || extras.has_game) && button("Install", () => act(installTorrent(last, extras)), "btn accent"),
                at === "done" ? folder : iconButton(ICONS.pause, at === "sharing" ? "Stop sharing" : "Pause", () => act(api.pause(id))),
              ];
    controls.replaceChildren(...buttons.filter((b) => b instanceof HTMLElement));
    for (const b of controls.children) void animate(b as HTMLElement, POP);
  }

  return {
    el,
    update(t) {
      last = t;
      name.textContent = t.name;
      line.textContent = detail(t);
      bar.style.width = `${percent(t).toFixed(1)}%`;
      progress.classList.toggle("paused", phase(t) === "paused" && !t.checking);
      progress.classList.toggle("unknown", unknown(t));
      const at = phase(t);
      graph.el.hidden = at !== "downloading";
      if (!graph.el.hidden) graph.update();
      if (at === now) return; // buttons stay put, so a click is never lost
      now = at;
      el.className = `card clickable job${at === "failed" ? " error" : ""}`;
      glyph.textContent = { failed: ICONS.error, sharing: ICONS.upload, unpacking: ICONS.unpack, installing: ICONS.sync, done: ICONS.check, paused: ICONS.download, checking: ICONS.download, downloading: ICONS.download }[at];
      void animate(glyph, POP);
      progress.style.display = at === "done" || at === "sharing" ? "none" : "";
      drawControls(null);
      void extrasOf(t).then((x) => x && now === at && (x.setup || x.can_unpack || x.has_game) && drawControls(x));
    },
  };
}

/** Cards for torrents, updated in place. */
export function torrentList(): { el: HTMLElement; show: (list: Torrent[]) => void } {
  const el = h("div", { class: "cards" });
  const cards = new Map<string, Card>();
  return {
    el,
    show(list) {
      for (const id of cards.keys()) if (!list.some((t) => t.id === id)) cards.delete(id);
      const els = list.map((t) => {
        const card = cards.get(t.id) ?? torrentCard(t.id);
        cards.set(t.id, card);
        card.update(t);
        return card.el;
      });
      if (els.length !== el.children.length || els.some((e, i) => e !== el.children[i])) {
        const before = new Map(els.map((c) => [c, c.isConnected ? c.getBoundingClientRect().top : null]));
        el.replaceChildren(...els);
        // New cards rise in one after the other; the others glide to their new place.
        let fresh = 0;
        for (const card of els) {
          const from = before.get(card) ?? null;
          const by = from === null ? 0 : from - card.getBoundingClientRect().top;
          if (from === null) void animate(card, RISE, 300, 40 * Math.min(fresh++, 10));
          else if (by) void animate(card, [{ translate: `0 ${by}px` }, { translate: "0" }], 300);
        }
      }
    },
  };
}

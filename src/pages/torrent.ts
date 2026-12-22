import { api, watchTorrents, type Extras, type Settings, type Torrent } from "../api";
import { formatBytes, formatSpeed } from "../format";
import { navigate } from "../router";
import { detail, percent, phase, unknown } from "../torrentView";
import { installTorrent } from "./install";
import { speedGraph } from "./speedGraph";
import { animate, button, card, dialog, h, icon, ICONS, POP, type PageRender } from "./page";
import { act, extrasOf } from "./torrentList";

/** shortcut: a torrent page lists this many files; page through them if bigger torrents matter. */
const MOST_FILES = 500;

async function remove(t: Torrent): Promise<void> {
  const box = h("input", { type: "checkbox" });
  const body = h(
    "div",
    {},
    h("p", { class: "secondary-text" }, "It goes from WTD's list. The downloaded files stay where they are, unless you delete them too. Anything unpacked or installed stays."),
    h("label", { class: "check-row" }, box, "Also delete the downloaded files for good"),
  );
  if (!(await dialog({ title: `Remove ${t.name}?`, body, primary: "Remove" }))) return;
  navigate({ page: "torrents" });
  act(api.remove(t.id, box.checked));
}

export const renderTorrent: PageRender = (el, route) => {
  const id = route.param!;
  const crumb = h("a", { href: "#/torrents" }, "Torrents");
  const heading = h("span");
  const title = h("div", { class: "hero-title" });
  const line = h("div", { class: "secondary" });
  const bar = h("div");
  const progress = h("div", { class: "progress" }, bar);
  const actions = h("div", { class: "hero-actions" });
  const hero = h("div", { class: "hero" }, title, line, progress, actions);

  const row = (glyph: string, primary: string) => {
    const value = h("span");
    return { value, el: card({ icon: icon(glyph, "icon card-icon"), primary, secondary: value }) };
  };
  const speed = row(ICONS.speed, "Speed");
  const peers = row(ICONS.people, "Peers");
  const uploaded = row(ICONS.upload, "Uploaded since it last started");
  const folder = row(ICONS.folder, "Folder");
  const graph = speedGraph(id, false);
  const live = h("div", { class: "cards" }, speed.el, h("div", { class: "card graph-card" }, graph.el), peers.el, uploaded.el);
  const filesEl = h("div", { class: "card file-card" });
  const page = h(
    "div",
    { class: "rise" },
    hero,
    live,
    h("div", { class: "section-title" }, "Location"),
    h("div", { class: "cards" }, folder.el),
    h("div", { class: "section-title" }, "Files"),
    h("div", { class: "cards" }, filesEl),
  );
  const gone = h("p", { class: "empty" }, "That torrent isn't in WTD any more.");
  page.style.display = gone.style.display = "none";
  el.append(h("h1", { class: "breadcrumb" }, crumb, icon(ICONS.chevron), heading), gone, page);

  let settings: Settings | null = null;
  let extras: Extras | null = null;
  let last: Torrent | undefined;
  let drawn = "";
  let sizes: HTMLElement[] = [];

  function drawActions(t: Torrent): void {
    const at = phase(t);
    const key = `${at} ${settings?.seed} ${extras?.setup} ${extras?.can_unpack}`;
    if (key === drawn) return; // buttons stay put, so a click is never lost
    drawn = key;
    const main = (glyph: string, label: string, go: () => void) => {
      const b = button(icon(glyph), go, "hero-play");
      b.title = label;
      b.setAttribute("aria-label", label);
      return b;
    };
    const resume = () => act(api.resume(id));
    const openFolder = () => act(api.openFolder(id));
    const done = at === "done";
    const wide = (glyph: string, label: string, go: () => void) => button(h("span", {}, icon(glyph), label), go, "btn accent");
    let buttons: (HTMLElement | null | false | undefined)[];
    if (at === "unpacking") buttons = [button("Stop unpacking", () => act(api.stopUnpacking(id)))];
    else if (at === "installing") buttons = [button("Open folder", openFolder)];
    else {
      const next = !!(extras?.setup || extras?.can_unpack) && wide(ICONS.download, "Install", () => last && extras && act(installTorrent(last, extras)));
      buttons = [
        next,
        at === "paused" || at === "failed"
          ? main(ICONS.play, at === "failed" ? "Retry" : "Resume", resume)
          : !done && main(ICONS.pause, at === "sharing" ? "Stop sharing" : "Pause", () => act(api.pause(id))),
        done && !next ? main(ICONS.folder, "Open folder", openFolder) : button("Open folder", openFolder),
        done && settings?.seed && button("Share", resume),
        extras?.can_unpack && button("Unpack", () => act(api.unpack(id))),
        !!extras?.setup && button("Run setup", () => act(api.runSetup(id))),
        button("Remove", () => last && void remove(last)),
      ];
    }
    actions.replaceChildren(...buttons.filter((b) => b instanceof HTMLElement));
    for (const b of actions.children) void animate(b as HTMLElement, POP);
  }

  async function drawFiles(): Promise<void> {
    const files = await api.files(id).catch(() => []);
    const text = (f: (typeof files)[number]) => (!f.selected ? `Not downloading · ${formatBytes(f.size)}` : f.done >= f.size ? formatBytes(f.size) : `${formatBytes(f.done)} of ${formatBytes(f.size)}`);
    const shown = files.slice(0, MOST_FILES);
    if (sizes.length === shown.length) return shown.forEach((f, i) => (sizes[i].textContent = text(f)));
    sizes = shown.map((f) => h("span", { class: "size" }, text(f)));
    filesEl.replaceChildren(
      ...shown.map((f, i) => h("div", { class: `file${f.selected ? "" : " skipped"}` }, h("span", { class: "name" }, f.name), sizes[i])),
      ...(files.length > MOST_FILES ? [h("p", { class: "secondary-text" }, `And ${files.length - MOST_FILES} more`)] : []),
    );
  }

  function draw(all: Torrent[]): void {
    const before = last && phase(last);
    last = all.find((t) => t.id === id);
    page.style.display = last ? "" : "none";
    gone.style.display = last ? "none" : "";
    if (!last) return;
    const t = last;
    heading.textContent = title.textContent = t.name;
    line.textContent = detail(t);
    bar.style.width = `${percent(t).toFixed(1)}%`;
    progress.classList.toggle("paused", phase(t) === "paused" && !t.checking);
    progress.classList.toggle("unknown", unknown(t));
    const at = phase(t);
    progress.style.display = at === "done" || at === "sharing" ? "none" : "";
    live.style.display = t.state === "downloading" || t.state === "sharing" ? "" : "none";
    speed.value.textContent = `Down ${formatSpeed(t.down_bps)} · Up ${formatSpeed(t.up_bps)}`;
    graph.update();
    peers.value.textContent = `${t.peers} connected`;
    uploaded.value.textContent = formatBytes(t.uploaded);
    folder.value.textContent = t.folder;
    if (at !== before) {
      extras = null;
      void extrasOf(t).then((x) => {
        if (!last || phase(last) !== at) return;
        extras = x;
        drawActions(last);
      });
    }
    drawActions(t);
    if (at !== before || at === "downloading") void drawFiles();
  }

  api.settingsGet().then((s) => {
    settings = s;
    if (last) drawActions(last);
  }, () => {});
  return watchTorrents(draw);
};

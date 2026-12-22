import { open } from "@tauri-apps/plugin-dialog";
import { api, type Preview } from "../api";
import { formatBytes } from "../format";
import { navigate } from "../router";
import { button, dialog, errText, h, toast } from "./page";

/** Shows what's in a torrent, then starts the download. Asks for a magnet link or file if not given one. */
export async function addTorrent(given?: string): Promise<void> {
  try {
    const source = given ?? (await askSource());
    if (!source) return;
    const preview = await lookUp(source);
    if (preview) await choose(preview);
  } catch (e) {
    toast(errText(e), true);
  }
}

let opening: Promise<void> = Promise.resolve();

/** Adds what Windows asked WTD to open, one after the other. */
export function openGiven(): void {
  api.takeToOpen().then((all) => all.forEach((t) => (opening = opening.then(() => addTorrent(t)))), () => {});
}

async function askSource(): Promise<string | null> {
  const input = h("input", { type: "text", class: "wide", "aria-label": "Magnet link", placeholder: "magnet:?xt=…", spellcheck: "false" });
  const pressPrimary = () => input.closest(".dialog")?.querySelector<HTMLElement>(".btn.accent")?.click();
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") pressPrimary();
  });
  const file = button("Choose a .torrent file", async () => {
    const picked = await open({ multiple: false, title: "Choose a torrent", filters: [{ name: "Torrents", extensions: ["torrent"] }] });
    if (typeof picked !== "string") return;
    input.value = picked;
    pressPrimary();
  });
  const body = h("div", {}, h("div", { class: "field-label" }, "Magnet link"), input, h("div", { class: "field-label" }, "Or a file on this PC"), file);
  const answer = dialog({ title: "Add a torrent", body, primary: "Next" });
  input.focus();
  return (await answer) ? input.value.trim() : null;
}

async function lookUp(source: string): Promise<Preview | null> {
  const found = new AbortController();
  let cancelled = false;
  const body = h("div", { class: "loading" }, h("span", { class: "spinner" }), "A magnet link can take a minute or two.");
  void dialog({ title: "Looking up the torrent", body, primary: "Cancel", secondary: null, done: found.signal }).then(() => (cancelled = !found.signal.aborted));
  try {
    const preview = await api.preview(source);
    return cancelled ? null : preview;
  } catch (e) {
    if (cancelled) return null;
    throw e;
  } finally {
    found.abort();
  }
}

async function choose(p: Preview): Promise<void> {
  let folder = (await api.settingsGet()).download_folder;
  const chosen = new Set(p.files.filter((f) => f.selected).map((f) => f.index));
  const size = h("p", { class: "secondary-text" });
  const path = h("div", { class: "path" }, folder);
  const full = h("p", { class: "warning-text", role: "status" });
  let free: number | null = null;
  const look = async () => {
    free = await api.freeSpace(folder).catch(() => null);
    draw();
  };
  const change = button("Change folder", async () => {
    const picked = await open({ directory: true, multiple: false, defaultPath: folder, title: "Download to" });
    if (typeof picked !== "string") return;
    path.textContent = folder = picked;
    void look();
  });

  const everything = h("input", { type: "checkbox" });
  const boxes = p.files.map((f) => {
    const box = h("input", { type: "checkbox" });
    box.addEventListener("change", () => {
      if (box.checked) chosen.add(f.index);
      else chosen.delete(f.index);
      draw();
    });
    return { f, box };
  });
  everything.addEventListener("change", () => {
    chosen.clear();
    if (everything.checked) p.files.forEach((f) => chosen.add(f.index));
    draw();
  });
  function draw(): void {
    boxes.forEach(({ f, box }) => (box.checked = chosen.has(f.index)));
    everything.checked = chosen.size === p.files.length;
    everything.indeterminate = chosen.size > 0 && !everything.checked;
    const total = p.files.reduce((sum, f) => sum + (chosen.has(f.index) ? f.size : 0), 0);
    size.textContent = `${chosen.size} of ${p.files.length} ${p.files.length === 1 ? "file" : "files"} · ${formatBytes(total)}`;
    full.textContent = free !== null && total > free ? `This may not fit: the drive has ${formatBytes(free)} free` : "";
    // Not there yet the first time.
    const primary = path.closest(".dialog")?.querySelector<HTMLButtonElement>(".btn.accent");
    if (primary) primary.disabled = chosen.size === 0;
  }
  void look();
  draw();

  const body = h(
    "div",
    {},
    size,
    h("div", { class: "field-label" }, "Download to"),
    h("div", { class: "path-row" }, path, change),
    full,
    ...(p.files.length > 1
      ? [
          h("label", { class: "check-row file" }, everything, h("span", { class: "name" }, "All files")),
          h("div", { class: "files" }, ...boxes.map(({ f, box }) => h("label", { class: "file" }, box, h("span", { class: "name" }, f.name), h("span", { class: "size" }, formatBytes(f.size))))),
        ]
      : []),
  );
  if (!(await dialog({ title: p.name, body, primary: "Download" }))) return;

  const files = [...chosen];
  if (!(await api.add(p.id, folder, files, false))) {
    const use = await dialog({
      title: "Some files are already there",
      body: "WTD can check them and carry on from what matches. Anything in them that doesn't match this torrent is overwritten.",
      primary: "Use these files",
    });
    if (!use) return;
    await api.add(p.id, folder, files, true);
  }
  toast(`${p.name} added`);
  navigate({ page: "downloads" });
}

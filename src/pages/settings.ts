import { version } from "../../package.json";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type Settings, type Theme } from "../api";
import { button, card, errText, h, icon, ICONS, saveSettings, toast, toggleSwitch, type PageRender } from "./page";
import { dropdown } from "./dropdown";
import { setSmoothScroll } from "../smoothScroll";

/** Every theme, and whether it builds on Windows' light or dark look. The colours are in tokens.css. */
export const THEMES: [theme: Theme, name: string, base: "light" | "dark" | null][] = [
  ["system", "Use system setting", null],
  ["light", "Light", "light"],
  ["dark", "Dark", "dark"],
  ["black", "Black", "dark"],
  ["slate", "Slate", "dark"],
  ["forest", "Forest", "dark"],
  ["plum", "Plum", "dark"],
  ["mist", "Mist", "light"],
  ["sand", "Sand", "light"],
  ["blossom", "Blossom", "light"],
];

export function applyTheme(theme: Theme): void {
  const root = document.documentElement;
  const base = THEMES.find(([t]) => t === theme)?.[2] ?? null;
  root.classList.toggle("light", base === "light");
  root.classList.toggle("dark", base === "dark");
  root.dataset.theme = theme;
  // The Mica backdrop follows the window's theme, so a forced light/dark page needs a matching window.
  try {
    getCurrentWindow()
      .setTheme(base)
      .catch(() => {});
  } catch {
    /* outside Tauri */
  }
}

/** Whether things move. */
export function applyLook(s: Settings): void {
  setSmoothScroll(s.smooth_scrolling);
  document.documentElement.classList.toggle("still", !s.animations);
}

type Switches = "clean_up" | "notifications" | "smooth_scrolling" | "animations" | "seed";

export const renderSettings: PageRender = (el) => {
  const list = h("div", { class: "cards rise" });
  el.append(h("h1", {}, "Settings"), list);

  // Changes are saved without drawing the page again, which would cut the switches' animation short.
  function draw(s: Settings): void {
    const section = (name: string) => h("div", { class: "section-title" }, name);
    const row = (glyph: string, primary: string, secondary: string | Node, ...right: Node[]) => card({ icon: icon(glyph, "icon card-icon"), primary, secondary, right });
    const change = (edit: (s: Settings) => void) => {
      edit(s);
      applyLook(s);
      void saveSettings(edit);
    };
    const onOff = (glyph: string, key: Switches, primary: string, secondary: string) => row(glyph, primary, secondary, toggleSwitch(s[key], (on) => change((s) => (s[key] = on)), primary));

    const folder = h("span", { class: "path" }, s.download_folder);
    const limit = (key: "download_limit_kbps" | "upload_limit_kbps", label: string) => {
      const input = h("input", { type: "number", min: "16", step: "100", placeholder: "Unlimited", "aria-label": label });
      input.value = s[key] ? String(s[key]) : "";
      input.addEventListener("change", () => {
        const v = Math.floor(Number(input.value) || 0);
        const kbps = v > 0 ? Math.min(Math.max(v, 16), 4_000_000) : null;
        input.value = kbps ? String(kbps) : "";
        change((s) => (s[key] = kbps));
      });
      return input;
    };

    const byDefault = h("span", {}, "Checking…");
    const makeDefault = button("Make default", () => {
      api.makeDefaultApp().then((done) => (done ? showDefault(true) : toast("Choose WTD for .torrent and magnet in Windows Settings")), (e) => toast(errText(e), true));
    });
    makeDefault.style.display = "none";
    const showDefault = (is: boolean) => {
      byDefault.textContent = is ? "WTD opens .torrent files and magnet links" : "Open .torrent files and magnet links with WTD";
      makeDefault.style.display = is ? "none" : "";
    };
    api.isDefaultApp().then(showDefault, () => showDefault(false));

    list.replaceChildren(
      section("Downloads"),
      row(
        ICONS.folder,
        "Download folder",
        folder,
        button("Browse", async () => {
          const picked = await open({ directory: true, multiple: false, defaultPath: s.download_folder, title: "Download folder" });
          if (typeof picked !== "string") return;
          folder.textContent = picked;
          change((s) => (s.download_folder = picked));
        }),
      ),
      row(ICONS.download, "Download speed limit", "In KB/s, 16 or more. Leave empty for no limit.", limit("download_limit_kbps", "Download speed limit in KB/s")),
      row(ICONS.upload, "Upload speed limit", "In KB/s, 16 or more. Leave empty for no limit.", limit("upload_limit_kbps", "Upload speed limit in KB/s")),
      onOff(ICONS.people, "seed", "Keep sharing finished torrents", "Others can download from you while WTD is open. When off, sharing stops as soon as a download finishes"),
      onOff(ICONS.delete, "clean_up", "Delete downloads after installing", "Once a game is installed, its torrent, downloaded files and unpacked files are deleted for good. After a game's own setup, WTD asks first"),
      onOff(ICONS.bell, "notifications", "Notifications", "Tell me when downloads finish or run into trouble"),
      row(ICONS.file, "Default torrent app", byDefault, makeDefault),
      section("Appearance"),
      row(
        ICONS.theme,
        "Theme",
        "The first three use your Windows accent colour. The others have their own.",
        dropdown(THEMES.map(([theme, name]): [string, string] => [theme, name]), s.theme, (v) => {
          applyTheme(v as Theme);
          change((s) => (s.theme = v as Theme));
        }, "Theme"),
      ),
      onOff(ICONS.sync, "animations", "Animations", "Pages, cards, buttons and messages move and fade"),
      onOff(ICONS.list, "smooth_scrolling", "Smooth scrolling", "The mouse wheel glides through pages instead of jumping"),
      section("About"),
      row(
        ICONS.info,
        `WTD (Windows Torrent Downloader) ${version}`,
        "Free software under the GNU GPL v3 or later. Torrents are handled by librqbit (Apache 2.0).",
      ),
    );
  }

  api.settingsGet().then(draw, (e) => list.replaceChildren(h("p", { class: "empty" }, errText(e))));
};

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { currentRoute, navigate, onRouteChange, startRouter, type Page, type Route } from "./router";
import { NavHistory } from "./navHistory";
import { stopScroll, wireSmoothScroll } from "./smoothScroll";
import type { PageRender } from "./pages/page";
import { renderTorrents } from "./pages/torrents";
import { renderDownloads } from "./pages/downloads";
import { applyLook, applyTheme as applyThemeSetting, renderSettings } from "./pages/settings";
import { api, watchTorrents } from "./api";
import { record } from "./speeds";
import { openGiven } from "./pages/addTorrent";
import { renderTorrent } from "./pages/torrent";

const PAGES: Record<Page, PageRender> = {
  torrents: renderTorrents,
  downloads: renderDownloads,
  settings: renderSettings,
  torrent: renderTorrent,
};

let cleanup: void | (() => void);
const history = new NavHistory();

function show(route: Route): void {
  if (cleanup) cleanup();
  stopScroll();
  const content = document.getElementById("content")!;
  content.replaceChildren();
  content.scrollTop = 0;
  cleanup = PAGES[route.page](content, route);

  const navPage = route.page === "torrent" ? "torrents" : route.page;
  document.querySelectorAll<HTMLElement>(".nav-item").forEach((a) => {
    a.classList.toggle("selected", a.dataset.page === navPage);
  });
  history.visit(route);
  (document.getElementById("back") as HTMLButtonElement).disabled = !history.canGoBack;
  (document.getElementById("forward") as HTMLButtonElement).disabled = !history.canGoForward;
}

async function applyTheme(): Promise<void> {
  try {
    const accent = await invoke<string>("get_accent_color");
    document.documentElement.style.setProperty("--accent", accent);
  } catch {
    /* keep default accent outside Tauri */
  }
  try {
    document.body.classList.toggle("solid", !(await invoke<boolean>("has_mica")));
  } catch {
    document.body.classList.add("solid");
  }
}

function wireChrome(): void {
  const win = getCurrentWindow();
  document.getElementById("win-min")!.addEventListener("click", () => win.minimize());
  document.getElementById("win-close")!.addEventListener("click", () => win.close());
  const go = (r: Route | undefined) => r && navigate(r);
  document.getElementById("back")!.addEventListener("click", () => go(history.back()));
  document.getElementById("forward")!.addEventListener("click", () => go(history.forward()));
  wireSmoothScroll(document.getElementById("content")!);
  document.querySelectorAll<HTMLElement>(".nav-item").forEach((a) => {
    a.addEventListener("click", () => navigate({ page: a.dataset.page as Page }));
  });
  document.getElementById("search")!.addEventListener("input", () => {
    if (currentRoute().page !== "torrents") navigate({ page: "torrents" });
    window.dispatchEvent(new CustomEvent("wtd:search"));
  });
}

function wireBadge(): void {
  const badge = document.getElementById("downloads-badge")!;
  watchTorrents((all) => {
    record(all, performance.now());
    const n = all.filter((t) => t.state === "downloading" || t.state === "checking").length;
    badge.textContent = n > 0 ? String(n) : "";
    badge.closest(".nav-item")!.classList.toggle("downloading", n > 0);
  });
}

window.addEventListener("DOMContentLoaded", async () => {
  await applyTheme();
  try {
    const settings = await api.settingsGet();
    applyThemeSetting(settings.theme);
    applyLook(settings);
  } catch {
    /* outside Tauri */
  }
  wireChrome();
  onRouteChange(show);
  startRouter();
  wireBadge();
  void listen("to-open", openGiven);
  openGiven();
});

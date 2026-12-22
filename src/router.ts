export type Page = "torrents" | "downloads" | "settings" | "torrent";
export type Route = { page: Page; param?: string };

const TOP_LEVEL: string[] = ["torrents", "downloads", "settings"];

export function parseHash(hash: string): Route {
  const [page, param] = hash.replace(/^#\/?/, "").split("/");
  if (page === "torrent" && param) return { page, param };
  if (TOP_LEVEL.includes(page)) return { page: page as Page };
  return { page: "torrents" };
}

export function toHash(r: Route): string {
  return r.param !== undefined ? `#/${r.page}/${r.param}` : `#/${r.page}`;
}

type Listener = (r: Route) => void;
const listeners: Listener[] = [];

export function onRouteChange(fn: Listener): void {
  listeners.push(fn);
}

export function currentRoute(): Route {
  return parseHash(window.location.hash);
}

export function navigate(r: Route): void {
  const h = toHash(r);
  if (window.location.hash === h) {
    listeners.forEach((l) => l(r));
  } else {
    window.location.hash = h;
  }
}

export function startRouter(): void {
  const tell = () => listeners.forEach((l) => l(currentRoute()));
  window.addEventListener("hashchange", tell);
  tell();
}

import { open } from "@tauri-apps/plugin-dialog";
import { api, type Extras, type Torrent } from "../api";
import { folderName } from "../torrentView";
import { dialog, button, h, toast } from "./page";

/** Asks where to, then installs a finished torrent without its setup's own window. */
export async function installTorrent(t: Torrent, extras: Extras): Promise<void> {
  const name = folderName(t.name);
  let folder = `${extras.games_folder}\\${name}`;
  const path = h("div", { class: "path" }, folder);
  const change = button("Change folder", async () => {
    const picked = await open({ directory: true, multiple: false, title: "Install in" });
    if (typeof picked === "string") path.textContent = folder = `${picked.replace(/\\$/, "")}\\${name}`;
  });
  const body = h(
    "div",
    {},
    h("p", { class: "secondary-text" }, `WTD works ${extras.setup} for you. Only do this with torrents you trust. Windows may ask you to allow it.`),
    h("div", { class: "field-label" }, "Install in"),
    h("div", { class: "path-row" }, path, change),
  );
  if (!(await dialog({ title: `Install ${t.name}?`, body, primary: "Install" }))) return;
  const quiet = await api.install(t.id, folder);
  toast(quiet ? `Installed in ${folder}` : "WTD can't work this kind of setup, so its own window has opened");
}

import { open } from "@tauri-apps/plugin-dialog";
import { api, type Extras, type Torrent } from "../api";
import { folderName } from "../torrentView";
import { dialog, button, h, toast } from "./page";

/** Asks where to, then installs a finished torrent without its setup's own window, unpacking it first if need be. */
export async function installTorrent(t: Torrent, extras: Extras): Promise<void> {
  const name = folderName(t.name);
  let folder = `${extras.games_folder}\\${name}`;
  const path = h("div", { class: "path" }, folder);
  const change = button("Change folder", async () => {
    const picked = await open({ directory: true, multiple: false, title: "Install in" });
    if (typeof picked === "string") path.textContent = folder = `${picked.replace(/\\$/, "")}\\${name}`;
  });
  const cleanUp = (await api.settingsGet()).clean_up;
  const body = h(
    "div",
    {},
    h("p", { class: "secondary-text" }, `${extras.setup ? `WTD works ${extras.setup} for you.` : "WTD unpacks this, then works the setup in it for you."} Only do this with torrents you trust. Windows may ask you to allow it.`),
    h("div", { class: "field-label" }, "Install in"),
    h("div", { class: "path-row" }, path, change),
    cleanUp && h("p", { class: "secondary-text note" }, "Afterwards the torrent and its downloaded files are deleted for good. You can turn that off in Settings."),
  );
  if (!(await dialog({ title: `Install ${t.name}?`, body, primary: "Install" }))) return;
  const said = {
    installed: `Installed in ${folder}`,
    cleaned_up: `Installed in ${folder}. The download is deleted`,
    own_window: "WTD can't work this kind of setup, so its own window has opened",
    no_setup: "There's no setup in it, so it's only unpacked",
    stopped: "",
  }[await api.install(t.id, folder)];
  if (said) toast(said);
}

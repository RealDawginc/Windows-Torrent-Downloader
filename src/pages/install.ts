import { open } from "@tauri-apps/plugin-dialog";
import { api, type Extras, type Torrent } from "../api";
import { folderName } from "../torrentView";
import { dialog, button, h, toast } from "./page";

/** Opens the setup a finished torrent comes with. If there's none, asks where to and lets WTD put the game there. */
export async function installTorrent(t: Torrent, extras: Extras): Promise<void> {
  const name = folderName(t.name);
  let folder = `${extras.games_folder}\\${name}`;
  const cleanUp = (await api.settingsGet()).clean_up;
  if (!extras.setup) {
    const path = h("div", { class: "path" }, folder);
    const change = button("Change folder", async () => {
      const picked = await open({ directory: true, multiple: false, title: "Install in" });
      if (typeof picked === "string") path.textContent = folder = `${picked.replace(/\\$/, "")}\\${name}`;
    });
    const what = extras.has_game
      ? "This has no setup, so WTD puts the game in the folder below, with shortcuts in the Start menu and on the desktop."
      : "WTD unpacks this first. If there's a setup in it, that opens and asks you where to install. If not, WTD puts the game in the folder below, with shortcuts in the Start menu and on the desktop.";
    const body = h(
      "div",
      {},
      h("p", { class: "secondary-text" }, `${what} Only do this with torrents you trust.`),
      h("div", { class: "field-label" }, "Install in"),
      h("div", { class: "path-row" }, path, change),
      cleanUp && h("p", { class: "secondary-text note" }, "Afterwards the torrent and its downloaded files are deleted for good. You can turn that off in Settings."),
    );
    if (!(await dialog({ title: `Install ${t.name}?`, body, primary: "Install" }))) return;
  }
  const result = await api.install(t.id, folder);
  if (result === "setup_done" && cleanUp) {
    const text = "Its setup has closed. If the game is installed, WTD can now delete the torrent, its downloaded files and anything it unpacked, for good. Keep them if the setup is still busy, or if you installed the game inside the download's folder.";
    const answer = dialog({ title: `Delete the download of ${t.name}?`, body: text, primary: "Delete", secondary: "Keep" });
    document.querySelector<HTMLElement>(".dialog-backdrop:last-child .footer button:last-child")?.focus(); // it pops up by itself, so Enter mustn't delete
    if (await answer) await api.cleanUp(t.id);
    return;
  }
  const said = {
    installed: `Installed in ${folder}`,
    cleaned_up: `Installed in ${folder}. The download is deleted`,
    setup_done: "",
    setup_closed: "The setup closed before it was done",
    no_game: "There's no setup or game in it, so it's only unpacked",
    stopped: "",
  }[result];
  if (said) toast(said);
}

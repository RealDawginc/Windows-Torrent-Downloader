import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type TorrentState = "checking" | "downloading" | "sharing" | "paused" | "done" | "failed";

export type Torrent = {
  id: string;
  order: number;
  name: string;
  state: TorrentState;
  /** Its files are being looked over, as after every restart. `bytes_done` counts that until it's over. */
  checking: boolean;
  bytes_done: number;
  bytes_total: number;
  down_bps: number;
  up_bps: number;
  eta_secs: number | null;
  peers: number;
  uploaded: number;
  folder: string;
  error: string | null;
  /** Percent, while it's being unpacked. */
  unpacking: number | null;
  /** Bytes copied while WTD installs it; 0 while its setup is open. */
  installing: number | null;
};

/** What can be done with a finished torrent. */
export type Extras = { setup: string | null; can_unpack: boolean; has_game: boolean; games_folder: string };

export type TorrentFile = { index: number; name: string; size: number; done: number; selected: boolean };
export type Preview = { id: string; name: string; files: TorrentFile[] };

export type Theme = "system" | "light" | "dark" | "black" | "slate" | "forest" | "plum" | "mist" | "sand" | "blossom";

export type Settings = {
  theme: Theme;
  animations: boolean;
  smooth_scrolling: boolean;
  notifications: boolean;
  seed: boolean;
  /** Delete a torrent with its files once its game is installed. */
  clean_up: boolean;
  download_folder: string;
  download_limit_kbps: number | null;
  upload_limit_kbps: number | null;
};

export type Installed = "installed" | "cleaned_up" | "setup_done" | "setup_closed" | "no_game" | "stopped";

export const api = {
  list: () => invoke<Torrent[]>("torrents_list"),
  files: (id: string) => invoke<TorrentFile[]>("torrent_files", { id }),
  preview: (source: string) => invoke<Preview>("torrent_preview", { source }),
  /** False, with nothing done, when files are already there and `overwrite` is off. */
  add: (id: string, folder: string, files: number[], overwrite: boolean) => invoke<boolean>("torrent_add", { id, folder, files, overwrite }),
  pause: (id: string) => invoke<void>("torrent_pause", { id }),
  resume: (id: string) => invoke<void>("torrent_resume", { id }),
  remove: (id: string, deleteFiles: boolean) => invoke<void>("torrent_remove", { id, deleteFiles }),
  openFolder: (id: string) => invoke<void>("torrent_open_folder", { id }),
  extras: (id: string) => invoke<Extras>("torrent_extras", { id }),
  /** These two settle once it's done. Installing unpacks first if need be; `folder` only counts without a setup. */
  unpack: (id: string) => invoke<void>("torrent_unpack", { id }),
  install: (id: string, folder: string) => invoke<Installed>("torrent_install", { id, folder }),
  /** Room left on a folder's drive, in bytes. */
  freeSpace: (folder: string) => invoke<number | null>("free_space", { folder }),
  stopUnpacking: (id: string) => invoke<void>("torrent_unpack_stop", { id }),
  /** Deletes an installed torrent with all its files, unpacked ones too. */
  cleanUp: (id: string) => invoke<void>("torrent_clean_up", { id }),
  /** Torrents Windows asked WTD to open. */
  takeToOpen: () => invoke<string[]>("take_to_open"),
  isDefaultApp: () => invoke<boolean>("default_app_get"),
  /** False when Windows Settings was opened for the user to choose. */
  makeDefaultApp: () => invoke<boolean>("default_app_set"),
  settingsGet: () => invoke<Settings>("settings_get"),
  settingsSet: (settings: Settings) => invoke<void>("settings_set", { settings }),
};

let saving: Promise<void> = Promise.resolve();

/** Changes the saved settings, one change at a time so none is lost. */
export function changeSettings(edit: (s: Settings) => void): Promise<void> {
  const next = saving.then(async () => {
    const s = await api.settingsGet();
    edit(s);
    await api.settingsSet(s);
  });
  saving = next.catch(() => {});
  return next;
}

/** Calls `fn` with every torrent, now and whenever something changes. Returns how to stop. */
export function watchTorrents(fn: (all: Torrent[]) => void): () => void {
  let on = true;
  const tell = (all: Torrent[]) => {
    if (on) fn(all);
  };
  const unlisten = listen<Torrent[]>("torrents", (e) => tell(e.payload));
  api.list().then(tell, () => {});
  return () => {
    on = false;
    unlisten.then((u) => u());
  };
}

# WTD (Windows Torrent Downloader)

A torrent downloader for Windows 11, styled like its Settings app. It can also unpack what it downloads and install games for you.

Only download what you have the right to, and only install from sources you trust.

## What it does

- Adds torrents from a magnet link or a `.torrent` file, and lets you pick the folder and files.
- Can be the app Windows opens `.torrent` files and magnet links with (Settings, **Default torrent app**).
- Unpacks ZIP, 7Z and RAR downloads, also ones split into parts, with nothing else to install.
- Finds the setup in a finished torrent and installs the game for you, without the setup's own window (**Install**).
- Pause, resume, download and upload speed limits, and notifications.
- Carries on where it left off when you open it again.
- Stops sharing when a download finishes, unless you turn on **Keep sharing finished torrents**.
- Light, dark and seven coloured themes.

## Good to know

- **Install** works Inno Setup and NSIS setups by themselves, with their standard choices. Other kinds open their own window. Use **Run setup** to choose the language or parts yourself.
- Windows may still ask before a setup starts. An install can't be stopped halfway, and carries on if you close WTD.
- Archives with a password can't be unpacked. The archives stay after unpacking, so there has to be room for both.
- Other people in a torrent can see your IP address.
- WTD uploads to others while it downloads.
- It doesn't accept incoming connections, so it never asks for a firewall or router change. Sharing reaches fewer people this way.
- Closing the window while something downloads or unpacks only minimizes it, and Windows tells you when a download is finished. Otherwise it closes fully. To quit during a download, pause it first.
- Files you leave out of a torrent can still show up in its folder, empty.

If you move or delete `wtd.exe` after making it the default, press **Make default** again from the new one.

Settings and the torrent list are in `%LOCALAPPDATA%\WTD`.

## Building

There is no download yet, so build it yourself. Needs [Rust](https://rustup.rs) and [Node.js](https://nodejs.org) on Windows.

```powershell
git clone https://github.com/RealDawginc/Windows-Torrent-Downloader
cd Windows-Torrent-Downloader
npm install
npm run quick
```

The result is `src-tauri/target/quick/wtd.exe`. `npx tauri build` makes the smaller release version and an installer.

Tests: `cargo test` in `src-tauri`, and `npm test`. For something to download while trying the app, `cargo test serve -- --ignored --nocapture` prints a magnet link that works on the same PC for 5 minutes.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Torrents are handled by [librqbit](https://github.com/ikatson/rqbit) (Apache 2.0), RAR files by [rars](https://github.com/bitplane/rars) (Apache 2.0). Built with [Tauri](https://tauri.app).

# WTD (Windows Torrent Downloader)

A torrent downloader for Windows 11, styled like its Settings app. It can also unpack what it downloads and install games for you.

![The torrent list, with sample data](docs/list.png)

Only download what you have the right to, and only install from sources you trust.

## Getting it

Download `WTD_1.0.1_x64-setup.exe` from [Releases](https://github.com/RealDawginc/Windows-Torrent-Downloader/releases). It isn't signed, so Windows SmartScreen may warn you: choose **More info**, then **Run anyway** if you trust it. Or build it yourself, see below.

## What it does

- Adds torrents from a magnet link or a `.torrent` file, and lets you pick the folder and files.
- Can be the app Windows opens `.torrent` files and magnet links with (Settings, **Default torrent app**).
- Unpacks ZIP, 7Z and RAR downloads, also ones split into parts, with nothing else to install.
- Installs the game in a finished torrent (**Install**): it opens the setup the game comes with, or puts the game in place itself when there's none, with shortcuts in the Start menu and on the desktop. It unpacks the download first if need be, and can delete it afterwards (off unless you turn it on in Settings).
- Pause, resume, download and upload speed limits, and notifications.
- Shows each torrent's speed over the last two minutes.
- Warns you when a download may not fit on the drive.
- Carries on where it left off when you open it again.
- Stops sharing when a download finishes, unless you turn on **Keep sharing finished torrents**.
- Light, dark and seven coloured themes.

![A torrent's page with its speed graph, with sample data](docs/torrent.png)

## Good to know

- Windows may ask before a setup starts, and before a game WTD installed starts for the first time.
- To uninstall a game WTD installed without a setup, delete its folder and shortcuts. If such a game needs extras like Visual C++ or DirectX, install those yourself; they often come in a folder with the game.
- Archives with a password can't be unpacked. The archives stay after unpacking, so there has to be room for both.
- Other people in a torrent can see your IP address.
- WTD uploads to others while it downloads.
- It doesn't accept incoming connections, so it never asks for a firewall or router change. Sharing reaches fewer people this way.
- Closing the window while something downloads, unpacks or installs hides it beside the clock, and Windows tells you when a download is finished. Otherwise it closes fully. The icon's menu can pause or resume everything, and quit.
- **Delete downloads after installing** deletes for good, not to the Recycle Bin. After a game's own setup it asks first, and it skips it if WTD put the game among the downloaded files.
- Files you leave out of a torrent can still show up in its folder, empty.

If you move or delete `wtd.exe` after making it the default, press **Make default** again from the new one.

Settings and the torrent list are in `%LOCALAPPDATA%\WTD`.

## Building

Needs [Rust](https://rustup.rs) and [Node.js](https://nodejs.org) on Windows.

```powershell
git clone https://github.com/RealDawginc/Windows-Torrent-Downloader
cd Windows-Torrent-Downloader
npm install
npm run quick
```

The result is `src-tauri/target/quick/wtd.exe`. `npx tauri build` makes the smaller release version, with an installer in `src-tauri/target/release/bundle/nsis`.

Tests: `cargo test` in `src-tauri`, and `npm test`. For something to download while trying the app, `cargo test serve -- --ignored --nocapture` prints a magnet link that works on the same PC for 5 minutes.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Torrents are handled by [librqbit](https://github.com/ikatson/rqbit) (Apache 2.0), RAR files by [rars](https://github.com/bitplane/rars) (Apache 2.0). Built with [Tauri](https://tauri.app).

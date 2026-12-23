//! Unpacking what a torrent brought (ZIP, 7Z and RAR, in one piece or split), and getting the game in it installed.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use anyhow::{Context, bail, ensure};
use rars::{Archive, ArchiveReadOptions, ArchiveReader, ExtractDirOptions, ReadCancellation, extract_volumes_to_dir};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR};

/// One unpacking under way.
pub struct Job {
    pub cancel: ReadCancellation,
    /// Where files go until all of them are there.
    staging: PathBuf,
    target: PathBuf,
    /// How much will be written.
    total: AtomicU64,
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// An archive's name without its endings (`Game.part01.rar`, `Game.7z.001` and `Game.zip` are all `Game`),
/// or None when this isn't an archive or not its first part.
fn archive_stem(path: &Path) -> Option<String> {
    let whole = path.file_name()?.to_str()?;
    let name = whole.to_ascii_lowercase();
    let stem = if let Some(s) = name.strip_suffix(".rar") {
        match s.rsplit_once(".part") {
            Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (n.parse() == Ok(1)).then_some(s)?,
            _ => s,
        }
    } else {
        [".zip", ".7z", ".zip.001", ".7z.001"].iter().find_map(|end| name.strip_suffix(end))?
    };
    Some(whole[..stem.len()].to_string())
}

/// The archives among `files`, first parts only.
pub fn archives(files: &[PathBuf]) -> Vec<PathBuf> {
    files.iter().filter(|f| archive_stem(f).is_some()).cloned().collect()
}

/// Where a torrent's archives are unpacked to: in its own folder if it has one, else beside the archive.
pub fn target(folder: &Path, files: &[PathBuf]) -> PathBuf {
    match files {
        [one] => folder.join(format!("{} (unpacked)", archive_stem(one).unwrap_or_else(|| name_of(one)))),
        _ => folder.join("Unpacked"),
    }
}

impl Job {
    pub fn new(target: PathBuf) -> Job {
        let mut staging = target.clone().into_os_string();
        staging.push(".unfinished");
        Job { cancel: ReadCancellation::new(), staging: staging.into(), target, total: AtomicU64::new(0) }
    }

    /// shortcut: adds up the files each time, count bytes as they're written if that gets slow with very many files.
    pub fn percent(&self) -> u8 {
        (size_of(&self.staging) * 100).checked_div(self.total.load(Relaxed)).unwrap_or(0).min(99) as u8
    }

    /// Unpacks all of `archives`. The target only appears once everything is in it.
    pub fn run(&self, archives: &[PathBuf]) -> anyhow::Result<()> {
        ensure!(!self.target.exists(), "{} is already there", self.target.display());
        let clear = || if self.staging.exists() { fs::remove_dir_all(&self.staging) } else { Ok(()) };
        clear().context("couldn't clear an earlier try")?; // WTD was closed in the middle of it
        let result = archives.iter().try_for_each(|a| {
            let stem = archive_stem(a).context("not an archive")?;
            let into = if archives.len() == 1 { self.staging.clone() } else { self.staging.join(stem) };
            ensure!(archives.len() == 1 || !into.exists(), "two archives have the same name");
            fs::create_dir_all(&into)?;
            self.unpack(a, &into).with_context(|| format!("couldn't unpack {}", a.file_name().unwrap_or_default().to_string_lossy()))
        });
        let result = result.and_then(|()| self.publish().context("couldn't finish the unpacked folder"));
        if result.is_err() {
            let _ = clear(); // tried again next time
        }
        if self.cancel.is_cancelled() && result.is_err() {
            bail!("Unpacking was stopped");
        }
        result
    }

    /// A virus scanner may still be holding a new file, so this is tried for a while.
    fn publish(&self) -> io::Result<()> {
        for _ in 0..20 {
            if fs::rename(&self.staging, &self.target).is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        fs::rename(&self.staging, &self.target)
    }

    fn unpack(&self, archive: &Path, into: &Path) -> anyhow::Result<()> {
        let name = name_of(archive);
        if name.ends_with(".rar") {
            let mut parts: Vec<Archive> = vec![ArchiveReader::read_path(archive)?];
            while parts.last().and_then(|p| p.has_next_volume()) == Some(true) {
                let next = parts[0].volume_path(archive, parts.len()).context("can't tell what the next part is called")?;
                ensure!(next.exists(), "{} is missing", next.file_name().unwrap_or_default().to_string_lossy());
                parts.push(ArchiveReader::read_path(next)?);
            }
            let size = parts.iter().flat_map(|p| p.members()).filter(|m| !m.meta.is_split_before).map(|m| m.meta.unpacked_size).sum();
            self.expect(size, into)?;
            let options = ExtractDirOptions::new().with_read_options(ArchiveReadOptions::new().with_cancellation(&self.cancel));
            extract_volumes_to_dir(&parts, into, &options)?;
            return Ok(());
        }
        let source = Parts::open(archive, &self.cancel)?;
        if name.contains(".zip") {
            let mut zip = zip::ZipArchive::new(io::BufReader::new(source))?;
            self.expect(zip.decompressed_size().unwrap_or(0).min(u64::MAX as u128) as u64, into)?;
            zip.extract(into)?;
        } else {
            let mut source = io::BufReader::new(source);
            let toc = sevenz_rust2::Archive::read(&mut source, &sevenz_rust2::Password::empty())?;
            self.expect(toc.files.iter().map(|f| f.size()).sum(), into)?;
            source.seek(SeekFrom::Start(0))?;
            sevenz_rust2::decompress(source, into)?;
        }
        Ok(())
    }

    /// Notes how much is coming, and refuses it when the disk is too full.
    fn expect(&self, size: u64, into: &Path) -> anyhow::Result<()> {
        self.total.fetch_add(size, Relaxed);
        ensure!(fs4::available_space(into)? > size, "there isn't enough free space on this disk");
        Ok(())
    }
}

/// A file, or its parts (`.001`, `.002`...) read as one. Reading fails once cancelled.
struct Parts<'a> {
    files: Vec<(File, u64)>,
    at: u64,
    cancel: &'a ReadCancellation,
}

impl Parts<'_> {
    fn open<'a>(first: &Path, cancel: &'a ReadCancellation) -> io::Result<Parts<'a>> {
        let mut files = Vec::new();
        let mut add = |p: &Path| File::open(p).and_then(|f| f.metadata().map(|m| m.len()).map(|len| files.push((f, len))));
        add(first)?;
        if first.extension().is_some_and(|e| e == "001") {
            for n in 2.. {
                let next = first.with_extension(format!("{n:03}"));
                if !next.exists() {
                    break;
                }
                add(&next)?;
            }
        }
        Ok(Parts { files, at: 0, cancel })
    }
}

impl Read for Parts<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other("stopped"));
        }
        let mut start = 0;
        for (file, len) in &mut self.files {
            if self.at < start + *len {
                let within = self.at - start;
                let most = buf.len().min((*len - within) as usize);
                file.seek(SeekFrom::Start(within))?;
                let n = file.read(&mut buf[..most])?;
                self.at += n as u64;
                return Ok(n);
            }
            start += *len;
        }
        Ok(0)
    }
}

impl Seek for Parts<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let end = self.files.iter().map(|f| f.1).sum();
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => u64::checked_add_signed(end, n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// Every file under `dir`, nearest first. Links aren't followed.
pub fn files_in(dir: &Path) -> Vec<PathBuf> {
    let (mut found, mut dirs) = (Vec::new(), std::collections::VecDeque::from([dir.to_path_buf()]));
    while let Some(dir) = dirs.pop_front() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => dirs.push_back(entry.path()),
                Ok(t) if t.is_file() => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}

pub fn size_of(dir: &Path) -> u64 {
    files_in(dir).iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()
}

/// Whether a program only helps a game along. Many games bring some, often in folders of their own.
fn is_helper(path: &Path) -> bool {
    const HELPERS: [&str; 9] = ["unins", "redist", "vc_", "dxsetup", "directx", "dotnet", "ndp", "oalinst", "physx"];
    let helper = |s: &str| HELPERS.iter().any(|h| s.contains(h));
    helper(&name_of(path)) || path.parent().is_some_and(|p| helper(&name_of(p)))
}

/// The program that starts the game among `files`: the outermost one, and of those the biggest.
pub fn find_game(files: &[PathBuf]) -> Option<PathBuf> {
    let starts = |f: &Path| {
        let name = name_of(f);
        name.ends_with(".exe") && !is_helper(f) && !["crash", "report", "config", "setup", "install"].iter().any(|w| name.contains(w))
    };
    let programs = files.iter().filter(|f| starts(f)).filter_map(|f| Some((f, fs::metadata(f).ok()?.len())));
    programs.min_by_key(|(f, size)| (f.components().count(), std::cmp::Reverse(*size))).map(|(f, _)| f.clone())
}

/// How likely a file is the setup; lower is likelier. None when it isn't one.
fn setup_rank(path: &Path) -> Option<u8> {
    let name = name_of(path);
    let (stem, ending) = name.rsplit_once('.')?;
    if is_helper(path) {
        return None;
    }
    match ending {
        "exe" if stem == "setup" || stem == "install" || stem == "installer" => Some(0),
        "exe" if stem.contains("setup") || stem.contains("install") => Some(1),
        "msi" => Some(2),
        "exe" if stem == "autorun" => Some(3),
        "iso" => Some(4),
        _ => None,
    }
}

/// The setup among `files`, or in the `unpacked` folder. May be a disc image.
pub fn find_setup(files: &[PathBuf], unpacked: &Path) -> Option<PathBuf> {
    let mut all: Vec<PathBuf> = files.iter().filter(|f| f.exists()).cloned().collect();
    all.sort_by_key(|f| f.components().count());
    all.extend(files_in(unpacked));
    all.into_iter().filter_map(|f| Some((setup_rank(&f)?, f))).min_by_key(|(rank, _)| *rank).map(|(_, f)| f)
}

/// Opens a setup in its own window, and returns once that's closed. True when the setup says it's done,
/// None when there was no setup in the disc image, so that its folder was opened.
pub fn run_setup(setup: &Path) -> anyhow::Result<Option<bool>> {
    const RESTART_NEEDED: [u32; 2] = [1641, 3010];
    Ok(launch(&ready(setup)?)?.map(|code| code == 0 || RESTART_NEEDED.contains(&code)))
}

/// Where `place` keeps a game until all of it is there.
pub fn unfinished(into: &Path) -> PathBuf {
    let mut name = into.as_os_str().to_owned();
    name.push(".unfinished");
    name.into()
}

/// Does what a setup would for a game that has none: puts `files` in `into`, leaving out the folders they
/// all share. `unpacked` is the folder they're in if WTD made it, so that they can be moved instead of
/// copied. Gives the game's program at its new place.
pub fn place(files: &[PathBuf], game: &Path, unpacked: Option<&Path>, into: &Path) -> anyhow::Result<PathBuf> {
    ensure!(into.is_absolute(), "Choose a full folder path, like C:\\Games\\Name");
    let mut root = files.first().and_then(|f| f.parent()).context("there are no files")?;
    while !files.iter().all(|f| f.starts_with(root)) {
        root = root.parent().context("the files are on different drives")?;
    }
    if into.exists() {
        fs::remove_dir(into).with_context(|| format!("There's already something in {}", into.display()))?; // only works on an empty one
    }
    fs::create_dir_all(into.parent().context("Choose a folder, not a whole drive")?)?;
    let at = into.join(game.strip_prefix(root)?);
    // Instant on the same drive. On another one Windows refuses, and they're copied.
    if let Some(unpacked) = unpacked
        && fs::rename(root, into).is_ok()
    {
        if unpacked.exists() && files_in(unpacked).is_empty() {
            let _ = fs::remove_dir_all(unpacked); // the empty folders around the game
        }
        return Ok(at);
    }
    let staging = unfinished(into);
    let clear = || if staging.exists() { fs::remove_dir_all(&staging) } else { Ok(()) };
    clear()?;
    let needed: u64 = files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum();
    ensure!(free_space(into).is_none_or(|free| free > needed), "There isn't enough room on the drive of {}", into.display());
    let copied = copy_all(files, root, &staging).and_then(|()| Ok(fs::rename(&staging, into)?));
    if copied.is_err() {
        let _ = clear();
    }
    copied.context("couldn't copy the game")?;
    if let Some(unpacked) = unpacked.filter(|u| apart(into, &[], u)) {
        let _ = fs::remove_dir_all(unpacked); // the game is in place, this only takes up room
    }
    Ok(at)
}

/// Copies a few files at a time, which is a lot faster for games made of many small ones.
fn copy_all(files: &[PathBuf], root: &Path, to: &Path) -> anyhow::Result<()> {
    let next = AtomicUsize::new(0);
    let work = || -> anyhow::Result<()> {
        while let Some(file) = files.get(next.fetch_add(1, Relaxed)) {
            let target = to.join(file.strip_prefix(root)?);
            fs::create_dir_all(target.parent().unwrap_or(to))?;
            if let Err(e) = fs::copy(file, &target) {
                next.store(files.len(), Relaxed); // the others needn't go on
                return Err(e).with_context(|| file.display().to_string());
            }
        }
        Ok(())
    };
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..4).map(|_| s.spawn(work)).collect();
        workers.into_iter().map(|w| w.join().unwrap_or_else(|_| bail!("copying broke off"))).collect()
    })
}

/// Puts a shortcut to a game in the Start menu and on the desktop.
pub fn add_shortcuts(name: &str, game: &Path) -> anyhow::Result<()> {
    for id in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        let folder = unsafe {
            let found = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
            let folder = found.to_string();
            CoTaskMemFree(Some(found.as_ptr().cast()));
            PathBuf::from(folder?)
        };
        shortcut(&folder.join(format!("{name}.lnk")), game)?;
    }
    Ok(())
}

fn shortcut(at: &Path, game: &Path) -> anyhow::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // may have been done on this thread before
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(game))?;
        link.SetWorkingDirectory(&HSTRING::from(game.parent().unwrap_or(game)))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)?;
    }
    Ok(())
}

/// Marks a program as downloaded, so Windows checks it like anything else from the internet.
pub fn mark(program: &Path) -> io::Result<()> {
    let mut mark = program.as_os_str().to_owned();
    mark.push(":Zone.Identifier");
    fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\n").or_else(|e| if program.exists() { Ok(()) } else { Err(e) }) // USB sticks can't be marked
}

/// Takes a disc image out of its drive, if it's in one.
pub fn eject(iso: &Path) {
    if name_of(iso).ends_with(".iso") {
        let _ = on_disc(iso, "[void](Dismount-DiskImage -ImagePath $p)");
    }
}

/// The program to start for a setup. A disc image is put in a drive first.
fn ready(setup: &Path) -> anyhow::Result<PathBuf> {
    mark(setup)?;
    if !name_of(setup).ends_with(".iso") {
        return Ok(setup.into());
    }
    let drive = mount(setup)?;
    Ok(find_setup(&[], &drive).filter(|s| !name_of(s).ends_with(".iso")).unwrap_or(drive))
}

fn mount(iso: &Path) -> anyhow::Result<PathBuf> {
    let letter = on_disc(iso, "if (-not (Get-DiskImage -ImagePath $p).Attached) { [void](Mount-DiskImage -ImagePath $p) }; (Get-DiskImage -ImagePath $p | Get-Volume).DriveLetter")?;
    ensure!(letter.len() == 1, "Windows couldn't open the disc image {}", iso.display());
    Ok(PathBuf::from(format!(r"{letter}:\")))
}

/// Runs a bit of PowerShell on a disc image, which it finds in `$p`. Gives what it printed.
fn on_disc(iso: &Path, script: &str) -> io::Result<String> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("$ErrorActionPreference='Stop'; $p=$env:WTD_ISO; {script}")])
        .env("WTD_ISO", iso)
        .creation_flags(NO_WINDOW)
        .output()?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether deleting `files` and the `unpacked` folder leaves a game installed in `into` whole.
pub fn apart(into: &Path, files: &[PathBuf], unpacked: &Path) -> bool {
    // Spelled out in full by Windows, so letter case, links and short names don't matter.
    let Ok(into) = into.canonicalize() else { return false };
    let real = |p: &Path| p.canonicalize().ok();
    !files.iter().filter_map(|f| real(f)).any(|f| f.starts_with(&into)) && !real(unpacked).is_some_and(|u| u.starts_with(&into) || into.starts_with(&u))
}

/// Room left on the drive a folder is on, or will be on.
pub fn free_space(folder: &Path) -> Option<u64> {
    folder.ancestors().find_map(|p| fs4::available_space(p).ok())
}

/// Starts a program the way Explorer does, with Windows' own questions. Returns its exit code once it has
/// ended, or None when no program was started.
fn launch(path: &Path) -> anyhow::Result<Option<u32>> {
    let (file, folder) = (HSTRING::from(path), HSTRING::from(path.parent().unwrap_or(path)));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of_val(&SHELLEXECUTEINFOW::default()) as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        ensure!(e.code() != ERROR_CANCELLED.to_hresult(), "Windows didn't start the setup, because it was cancelled");
        return Err(e).with_context(|| format!("Windows couldn't start {}", path.display()));
    }
    if info.hProcess.is_invalid() {
        return Ok(None); // a folder, say
    }
    let mut code = 0;
    unsafe {
        let ended = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 && GetExitCodeProcess(info.hProcess, &mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        ensure!(ended, "WTD lost track of the setup");
    }
    Ok(Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn put(path: PathBuf, bytes: &[u8]) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn noise(n: usize) -> Vec<u8> {
        (0..n as u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect()
    }

    #[test]
    fn first_parts_and_names() {
        let stem = |n: &str| archive_stem(Path::new(n));
        for n in ["Игра.part1.rar", "Игра.part01.RAR", "Игра.rar", "Игра.zip", "Игра.7z", "Игра.7z.001"] {
            assert_eq!(stem(n).as_deref(), Some("Игра"), "{n}");
        }
        for n in ["a.part2.rar", "a.part10.rar", "a.r00", "a.7z.002", "a.iso", "a.mkv", "rar"] {
            assert_eq!(stem(n), None, "{n}");
        }
        assert_eq!(stem("a.partial.rar").as_deref(), Some("a.partial"));
        assert_eq!(target(Path::new("D:/x"), &["D:/x/G.zip".into()]), Path::new("D:/x/G (unpacked)"));
        assert_eq!(target(Path::new("D:/x"), &["a".into(), "b".into()]), Path::new("D:/x/Unpacked"));
    }

    #[test]
    fn unpacks_every_kind() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let data = noise(300_000);
        let inside = "Игра データ/setup.exe";

        let mut zip = zip::ZipWriter::new(File::create(d.join("Z.zip")).unwrap());
        zip.start_file(inside, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
        zip.finish().unwrap();
        // Split in three, as 7-Zip does it.
        put(d.join("in").join(inside), &data);
        sevenz_rust2::compress_to_path(d.join("in"), d.join("S.7z")).unwrap();
        let whole = fs::read(d.join("S.7z")).unwrap();
        for (i, part) in whole.chunks(whole.len() / 3 + 1).enumerate() {
            put(d.join(format!("S.7z.{:03}", i + 1)), part);
        }
        for (format, name) in [(rars::ArchiveVersion::Rar50, "R5"), (rars::ArchiveVersion::Rar29, "R4")] {
            let mut rar = rars::Builder::new(format).store(true).volume_size(Some(100_000));
            rar.add_bytes(b"game/setup.exe".to_vec(), data.clone(), None, None).unwrap();
            let parts = rar.build_volumes(None).unwrap();
            assert!(parts.len() > 2);
            for (i, part) in parts.iter().enumerate() {
                let old = if i == 0 { "R4.rar".into() } else { format!("R4.r{:02}", i - 1) };
                put(d.join(if name == "R4" { old } else { format!("R5.part{}.rar", i + 1) }), part);
            }
        }
        for (first, inside) in [("Z.zip", inside), ("S.7z", inside), ("S.7z.001", inside), ("R5.part1.rar", "game/setup.exe"), ("R4.rar", "game/setup.exe")] {
            let out = d.join(format!("out {first}"));
            let job = Job::new(out.clone());
            job.run(&[d.join(first)]).unwrap();
            assert!(fs::read(out.join(inside)).unwrap() == data, "{first}");
            assert_eq!(job.total.load(Relaxed), 300_000, "{first}");
            assert_eq!(find_setup(&[], &out), Some(out.join(Path::new(inside).components().collect::<PathBuf>())));
            assert!(Job::new(out).run(&[d.join(first)]).is_err(), "never over an existing folder");
        }
        let both = d.join("both");
        Job::new(both.clone()).run(&[d.join("Z.zip"), d.join("R5.part1.rar")]).unwrap();
        assert!(both.join("Z").join(inside).exists() && both.join("R5/game/setup.exe").exists());

        // A missing part, a broken archive and a stopped one all leave nothing behind.
        fs::remove_file(d.join("R5.part2.rar")).unwrap();
        put(d.join("B.zip"), b"nonsense");
        for (name, stop) in [("R5.part1.rar", false), ("B.zip", false), ("Z.zip", true), ("R4.rar", true)] {
            let job = Job::new(d.join("bad"));
            if stop {
                job.cancel.cancel();
            }
            let e = format!("{:#}", job.run(&[d.join(name)]).unwrap_err());
            assert!(e.contains(if stop { "stopped" } else { "couldn't unpack" }), "{e}");
            assert!(!job.staging.exists() && !job.target.exists(), "{name}");
        }
    }

    #[test]
    fn unsafe_zip_stays_inside() {
        let dir = tempfile::tempdir().unwrap();
        let mut zip = zip::ZipWriter::new(File::create(dir.path().join("e.zip")).unwrap());
        zip.start_file("../../evil.exe", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        let _ = Job::new(dir.path().join("sub").join("out")).run(&[dir.path().join("e.zip")]);
        assert!(!dir.path().join("evil.exe").exists() && !dir.path().parent().unwrap().join("evil.exe").exists());
    }

    #[test]
    fn picks_the_right_setup() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let none = d.join("none");
        for f in ["_Redist/setup.exe", "unins000.exe", "vcredist_x64.exe", "game.exe", "readme.txt"] {
            put(d.join("a").join(f), b"");
        }
        assert_eq!(find_setup(&[], &d.join("a")), None);
        put(d.join("a/disc.iso"), b"");
        assert_eq!(find_setup(&[], &d.join("a")), Some(d.join("a").join("disc.iso")));
        put(d.join("a/deep/setup.exe"), b"");
        put(d.join("a/setup_game_1.2.exe"), b"");
        assert_eq!(find_setup(&[], &d.join("a")), Some(d.join("a").join("deep").join("setup.exe")));
        let listed = put(d.join("b").join("Setup.exe"), b"");
        assert_eq!(find_setup(&[d.join("gone").join("setup.exe"), listed.clone()], &none), Some(listed));
    }

    #[test]
    fn never_deletes_the_installed_game() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let archive = put(d.join("dl/game.rar"), b"");
        let unpacked = d.join("dl/Unpacked");
        put(unpacked.join("setup.exe"), b"");
        put(unpacked.join("Game/game.exe"), b"");
        put(d.join("dl/Game/game.exe"), b"");
        put(d.join("Games/x.exe"), b"");
        let files = [archive, d.join("gone.rar")];
        for ok in ["Games", "dl/Game"] {
            assert!(apart(&d.join(ok), &files, &unpacked), "{ok}");
        }
        for bad in ["dl", "DL", "dl/Unpacked", "dl/unpacked/GAME", "dl/Game/..", ".", "missing"] {
            assert!(!apart(&d.join(bad), &files, &unpacked), "{bad}");
        }
        assert!(free_space(&d.join("not/there/yet")).unwrap() > 0);
    }

    #[test]
    fn installs_a_game_without_a_setup() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let make = |root: &Path| {
            put(root.join("Game v1/data/deep/tool.exe"), &[0; 90]);
            put(root.join("Game v1/data/levels.bin"), &noise(300_000));
            put(root.join("Game v1/_Redist/vcredist.exe"), &[0; 90]);
            put(root.join("Game v1/UnityCrashHandler64.exe"), &[0; 90]);
            put(root.join("Game v1/small.exe"), b"1");
            put(root.join("Game v1/Game.exe"), b"12");
            files_in(root)
        };
        let whole = |into: &Path| files_in(into).len() == 6 && size_of(into) == 300_273;

        // Downloaded files are copied, and stay.
        let files = make(&d.join("dl"));
        let game = find_game(&files).unwrap();
        assert!(game.ends_with("Game.exe"));
        let into = d.join("Games").join("One");
        fs::create_dir_all(&into).unwrap(); // an empty folder is fine
        assert_eq!(place(&files, &game, None, &into).unwrap(), into.join("Game.exe"));
        assert!(whole(&into) && whole(&d.join("dl")) && !unfinished(&into).exists());
        // Never over something else, and nothing is left when it goes wrong.
        assert!(place(&files, &game, None, &into).unwrap_err().to_string().contains("already something"));
        let mut gone = files.clone();
        gone.push(d.join("dl/Game v1/gone.bin"));
        let two = d.join("Games").join("Two");
        assert!(place(&gone, &game, None, &two).is_err() && !two.exists() && !unfinished(&two).exists());
        assert!(place(&files, &game, None, Path::new("Games")).is_err());

        // Unpacked ones are moved.
        let unpacked = d.join("Unpacked");
        let files = make(&unpacked);
        let game = find_game(&files).unwrap();
        assert_eq!(place(&files, &game, Some(&unpacked), &two).unwrap(), two.join("Game.exe"));
        assert!(whole(&two) && !unpacked.exists());

        assert_eq!(find_game(&[put(d.join("film.mkv"), b""), put(d.join("setup.exe"), b"")]), None);
        let link = d.join("Spël [1].lnk");
        shortcut(&link, &two.join("Game.exe")).unwrap();
        assert!(fs::metadata(link).unwrap().len() > 100);
    }

    #[test]
    fn tells_how_a_setup_ended() {
        let dir = tempfile::tempdir().unwrap();
        for code in [0, 2] {
            let setup = put(dir.path().join(format!("{code}.cmd")), format!("@exit {code}").as_bytes());
            assert_eq!(launch(&setup).unwrap(), Some(code));
        }
    }
}

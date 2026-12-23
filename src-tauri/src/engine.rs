//! Torrents: everything WTD asks of librqbit.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::storage::StorageFactoryExt;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState,
};
use serde::Serialize;

use crate::unpack::{self, Job};
use crate::settings::{self, Settings, bytes_per_sec};
use crate::storage::Storages;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Checking,
    Downloading,
    Sharing,
    Paused,
    Done,
    Failed,
}

#[derive(Serialize)]
pub struct TorrentView {
    /// The torrent's hash.
    pub id: String,
    /// Goes up with every torrent added.
    pub order: usize,
    pub name: String,
    pub state: State,
    /// The files are being looked over, as after every restart. `bytes_done` counts that until it's over.
    pub checking: bool,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub down_bps: u64,
    pub up_bps: u64,
    pub eta_secs: Option<u64>,
    pub peers: usize,
    pub uploaded: u64,
    pub folder: String,
    pub error: Option<String>,
    /// How far unpacking is, in percent, while it's going on.
    pub unpacking: Option<u8>,
    /// How much of the game WTD has copied while installing it; 0 while a setup is open.
    pub installing: Option<u64>,
}

/// What can be done with a finished torrent.
#[derive(Serialize)]
pub struct Extras {
    /// The setup's file name.
    pub setup: Option<String>,
    pub can_unpack: bool,
    /// There's no setup, but a game that's ready to be put in place.
    pub has_game: bool,
    /// Where games go unless another folder is picked.
    pub games_folder: String,
}

/// How installing went.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Installed {
    /// WTD put the game in place, as it has no setup.
    Installed,
    /// And the torrent was deleted with its files, as set.
    CleanedUp,
    /// The game's own setup has closed, and says it's done.
    SetupDone,
    /// It has closed without that.
    SetupClosed,
    /// It's only unpacked: there was no game in it.
    NoGame,
    Stopped,
}

#[derive(Serialize)]
pub struct FileView {
    pub index: usize,
    pub name: String,
    pub size: u64,
    pub done: u64,
    pub selected: bool,
}

#[derive(Serialize)]
pub struct Preview {
    pub id: String,
    pub name: String,
    pub files: Vec<FileView>,
}

pub struct Engine {
    /// None once stopped.
    session: Mutex<Option<Arc<Session>>>,
    storages: Storages,
    /// Held while a finished torrent's files are closed or reopened.
    letting_go: tokio::sync::Mutex<()>,
    /// The folder librqbit was started with; it names a torrent's own folder inside this one.
    base: PathBuf,
    /// Torrents looked at but not added yet, by hash.
    previews: Mutex<HashMap<String, ListOnlyResponse>>,
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    /// Every torrent's state when `notes` last looked.
    seen: Mutex<HashMap<String, State>>,
    /// Unpackings under way, by torrent.
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    /// Torrents being installed, and where WTD copies the game to if it does that itself.
    installs: Mutex<HashMap<String, Option<PathBuf>>>,
    /// What was unpacked or installed since `notes` last looked, as title and text.
    finished: Mutex<Vec<(&'static str, String)>>,
}

fn state_of(state: TorrentStatsState, finished: bool) -> State {
    match state {
        TorrentStatsState::Initializing { paused: true } => State::Paused,
        TorrentStatsState::Initializing { paused: false } => State::Checking,
        TorrentStatsState::Live if finished => State::Sharing,
        TorrentStatsState::Live => State::Downloading,
        TorrentStatsState::Paused if finished => State::Done,
        TorrentStatsState::Paused => State::Paused,
        TorrentStatsState::Error => State::Failed,
    }
}

fn view(t: &ManagedTorrent) -> TorrentView {
    let s = t.stats();
    let live = s.live.as_ref();
    let down_bps = live.map_or(0, |l| l.download_speed.as_bytes());
    let checking = matches!(s.state, TorrentStatsState::Initializing { .. });
    let state = state_of(s.state, s.finished);
    TorrentView {
        id: t.info_hash().as_string(),
        order: t.id(),
        name: t.name().unwrap_or_else(|| "Unnamed torrent".into()),
        state,
        checking,
        bytes_done: s.progress_bytes,
        bytes_total: s.total_bytes,
        down_bps: if state == State::Downloading { down_bps } else { 0 },
        up_bps: live.map_or(0, |l| l.upload_speed.as_bytes()),
        eta_secs: (state == State::Downloading).then(|| s.total_bytes.saturating_sub(s.progress_bytes).checked_div(down_bps)).flatten(),
        peers: live.map_or(0, |l| l.snapshot.peer_stats.live as usize),
        uploaded: s.uploaded_bytes,
        folder: t.output_folder().display().to_string(),
        // Everything after this heading is for programmers.
        error: s.error.map(|e| e.split("Stack backtrace").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")),
        unpacking: None,
        installing: None,
    }
}

/// Whether a path from a torrent stays inside the folder it's put in. librqbit refuses `..`, but on
/// Windows a name like `C:x` replaces the folder, and `a:b` writes a hidden stream.
fn stays_inside(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(':')))
}

/// What to say about a torrent that went from `before` to `now`.
fn note_for(before: Option<State>, now: State) -> Option<&'static str> {
    match (before?, now) {
        (State::Downloading, State::Sharing | State::Done) => Some("Download finished"),
        (before, State::Failed) if before != State::Failed => Some("Download failed"),
        _ => None,
    }
}

impl Engine {
    pub async fn start(data: PathBuf, downloads: PathBuf) -> anyhow::Result<Engine> {
        Self::start_with(data, downloads, true).await
    }

    async fn start_with(data: PathBuf, downloads: PathBuf, online: bool) -> anyhow::Result<Engine> {
        std::fs::create_dir_all(&data).with_context(|| format!("couldn't create {}", data.display()))?;
        let settings_file = data.join("settings.json");
        let settings = settings::load(&settings_file, &downloads);
        let base = settings.download_folder.clone();
        // shortcut: no incoming connections (no firewall prompt, no router changes), so sharing reaches
        // fewer people; set `listen` if that matters.
        let storages = Storages::default();
        let options = SessionOptions {
            default_storage_factory: Some(storages.clone().boxed()),
            dht: online.then(|| DhtSessionConfig {
                persistence: Some(DhtPersistenceConfig { config_filename: Some(data.join("dht.json")), ..Default::default() }),
                ..Default::default()
            }),
            disable_local_service_discovery: !online,
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(data.join("torrents")) }),
            ratelimits: LimitsConfig { download_bps: bytes_per_sec(settings.download_limit_kbps), upload_bps: bytes_per_sec(settings.upload_limit_kbps) },
            ..Default::default()
        };
        let session = Session::new_with_opts(base.clone(), options).await?;
        Ok(Engine { session: Mutex::new(Some(session)), storages, letting_go: Default::default(), base, previews: Default::default(), settings: Mutex::new(settings), settings_file, seen: Default::default(), jobs: Default::default(), installs: Default::default(), finished: Default::default() })
    }

    fn session(&self) -> anyhow::Result<Arc<Session>> {
        self.session.lock().unwrap().clone().context("WTD is closing")
    }

    pub async fn stop(&self) {
        for job in self.jobs.lock().unwrap().values() {
            job.cancel.cancel();
        }
        let Some(session) = self.session.lock().unwrap().take() else { return };
        session.stop().await;
        // librqbit notes its progress every 16 MB, and the rest only when a torrent is let go of. Without
        // this, that much is downloaded again after every restart.
        let torrents: Vec<_> = session.with_torrents(|all| all.map(|(_, t)| Arc::downgrade(t)).collect());
        drop(session);
        for _ in 0..40 {
            if torrents.iter().all(|t| t.strong_count() == 0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await; // written in the background
        for _ in 0..100 {
            if self.jobs.lock().unwrap().is_empty() {
                break; // each has cleaned up after itself
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn set_settings(&self, new: Settings) -> anyhow::Result<()> {
        let mut now = self.settings.lock().unwrap();
        settings::save(&self.settings_file, &new).context("couldn't save the settings")?;
        let session = self.session()?;
        session.ratelimits.set_download_bps(bytes_per_sec(new.download_limit_kbps));
        session.ratelimits.set_upload_bps(bytes_per_sec(new.upload_limit_kbps));
        *now = new;
        Ok(())
    }

    fn torrents(&self) -> Vec<Arc<ManagedTorrent>> {
        self.session().map(|s| s.with_torrents(|all| all.map(|(_, t)| t.clone()).collect())).unwrap_or_default()
    }

    fn get(&self, id: &str) -> anyhow::Result<Arc<ManagedTorrent>> {
        self.session()?.get(TorrentIdOrHash::parse(id)?).context("that torrent isn't in WTD any more")
    }

    pub fn list(&self) -> Vec<TorrentView> {
        let mut all: Vec<_> = self.torrents().iter().map(|t| view(t)).collect();
        for t in &mut all {
            let job = self.jobs.lock().unwrap().get(&t.id).cloned();
            t.unpacking = job.map(|j| j.percent());
            let install = self.installs.lock().unwrap().get(&t.id).cloned();
            t.installing = install.map(|to| to.map_or(0, |to| unpack::size_of(&to)));
        }
        all.sort_by_key(|t| std::cmp::Reverse(t.order));
        all
    }

    /// Whether closing WTD would cut something short.
    pub fn is_busy(&self) -> bool {
        !self.jobs.lock().unwrap().is_empty() || !self.installs.lock().unwrap().is_empty() || self.torrents().iter().any(|t| matches!(view(t).state, State::Downloading | State::Checking))
    }

    pub fn files(&self, id: &str) -> anyhow::Result<Vec<FileView>> {
        let t = self.get(id)?;
        let done = t.stats().file_progress;
        let only = t.only_files();
        t.with_metadata(|m| {
            m.file_infos
                .iter()
                .enumerate()
                .filter(|(_, f)| !f.attrs.padding)
                .map(|(index, f)| FileView {
                    index,
                    name: f.relative_filename.display().to_string(),
                    size: f.len,
                    done: done.get(index).copied().unwrap_or(0),
                    selected: only.as_ref().is_none_or(|o| o.contains(&index)),
                })
                .collect()
        })
    }

    /// The file of a single-file torrent, or the torrent's folder.
    pub fn location(&self, id: &str) -> anyhow::Result<PathBuf> {
        let t = self.get(id)?;
        let folder = t.output_folder().to_path_buf();
        let file = t.with_metadata(|m| (m.file_infos.len() == 1).then(|| folder.join(&m.file_infos[0].relative_filename)))?;
        Ok(file.filter(|f| f.exists()).unwrap_or(folder))
    }

    /// Looks up what's in a torrent, from a magnet link, a web address or a `.torrent` file.
    pub async fn preview(&self, source: &str) -> anyhow::Result<Preview> {
        let is_hash = source.len() == 40 && source.bytes().all(|b| b.is_ascii_hexdigit());
        let add = if is_hash || ["magnet:", "http://", "https://"].iter().any(|s| source.starts_with(s)) {
            AddTorrent::from_url(source)
        } else {
            ensure!(source.to_lowercase().ends_with(".torrent"), "That isn't a magnet link or a .torrent file");
            AddTorrent::from_bytes(std::fs::read(source).context("couldn't read that file")?)
        };
        let session = self.session()?;
        let options = AddTorrentOptions { list_only: true, ..Default::default() };
        let found = tokio::time::timeout(Duration::from_secs(120), session.add_torrent(add, Some(options)))
            .await
            .context("Nobody sharing this torrent answered. Try again later.")??;
        let AddTorrentResponse::ListOnly(found) = found else { bail!("unexpected answer from the torrent engine") };

        let id = found.info_hash.as_string();
        ensure!(self.get(&id).is_err(), "That torrent is already in WTD");
        let paths: Vec<PathBuf> = found.info.iter_file_details().map(|f| f.filename.to_pathbuf()).collect();
        ensure!(paths.iter().chain([&self.subfolder(&found)?]).all(|p| stays_inside(p)), "This torrent has unsafe file names, so WTD won't download it");
        let files: Vec<FileView> = found
            .info
            .iter_file_details()
            .enumerate()
            .filter(|(_, f)| !f.attrs().padding)
            .map(|(index, f)| FileView {
                index,
                name: paths[index].display().to_string(),
                size: f.len,
                done: 0,
                selected: found.only_files.as_ref().is_none_or(|o| o.contains(&index)),
            })
            .collect();
        let name = found.info.name().map(|n| n.into_owned()).unwrap_or_else(|| files[0].name.clone());
        self.previews.lock().unwrap().insert(id.clone(), found);
        Ok(Preview { id, name, files })
    }

    /// The folder a torrent with several files gets for itself; empty for a single file.
    fn subfolder(&self, found: &ListOnlyResponse) -> anyhow::Result<PathBuf> {
        Ok(found.output_folder.strip_prefix(&self.base).context("This torrent has an unsafe name, so WTD won't download it")?.to_path_buf())
    }

    /// Starts a torrent that was looked up with `preview`. False, with nothing done, when some of its
    /// files are already there and `overwrite` is off.
    pub async fn add(&self, id: &str, folder: PathBuf, files: Vec<usize>, overwrite: bool) -> anyhow::Result<bool> {
        ensure!(!files.is_empty(), "Choose at least one file");
        ensure!(folder.is_absolute(), "Choose a folder to download to");
        let (bytes, target, exists, peers) = {
            let previews = self.previews.lock().unwrap();
            let found = previews.get(id).context("look the torrent up again")?;
            let sub = self.subfolder(found)?;
            let target = if sub.as_os_str().is_empty() { folder } else { folder.join(sub) };
            let exists = found.info.iter_file_details().any(|f| !f.attrs().padding && target.join(f.filename.to_pathbuf()).exists());
            (found.torrent_bytes.clone(), target, exists, found.seen_peers.clone())
        };
        if exists && !overwrite {
            return Ok(false);
        }
        let options = AddTorrentOptions {
            only_files: Some(files),
            output_folder: Some(target.to_str().context("that folder's name can't be used")?.into()),
            overwrite: true, // asked above
            initial_peers: Some(peers),
            ..Default::default()
        };
        match self.session()?.add_torrent(AddTorrent::from_bytes(bytes), Some(options)).await? {
            AddTorrentResponse::Added(..) => {}
            _ => bail!("That torrent is already in WTD"),
        }
        self.previews.lock().unwrap().remove(id);
        // Small torrents can finish before `notes` first looks.
        self.seen.lock().unwrap().insert(id.into(), State::Downloading);
        Ok(true)
    }

    pub async fn pause(&self, id: &str) -> anyhow::Result<()> {
        self.session()?.pause(&self.get(id)?).await
    }

    pub async fn resume(&self, id: &str) -> anyhow::Result<()> {
        let t = self.get(id)?;
        {
            let _held = self.letting_go.lock().await;
            if view(&t).state == State::Done {
                self.storages.open(&t)?;
            }
            self.session()?.unpause(&t).await?;
        }
        // librqbit forgets this when it's still checking the files of a torrent that was paused.
        t.wait_until_initialized().await?;
        if !t.is_paused() && matches!(t.stats().state, TorrentStatsState::Paused) {
            self.session()?.unpause(&t).await?;
        }
        Ok(())
    }

    /// Stops a finished torrent and closes its files, so that its setup can run. True when it was being shared.
    async fn let_go(&self, id: &str) -> anyhow::Result<bool> {
        let _held = self.letting_go.lock().await;
        let shared = view(&*self.get(id)?).state == State::Sharing;
        if shared {
            self.pause(id).await?;
        }
        if view(&*self.get(id)?).state == State::Done {
            self.storages.close(id)?;
        }
        Ok(shared)
    }

    /// A finished torrent's downloaded files, and where its archives are unpacked to.
    fn finished_files(&self, id: &str) -> anyhow::Result<(Vec<PathBuf>, PathBuf)> {
        let t = self.get(id)?;
        ensure!(matches!(view(&t).state, State::Done | State::Sharing), "That torrent isn't finished yet");
        let files: Vec<_> = self.files(id)?.into_iter().filter(|f| f.selected).map(|f| t.output_folder().join(f.name)).collect();
        let target = unpack::target(t.output_folder(), &files);
        Ok((files, target))
    }

    pub fn extras(&self, id: &str) -> anyhow::Result<Extras> {
        let (files, target) = self.finished_files(id)?;
        let setup = unpack::find_setup(&files, &target);
        // Archives beside a setup are its own data.
        let can_unpack = setup.is_none() && !target.exists() && !unpack::archives(&files).is_empty();
        let has_game = setup.is_none() && (unpack::find_game(&unpack::files_in(&target)).is_some() || unpack::find_game(&files).is_some());
        Ok(Extras { has_game, setup: setup.and_then(|s| Some(s.file_name()?.to_string_lossy().into_owned())), can_unpack, games_folder: format!(r"{}\Games", std::env::var("SystemDrive").unwrap_or("C:".into())) })
    }

    /// Unpacks a finished torrent's archives. Returns once that's done; `started` is called when it's under way.
    /// False when it was stopped.
    pub async fn unpack(&self, id: &str, started: impl Fn()) -> anyhow::Result<bool> {
        let (files, target) = self.finished_files(id)?;
        let archives = unpack::archives(&files);
        ensure!(!archives.is_empty(), "There's nothing to unpack in this torrent");
        let job = Arc::new(Job::new(target));
        {
            let mut jobs = self.jobs.lock().unwrap();
            ensure!(!jobs.contains_key(id), "Already unpacking");
            jobs.insert(id.into(), job.clone());
        }
        started();
        let running = job.clone();
        let result = tokio::task::spawn_blocking(move || running.run(&archives)).await;
        self.jobs.lock().unwrap().remove(id);
        if job.cancel.is_cancelled() {
            return Ok(false); // as asked, so not an error
        }
        result.context("unpacking broke off")??;
        Ok(true)
    }

    pub fn stop_unpacking(&self, id: &str) {
        if let Some(job) = self.jobs.lock().unwrap().get(id) {
            job.cancel.cancel();
        }
    }

    /// Installs a finished torrent, unpacking it first if need be: opens the setup it comes with, or puts
    /// the game in `into` itself when there's none.
    pub async fn install(&self, id: &str, into: PathBuf, started: impl Fn()) -> anyhow::Result<Installed> {
        ensure!(!self.installs.lock().unwrap().contains_key(id), "Already installing");
        let (files, unpacked) = self.finished_files(id)?;
        let extras = self.extras(id)?;
        if extras.can_unpack && !extras.has_game && !self.unpack(id, &started).await? {
            return Ok(Installed::Stopped);
        }
        let setup = unpack::find_setup(&files, &unpacked);
        let inside = unpack::files_in(&unpacked);
        let game = [(&inside, Some(&unpacked)), (&files, None)].into_iter().find_map(|(from, dir)| Some((from.clone(), dir.cloned(), unpack::find_game(from)?)));
        if setup.is_none() && game.is_none() {
            ensure!(unpacked.exists(), "There's nothing to install in this torrent any more");
            return Ok(Installed::NoGame);
        }
        let shared = self.let_go(id).await?;
        {
            let mut installs = self.installs.lock().unwrap();
            ensure!(!installs.contains_key(id), "Already installing");
            installs.insert(id.into(), setup.is_none().then(|| unpack::unfinished(&into)));
        }
        started();
        let to = into.clone();
        let result = tokio::task::spawn_blocking(move || {
            if let Some(setup) = setup {
                return Ok(match unpack::run_setup(&setup)? {
                    Some(true) => Installed::SetupDone,
                    Some(false) => Installed::SetupClosed,
                    None => Installed::Stopped,
                });
            }
            let (files, unpacked, game) = game.context("there's no game")?;
            let game = unpack::place(&files, &game, unpacked.as_deref(), &to)?;
            unpack::mark(&game)?;
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            unpack::add_shortcuts(&name, &game).context("The game is installed, but its shortcuts couldn't be made")?;
            anyhow::Ok(Installed::Installed)
        })
        .await;
        self.installs.lock().unwrap().remove(id);
        let result = result.context("installing broke off")??;
        if result != Installed::Installed {
            return Ok(result); // not shared again: some setups go on in a second program
        }
        self.finished.lock().unwrap().push(("Installed", self.get(id)?.name().unwrap_or_default()));
        if self.settings().clean_up && unpack::apart(&into, &files, &unpacked) {
            self.clean_up(id).await?;
            return Ok(Installed::CleanedUp);
        }
        if shared {
            self.resume(id).await?;
        }
        Ok(Installed::Installed)
    }

    /// Deletes an installed torrent with all its files, unpacked ones too.
    pub async fn clean_up(&self, id: &str) -> anyhow::Result<()> {
        let (files, unpacked) = self.finished_files(id)?;
        if let Some(setup) = unpack::find_setup(&files, &unpacked) {
            unpack::eject(&setup);
        }
        if unpacked.exists() {
            std::fs::remove_dir_all(&unpacked).context("It's installed, but the unpacked files couldn't be deleted")?;
        }
        self.remove(id, true).await.context("It's installed, but the download couldn't be deleted")
    }

    /// Pauses everything that's downloading.
    pub async fn pause_all(&self) {
        for t in self.list().iter().filter(|t| matches!(t.state, State::Downloading | State::Checking)) {
            let _ = self.pause(&t.id).await; // finished or failed meanwhile
        }
    }

    /// Resumes everything that isn't finished.
    pub async fn resume_all(&self) {
        for t in self.list().iter().filter(|t| t.state == State::Paused && !t.checking) {
            let _ = self.resume(&t.id).await;
        }
    }

    pub async fn remove(&self, id: &str, delete_files: bool) -> anyhow::Result<()> {
        ensure!(!self.jobs.lock().unwrap().contains_key(id), "Wait until it's unpacked, or stop that first");
        ensure!(!self.installs.lock().unwrap().contains_key(id), "Wait until it's installed first");
        self.session()?.delete(TorrentIdOrHash::parse(id)?, delete_files).await
    }

    /// Stops finished torrents, unless they're to be shared, and closes the files of stopped ones.
    pub async fn stop_finished(&self) {
        let seed = self.settings().seed;
        for t in self.list() {
            if t.state == State::Done || t.state == State::Sharing && !seed {
                let _ = self.let_go(&t.id).await; // tried again in a second
            }
        }
    }

    /// Notifications for what changed since the last call, as title and text.
    pub fn notes(&self) -> Vec<(&'static str, String)> {
        let now = self.list();
        let mut seen = self.seen.lock().unwrap();
        let finished = std::mem::take(&mut *self.finished.lock().unwrap());
        let mut notes: Vec<_> = now.iter().filter_map(|t| Some((note_for(seen.get(&t.id).copied(), t.state)?, t.name.clone()))).collect();
        notes.extend(finished);
        *seen = now.into_iter().map(|t| (t.id, t.state)).collect();
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::{CreateTorrentOptions, create_torrent};

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        for ok in ["a.txt", r"sub\a.txt", "...", ""] {
            assert!(stays_inside(Path::new(ok)), "{ok}");
        }
        for bad in ["C:evil.exe", r"C:\evil.exe", r"..\evil.exe", r"\evil.exe", r"\\server\share\x", "readme.txt:hidden"] {
            assert!(!stays_inside(Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn notes_only_for_real_changes() {
        assert_eq!(note_for(Some(State::Downloading), State::Done), Some("Download finished"));
        assert_eq!(note_for(Some(State::Checking), State::Failed), Some("Download failed"));
        assert_eq!(note_for(None, State::Done), None); // WTD just opened
        assert_eq!(note_for(Some(State::Checking), State::Sharing), None);
        assert_eq!(note_for(Some(State::Failed), State::Failed), None);
    }

    async fn until(engine: &Engine, want: State) {
        for _ in 0..100 {
            if engine.list().first().map(|t| t.state) == Some(want) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("wanted {want:?}, got {:?}", engine.list().first().map(|t| t.state));
    }

    /// Opens a file the way Windows does to run it: not while someone may write to it.
    fn can_run(path: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(1).open(path).is_ok()
    }

    /// Offline: add over existing files, finish, stop sharing, restart, remove.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_torrents_life() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("downloads");
        let content = downloads.join("album");
        std::fs::create_dir_all(&content).unwrap();
        std::fs::write(content.join("one.txt"), vec![1u8; 40_000]).unwrap();
        std::fs::write(content.join("two.txt"), vec![2u8; 40_000]).unwrap();
        let made = create_torrent(&content, CreateTorrentOptions::default(), &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
        let file = dir.path().join("album.torrent");
        std::fs::write(&file, made.as_bytes().unwrap()).unwrap();

        let data = dir.path().join("data");
        let engine = Engine::start_with(data.clone(), downloads.clone(), false).await.unwrap();
        assert!(engine.preview("nonsense").await.is_err());
        let p = engine.preview(file.to_str().unwrap()).await.unwrap();
        assert_eq!((p.name.as_str(), p.files.len()), ("album", 2));
        assert!(engine.add(&p.id, downloads.clone(), vec![], false).await.is_err());
        assert!(!engine.add(&p.id, downloads.clone(), vec![0, 1], false).await.unwrap(), "the files are already there");
        assert!(engine.list().is_empty());
        assert!(engine.add(&p.id, downloads.clone(), vec![0, 1], true).await.unwrap());
        until(&engine, State::Sharing).await;
        engine.stop_finished().await;
        until(&engine, State::Done).await;
        assert!(can_run(&content.join("one.txt")), "a finished setup can't be started");
        assert_eq!(engine.notes(), [("Download finished", "album".to_string())]);
        assert!(engine.notes().is_empty());
        assert!(engine.preview(file.to_str().unwrap()).await.is_err(), "already added");
        assert_eq!(engine.location(&p.id).unwrap(), content);
        engine.set_settings(Settings { seed: true, ..engine.settings() }).unwrap();
        engine.resume(&p.id).await.unwrap();
        until(&engine, State::Sharing).await;
        assert!(!can_run(&content.join("one.txt")), "open again");
        assert!(engine.let_go(&p.id).await.unwrap() && can_run(&content.join("one.txt")) && can_run(&content.join("two.txt")));
        engine.stop().await;
        drop(engine);

        let engine = Engine::start_with(data.clone(), downloads.clone(), false).await.unwrap();
        until(&engine, State::Done).await;
        engine.stop_finished().await;
        assert!(can_run(&content.join("one.txt")), "after a restart too");
        engine.remove(&p.id, false).await.unwrap();
        assert!(engine.list().is_empty() && content.join("one.txt").exists());

        // One of the two files, somewhere new: nothing to get it from, so it waits; paused stays paused.
        let p = engine.preview(file.to_str().unwrap()).await.unwrap();
        let other = dir.path().join("other");
        assert!(engine.add(&p.id, other.clone(), vec![1], false).await.unwrap());
        until(&engine, State::Downloading).await;
        assert_eq!(engine.files(&p.id).unwrap().iter().map(|f| f.selected).collect::<Vec<_>>(), [false, true]);
        engine.pause(&p.id).await.unwrap();
        engine.stop().await;
        drop(engine);
        let engine = Engine::start_with(data, downloads, false).await.unwrap();
        until(&engine, State::Paused).await;
        engine.resume(&p.id).await.unwrap();
        until(&engine, State::Downloading).await;
        engine.remove(&p.id, true).await.unwrap();
        assert!(!other.join("album").exists());
    }

    /// Someone sharing `size` bytes on this PC, and a tracker that knows them. Gives back a magnet link.
    async fn seeder(dir: &Path, size: usize) -> (Arc<Session>, String) {
        use std::io::{Read, Write};
        let content = dir.join("video.bin");
        std::fs::write(&content, (0..size).map(|i| (i / 7 % 251) as u8).collect::<Vec<_>>()).unwrap();
        let made = create_torrent(&content, CreateTorrentOptions::default(), &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
        let options = SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            listen: Some(librqbit::ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ..Default::default()
        };
        let session = Session::new_with_opts(dir.to_path_buf(), options).await.unwrap();
        let opts = AddTorrentOptions { overwrite: true, output_folder: Some(dir.to_str().unwrap().into()), ..Default::default() };
        let t = session.add_torrent(AddTorrent::from_bytes(made.as_bytes().unwrap()), Some(opts)).await.unwrap().into_handle().unwrap();
        t.wait_until_completed().await.unwrap();

        let peer = session.listen_addr().unwrap().port().to_be_bytes();
        let tracker = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tracker.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut c in tracker.incoming().flatten() {
                let _ = c.read(&mut [0; 4096]);
                let body = [b"d8:intervali60e5:peers6:\x7f\0\0\x01".as_slice(), &peer, b"e"].concat();
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = c.write_all(&body);
            }
        });
        let magnet = format!("magnet:?xt=urn:btih:{}&dn=video.bin&tr=http%3A%2F%2F127.0.0.1%3A{port}%2Fannounce", made.info_hash().as_string());
        (session, magnet)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_a_magnet_link_from_a_peer() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        std::fs::create_dir(&from).unwrap();
        let (_seeder, magnet) = seeder(&from, 3_000_000).await;
        let to = dir.path().join("to");
        let engine = Engine::start_with(dir.path().join("data"), to.clone(), false).await.unwrap();
        let p = engine.preview(&magnet).await.unwrap();
        assert!(engine.add(&p.id, to.clone(), vec![0], false).await.unwrap());
        until(&engine, State::Sharing).await;
        engine.stop_finished().await;
        assert!(std::fs::read(from.join("video.bin")).unwrap() == std::fs::read(to.join("video.bin")).unwrap());
        assert!(can_run(&to.join("video.bin")));
        engine.remove(&p.id, true).await.unwrap();
        assert!(!to.join("video.bin").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_keeps_all_progress() {
        let dir = tempfile::tempdir().unwrap();
        let (seeder, magnet) = seeder(dir.path(), 8_000_000).await;
        let (data, to) = (dir.path().join("data"), dir.path().join("to"));
        let engine = Engine::start_with(data.clone(), to.clone(), false).await.unwrap();
        engine.set_settings(Settings { download_limit_kbps: Some(1500), ..engine.settings() }).unwrap();
        let p = engine.preview(&magnet).await.unwrap();
        engine.add(&p.id, to.clone(), vec![0], false).await.unwrap();
        assert!(engine.is_busy());
        while engine.list()[0].bytes_done < 2_000_000 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        engine.pause_all().await;
        until(&engine, State::Paused).await;
        engine.resume_all().await;
        until(&engine, State::Downloading).await;
        engine.pause_all().await;
        let before = engine.list()[0].bytes_done;
        assert!(before < 8_000_000);
        seeder.stop().await;
        engine.stop().await;
        let reopened = Engine::start_with(data, to, false).await.unwrap(); // the old one is still around, as in the app
        // Until the files are checked, the figure is about that and must be marked so.
        for _ in 0..100 {
            let t = reopened.list().remove(0);
            assert!(t.state == State::Paused && (t.checking || t.bytes_done == before), "{} of {before}", t.bytes_done);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(!reopened.list()[0].checking && !reopened.is_busy());
    }

    /// Not a test: something to download while trying the app. Prints its magnet link, for 5 minutes.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn serve() {
        let dir = tempfile::tempdir().unwrap();
        let (_seeder, magnet) = seeder(dir.path(), 60_000_000).await;
        println!("{magnet}");
        tokio::time::sleep(Duration::from_secs(300)).await;
    }
}

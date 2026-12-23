//! librqbit's storage of files on disk, but able to let go of them. By itself it keeps every file of a
//! torrent open for writing for as long as it knows the torrent, and Windows runs no program that's open so.

use std::any::TypeId;
use std::collections::HashMap;
use std::io::IoSlice;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock, Weak};

use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrent, ManagedTorrentShared, TorrentMetadata};

type Files = RwLock<Box<dyn TorrentStorage>>;

/// The files of every torrent, by hash.
#[derive(Clone, Default)]
pub struct Storages(Arc<Mutex<HashMap<String, Weak<Files>>>>);

pub struct Storage {
    id: String,
    files: Arc<Files>,
    all: Storages,
}

impl Storages {
    fn keep(&self, id: String, files: Box<dyn TorrentStorage>) -> Storage {
        let files = Arc::new(RwLock::new(files));
        self.0.lock().unwrap().insert(id.clone(), Arc::downgrade(&files));
        Storage { id, files, all: self.clone() }
    }

    fn get(&self, id: &str) -> Option<Arc<Files>> {
        self.0.lock().unwrap().get(id)?.upgrade()
    }

    /// Closes a torrent's files. It must be stopped, and `open` called before it goes on.
    pub fn close(&self, id: &str) -> anyhow::Result<()> {
        if let Some(files) = self.get(id) {
            drop(files.read().unwrap().take()?); // the open files move to what's dropped here
        }
        Ok(())
    }

    pub fn open(&self, t: &ManagedTorrent) -> anyhow::Result<()> {
        match self.get(&t.info_hash().as_string()) {
            Some(files) => t.with_metadata(|m| files.write().unwrap().init(t.shared(), m))?,
            None => Ok(()),
        }
    }
}

impl StorageFactory for Storages {
    type Storage = Storage;

    fn create(&self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> anyhow::Result<Storage> {
        Ok(self.keep(shared.info_hash.as_string(), Box::new(FilesystemStorageFactory::default().create(shared, metadata)?)))
    }

    /// librqbit only remembers torrents that are stored its own way, which these are.
    fn is_type_id(&self, id: TypeId) -> bool {
        FilesystemStorageFactory::default().is_type_id(id)
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl TorrentStorage for Storage {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> anyhow::Result<()> {
        self.files.write().unwrap().init(shared, metadata)
    }

    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        self.files.read().unwrap().pread_exact(file, offset, buf)
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        self.files.read().unwrap().pwrite_all(file, offset, buf)
    }

    fn pwrite_all_vectored(&self, file: usize, offset: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize> {
        self.files.read().unwrap().pwrite_all_vectored(file, offset, bufs)
    }

    fn remove_file(&self, file: usize, name: &Path) -> anyhow::Result<()> {
        self.files.read().unwrap().remove_file(file, name)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> anyhow::Result<()> {
        self.files.read().unwrap().remove_directory_if_empty(path)
    }

    fn ensure_file_length(&self, file: usize, length: u64) -> anyhow::Result<()> {
        self.files.read().unwrap().ensure_file_length(file, length)
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        let files = self.files.read().unwrap().take()?;
        Ok(Box::new(self.all.keep(self.id.clone(), files)))
    }
}

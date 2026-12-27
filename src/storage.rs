use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use futures_util::{Stream, StreamExt};
use serde::Serialize;
use tokio::fs::{self, File};
use tokio::io::{AsyncWriteExt, BufWriter};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

const TEMP_PREFIX: &str = ".pi-nas-part-";
const WRITE_BUFFER_BYTES: usize = 512 * 1024;
const DISK_USAGE_CACHE_TTL: Duration = Duration::from_secs(5);

#[cfg(target_os = "linux")]
fn hint_sequential_read(file: &File) {
    use std::os::unix::io::AsRawFd;
    // Instruct the Linux kernel VFS to double sequential readahead from the USB drive
    // into page cache. Falls back transparently on non-Linux targets.
    unsafe {
        libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
    }
}

#[cfg(not(target_os = "linux"))]
fn hint_sequential_read(_file: &File) {}

/// Safe, sandboxed filesystem layer rooted at the mounted USB storage directory.
#[derive(Debug, Clone)]
pub struct Storage {
    root: PathBuf,
    max_upload_bytes: u64,
    disk_usage_cache: Arc<Mutex<Option<(Instant, DiskUsage)>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_epoch: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskUsage {
    pub root: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedFile {
    pub name: String,
    pub path: String,
    pub size: u64,
}

impl Storage {
    /// Creates a new storage handle, creating the root directory if needed.
    pub fn new(root: impl AsRef<Path>, max_upload_bytes: u64) -> std::io::Result<Self> {
        let root_path = root.as_ref();
        std::fs::create_dir_all(root_path)?;
        let canonical = std::fs::canonicalize(root_path)?;
        Ok(Self {
            root: canonical,
            max_upload_bytes,
            disk_usage_cache: Arc::new(Mutex::new(None)),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn max_upload_bytes(&self) -> u64 {
        self.max_upload_bytes
    }

    /// Resolves a client-supplied relative path safely inside `self.root`.
    /// Rejects traversal (`..`), absolute/drive prefixes, and null bytes.
    pub fn safe_resolve(&self, rel_path: &str) -> AppResult<PathBuf> {
        if rel_path.contains('\0') {
            return Err(AppError::BadRequest(
                "Invalid path: contains null byte".into(),
            ));
        }

        let trimmed = rel_path.trim().trim_start_matches(['/', '\\']);
        if trimmed.is_empty() {
            return Ok(self.root.clone());
        }

        let mut resolved = self.root.clone();
        for comp in Path::new(trimmed).components() {
            match comp {
                Component::Normal(part) => resolved.push(part),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(AppError::BadRequest(
                        "Invalid path: directory traversal is not allowed".into(),
                    ));
                }
            }
        }

        // Extra defense: if the target already exists, ensure its canonical path stays under root.
        if let Ok(canon) = std::fs::canonicalize(&resolved) {
            if !canon.starts_with(&self.root) {
                return Err(AppError::BadRequest(
                    "Invalid path: escapes storage root".into(),
                ));
            }
            return Ok(canon);
        }

        if !resolved.starts_with(&self.root) {
            return Err(AppError::BadRequest(
                "Invalid path: escapes storage root".into(),
            ));
        }

        Ok(resolved)
    }

    /// Normalizes a relative path into forward-slash format for API responses.
    fn relative_string(&self, abs_path: &Path) -> String {
        abs_path
            .strip_prefix(&self.root)
            .unwrap_or(abs_path)
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Lists files and subdirectories inside `rel_path`.
    pub async fn list_dir(&self, rel_path: &str) -> AppResult<Vec<FileEntry>> {
        let target = self.safe_resolve(rel_path)?;
        let meta = fs::metadata(&target)
            .await
            .map_err(|e| AppError::from_io(e, "list directory"))?;

        if !meta.is_dir() {
            return Err(AppError::BadRequest(
                "Target path is not a directory".into(),
            ));
        }

        let mut reader = fs::read_dir(&target)
            .await
            .map_err(|e| AppError::from_io(e, "read directory"))?;

        let mut entries = Vec::new();
        while let Some(entry) = reader
            .next_entry()
            .await
            .map_err(|e| AppError::from_io(e, "read directory entry"))?
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(TEMP_PREFIX) {
                continue;
            }

            let meta = match entry.metadata().await {
                Ok(m) => m,
                Err(_) => continue,
            };

            let modified_epoch = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            let path = self.relative_string(&entry.path());
            entries.push(FileEntry {
                name,
                path,
                is_dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified_epoch,
            });
        }

        // Directories first, then alphabetical (case-insensitive).
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Ok(entries)
    }

    /// Streams bytes from an arbitrary async stream to a temporary file on the same
    /// filesystem, then atomically renames it to the target destination.
    pub async fn save_stream<S, B, E>(&self, rel_path: &str, mut stream: S) -> AppResult<SavedFile>
    where
        S: Stream<Item = Result<B, E>> + Unpin,
        B: AsRef<[u8]>,
        E: std::fmt::Display,
    {
        let target = self.safe_resolve(rel_path)?;
        if target == self.root {
            return Err(AppError::BadRequest("A target filename is required".into()));
        }

        let parent = target
            .parent()
            .ok_or_else(|| AppError::BadRequest("Invalid target path".into()))?;
        fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::from_io(e, "create parent directory"))?;

        let temp_name = format!("{TEMP_PREFIX}{}", Uuid::new_v4());
        let temp_path = parent.join(temp_name);

        let raw_file = File::create(&temp_path)
            .await
            .map_err(|e| AppError::from_io(e, "create temporary upload file"))?;
        let mut writer = BufWriter::with_capacity(WRITE_BUFFER_BYTES, raw_file);

        let mut written: u64 = 0;
        let write_result: AppResult<()> = async {
            while let Some(chunk_res) = stream.next().await {
                let chunk = chunk_res
                    .map_err(|e| AppError::BadRequest(format!("Upload stream error: {e}")))?;
                let bytes = chunk.as_ref();
                written = written.saturating_add(bytes.len() as u64);
                if written > self.max_upload_bytes {
                    return Err(AppError::PayloadTooLarge(format!(
                        "Upload exceeds limit of {} MB",
                        self.max_upload_bytes / (1024 * 1024)
                    )));
                }
                writer
                    .write_all(bytes)
                    .await
                    .map_err(|e| AppError::from_io(e, "write upload chunk"))?;
            }
            writer
                .flush()
                .await
                .map_err(|e| AppError::from_io(e, "flush upload file"))?;
            Ok(())
        }
        .await;

        if let Err(err) = write_result {
            drop(writer);
            let _ = fs::remove_file(&temp_path).await;
            return Err(err);
        }

        drop(writer);

        // On Windows `rename` fails if the destination exists, so remove it first when overwriting.
        if target.exists() && target.is_file() {
            let _ = fs::remove_file(&target).await;
        }

        if let Err(e) = fs::rename(&temp_path, &target).await {
            let _ = fs::remove_file(&temp_path).await;
            return Err(AppError::from_io(e, "finalize uploaded file"));
        }

        self.invalidate_disk_usage_cache();

        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = self.relative_string(&target);

        Ok(SavedFile {
            name,
            path,
            size: written,
        })
    }

    /// Opens a file for streaming download along with its byte size and guessed MIME type.
    pub async fn open_file(&self, rel_path: &str) -> AppResult<(File, u64, String, String)> {
        let target = self.safe_resolve(rel_path)?;
        if target == self.root {
            return Err(AppError::BadRequest(
                "Cannot download root directory".into(),
            ));
        }

        let meta = fs::metadata(&target)
            .await
            .map_err(|e| AppError::from_io(e, "stat file"))?;
        if !meta.is_file() {
            return Err(AppError::BadRequest("Target path is not a file".into()));
        }

        let file = File::open(&target)
            .await
            .map_err(|e| AppError::from_io(e, "open file"))?;
        hint_sequential_read(&file);

        let filename = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".to_string());

        let mime = mime_guess::from_path(&target)
            .first_or_octet_stream()
            .to_string();

        Ok((file, meta.len(), filename, mime))
    }

    /// Creates a directory (and any missing parents) under the storage root.
    pub async fn mkdir(&self, rel_path: &str) -> AppResult<String> {
        let target = self.safe_resolve(rel_path)?;
        if target == self.root {
            return Err(AppError::BadRequest(
                "Directory path cannot be empty".into(),
            ));
        }
        fs::create_dir_all(&target)
            .await
            .map_err(|e| AppError::from_io(e, "create directory"))?;
        Ok(self.relative_string(&target))
    }

    /// Deletes a file or directory recursively under the storage root.
    pub async fn delete(&self, rel_path: &str) -> AppResult<()> {
        let target = self.safe_resolve(rel_path)?;
        if target == self.root {
            return Err(AppError::BadRequest("Cannot delete storage root".into()));
        }

        let meta = fs::metadata(&target)
            .await
            .map_err(|e| AppError::from_io(e, "stat path for deletion"))?;

        if meta.is_dir() {
            fs::remove_dir_all(&target)
                .await
                .map_err(|e| AppError::from_io(e, "remove directory"))?;
        } else {
            fs::remove_file(&target)
                .await
                .map_err(|e| AppError::from_io(e, "remove file"))?;
        }

        self.invalidate_disk_usage_cache();
        Ok(())
    }

    fn invalidate_disk_usage_cache(&self) {
        let mut cache = self
            .disk_usage_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *cache = None;
    }

    /// Queries total, available, and used disk space on the underlying Seagate mount.
    /// Cached in memory for 5 seconds to avoid waking or polling the USB drive repeatedly.
    pub fn disk_usage(&self) -> AppResult<DiskUsage> {
        {
            let cache = self
                .disk_usage_cache
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some((captured_at, ref usage)) = *cache {
                if captured_at.elapsed() < DISK_USAGE_CACHE_TTL {
                    return Ok(usage.clone());
                }
            }
        }

        let total_bytes = fs2::total_space(&self.root)
            .map_err(|e| AppError::from_io(e, "query total disk space"))?;
        let available_bytes = fs2::available_space(&self.root)
            .map_err(|e| AppError::from_io(e, "query available disk space"))?;
        let used_bytes = total_bytes.saturating_sub(available_bytes);

        let usage = DiskUsage {
            root: self.root.display().to_string(),
            total_bytes,
            available_bytes,
            used_bytes,
        };

        let mut cache = self
            .disk_usage_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *cache = Some((Instant::now(), usage.clone()));

        Ok(usage)
    }
}

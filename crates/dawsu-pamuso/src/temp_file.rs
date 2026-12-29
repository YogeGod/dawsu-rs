//! The temp files pamuso reads and writes.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A file of our own in the temp folder, deleted on drop.
pub(crate) struct TempFile(PathBuf);

impl TempFile {
    /// Writes a new file and closes it. Never touches a file that is already there. `None` when it fails.
    pub(crate) fn new(content: &[u8]) -> Option<TempFile> {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let folder = std::env::temp_dir();
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            // FILE_ATTRIBUTE_TEMPORARY: Windows keeps the file in its cache when it can.
            std::os::windows::fs::OpenOptionsExt::attributes(&mut options, 0x100);
        }
        loop {
            let path = folder.join(format!("dawsu-{}-{}.osu", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed)));
            match options.open(&path) {
                Ok(mut file) => {
                    let temp = TempFile(path);
                    let written = file.write_all(content);
                    drop(file);
                    return written.is_ok().then_some(temp);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(_) => return None,
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

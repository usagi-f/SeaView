//! Temporary folders for extracted files.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, Once};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

static LIVE: Mutex<u32> = Mutex::new(0);
static REMOVED: Condvar = Condvar::new();

/// A folder that is deleted with its content when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        static CLEAN: Once = Once::new();
        let root = std::env::temp_dir().join("SeaView");
        CLEAN.call_once(|| remove_leftovers(&root));
        // The name starts with the process ID, which `remove_leftovers` relies on.
        let name = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
        let path = root.join(name);
        std::fs::create_dir_all(&path)?;
        *LIVE.lock().unwrap() += 1;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        *LIVE.lock().unwrap() -= 1;
        REMOVED.notify_all();
    }
}

/// Deletes the folders of processes that ended without cleaning up.
fn remove_leftovers(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.split('-').next().and_then(|id| id.parse().ok()) else {
            continue;
        };
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) } {
            Ok(process) => {
                let _ = unsafe { CloseHandle(process) };
            }
            Err(_) => {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Called before the process ends: gives background threads a moment to let go of their files.
pub fn wait_until_removed() {
    let live = LIVE.lock().unwrap();
    let _ = REMOVED.wait_timeout_while(live, Duration::from_secs(3), |live| *live > 0);
}

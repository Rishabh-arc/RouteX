use std::io::Write;
use std::path::Path;
use std::time::Duration;

use crate::{Options, StoreError, default_id, default_now_ms, default_sleep};

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

fn retryable(err: &std::io::Error) -> bool {
    let Some(code) = err.raw_os_error() else {
        return false;
    };
    #[cfg(windows)]
    {
        matches!(code, 5 | 32 | 33)
    }
    #[cfg(not(windows))]
    {
        matches!(code, 1 | 16 | 13)
    }
}

pub fn atomic_write(file: &Path, text: &[u8], options: &Options) -> Result<(), StoreError> {
    let id = options
        .id
        .as_ref()
        .map(|source| source())
        .unwrap_or_else(default_id);
    let temp = format!("{}.{}.tmp", file.to_string_lossy(), id);
    let temp_path = Path::new(&temp);
    write_private(temp_path, text).map_err(|err| StoreError::new(err.to_string()))?;
    if let Some(sync_file) = &options.sync_file
        && let Err(err) = sync_file(temp_path)
    {
        let _ = std::fs::remove_file(temp_path);
        return Err(StoreError::new(format!("sync {}: {err}", file.display())));
    }
    {
        let cleanup = |path: &Path| {
            let _ = std::fs::remove_file(path);
        };
        let sync_result = std::fs::OpenOptions::new()
            .write(true)
            .open(temp_path)
            .and_then(|file| file.sync_all());
        if let Err(err) = sync_result {
            cleanup(temp_path);
            return Err(StoreError::new(format!("sync {}: {err}", file.display())));
        }
    }
    let sleep = options.sleep.as_ref().map(|f| f.clone());
    let mut last_error: Option<std::io::Error> = None;
    for attempt in 0..=10 {
        match std::fs::rename(temp_path, file) {
            Ok(()) => {
                if let Some(sync_parent) = &options.sync_parent {
                    let parent = file
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                        .unwrap_or(Path::new("."));
                    if let Err(err) = sync_parent(parent) {
                        return Err(StoreError::new(format!(
                            "sync parent {}: {err}",
                            parent.display()
                        )));
                    }
                }
                return Ok(());
            }
            Err(err) => {
                if attempt >= 10 || !retryable(&err) {
                    let cleanup = std::fs::remove_file(temp_path);
                    if let Err(cleanup_err) = cleanup
                        && cleanup_err.kind() != std::io::ErrorKind::NotFound
                    {
                        return Err(StoreError::new(format!(
                            "rename failed: {err}; temporary-file cleanup failed: {cleanup_err}"
                        )));
                    }
                    return Err(StoreError::new(err.to_string()));
                }
                last_error = Some(err);
                match &sleep {
                    Some(sleep) => sleep(Duration::from_millis(50)),
                    None => default_sleep(Duration::from_millis(50)),
                }
            }
        }
    }
    Err(StoreError::new(
        last_error
            .map(|err| err.to_string())
            .unwrap_or_else(|| "rename failed".to_string()),
    ))
}

pub(crate) fn now_ms_or_default(options: &Options) -> i64 {
    options
        .now_ms
        .as_ref()
        .map(|now| now())
        .unwrap_or_else(default_now_ms)
}

pub(crate) fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_private(path, bytes)
}

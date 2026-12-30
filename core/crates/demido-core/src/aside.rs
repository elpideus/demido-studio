//! Work that takes its time, done beside the server's own threads: a folder read, copied, compared or deleted. Those
//! threads answer everybody, and one of them waiting for a slow disk is a window that does not answer.

use std::path::PathBuf;

use crate::{Error, Result};

pub async fn aside<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}

/// Deletes folders with all that is in them, as far as they can be: what is left over is never worth failing for.
pub async fn remove(folders: Vec<PathBuf>) {
    if folders.is_empty() {
        return;
    }
    let _ = tokio::task::spawn_blocking(move || {
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    })
    .await;
}

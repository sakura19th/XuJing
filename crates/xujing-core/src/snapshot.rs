//! 世界快照：拷贝 / 恢复 SQLite 文件。

use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum SnapshotError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone)]
pub struct SnapshotInfo {
    pub id: String,
    pub path: PathBuf,
}

/// `.xujing/snapshots/<id>.db`
pub struct WorldSnapshotStore {
    root: PathBuf,
}

impl WorldSnapshotStore {
    pub fn new(project_xujing_dir: impl AsRef<Path>) -> Result<Self, SnapshotError> {
        let root = project_xujing_dir.as_ref().join("snapshots");
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn path_for(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.db"))
    }

    /// 从当前 world.db 拷贝一份快照。
    /// 调用方须已对打开的连接执行 `PRAGMA wal_checkpoint(TRUNCATE)`，
    /// 使主库文件含全部已提交写入；本函数只拷主库（不依赖 -wal）。
    pub fn save_from_db(&self, world_db: &Path) -> Result<SnapshotInfo, SnapshotError> {
        if !world_db.exists() {
            return Err(SnapshotError::NotFound(world_db.display().to_string()));
        }
        let id = Uuid::new_v4().to_string();
        let dest = self.path_for(&id);
        fs::copy(world_db, &dest)?;
        Ok(SnapshotInfo { id, path: dest })
    }

    /// 用快照覆盖 world.db（调用方须先释放 DB 连接）。
    pub fn restore_to(&self, snapshot_id: &str, world_db: &Path) -> Result<(), SnapshotError> {
        let src = self.path_for(snapshot_id);
        if !src.exists() {
            return Err(SnapshotError::NotFound(snapshot_id.to_string()));
        }
        if let Some(parent) = world_db.parent() {
            fs::create_dir_all(parent)?;
        }
        // 清理目标侧 WAL，避免旧 WAL 与恢复的主库混用
        let wal = PathBuf::from(format!("{}-wal", world_db.display()));
        let shm = PathBuf::from(format!("{}-shm", world_db.display()));
        let _ = fs::remove_file(&wal);
        let _ = fs::remove_file(&shm);
        fs::copy(&src, world_db)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn save_and_restore_file() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        fs::create_dir_all(&xujing).unwrap();
        let world = xujing.join("world.db");
        fs::write(&world, b"hello-db").unwrap();

        let store = WorldSnapshotStore::new(&xujing).unwrap();
        let snap = store.save_from_db(&world).unwrap();
        fs::write(&world, b"changed").unwrap();
        store.restore_to(&snap.id, &world).unwrap();
        assert_eq!(fs::read(&world).unwrap(), b"hello-db");
    }
}

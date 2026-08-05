use crate::{migrate, DbError};
use rusqlite::Connection;
use std::path::Path;

pub fn open_db(path: &Path) -> Result<Connection, DbError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProjectRepo;
    use tempfile::tempdir;
    use xujing_core::WorldSnapshotStore;

    #[test]
    fn checkpoint_then_snapshot_preserves_rows() {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        std::fs::create_dir_all(&xujing).unwrap();
        let db_path = xujing.join("world.db");
        let conn = open_db(&db_path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("snap", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "酒馆", "热闹的街角酒馆").unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        drop(repo);
        drop(conn);

        let store = WorldSnapshotStore::new(&xujing).unwrap();
        let snap = store.save_from_db(&db_path).unwrap();

        let conn2 = open_db(&db_path).unwrap();
        {
            let repo2 = ProjectRepo::new(&conn2);
            repo2.insert_scene(&p.id, "应被抹掉", "污染").unwrap();
        }
        drop(conn2);

        store.restore_to(&snap.id, &db_path).unwrap();
        let conn3 = open_db(&db_path).unwrap();
        let repo3 = ProjectRepo::new(&conn3);
        let scenes = repo3.list_scenes(&p.id).unwrap();
        assert!(scenes.iter().any(|s| s.name == "酒馆"));
        assert!(!scenes.iter().any(|s| s.name == "应被抹掉"));
    }
}

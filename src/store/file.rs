//! Noticing the database file being replaced (decision G)
//!
//! SQLite's `data_version` shows another connection's commits, but not a
//! new file put at the path: a sync tool renaming its copy over the file, or
//! `mv`. The connection keeps the old file open and sees nothing. So the
//! store also remembers which file it read: on Unix its device and inode,
//! everywhere its modified time and size. A different file, or a time or
//! size that changed while the connection saw no commit and made no change of
//! its own, means the file was replaced.

use std::path::Path;
use std::time::SystemTime;

use rusqlite::Connection;

use super::Result;

/// The file as last read or written by the store
#[derive(Debug, Default)]
pub(super) struct Watch {
    seen: Option<FileId>,
    /// The connection's `total_changes()` then: when it has gone up since,
    /// a new time or size is the store's own write
    own_changes: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileId {
    /// Device and inode on Unix; nothing elsewhere
    identity: (u64, u64),
    modified: Option<SystemTime>,
    len: u64,
}

impl Watch {
    /// After reading the file: remember it as it is now
    pub(super) fn seen(&mut self, conn: &Connection, path: Option<&Path>) -> Result<()> {
        self.own_changes = total_changes(conn)?;
        self.seen = path.and_then(file_id);
        Ok(())
    }

    /// Whether the file at `path` isn't the one the connection has open any
    /// more (see the module docs)
    pub(super) fn replaced(&mut self, conn: &Connection, path: &Path) -> Result<bool> {
        // missing for a moment while it's being replaced: look again later
        let Some(now) = file_id(path) else {
            return Ok(false);
        };
        let Some(seen) = self.seen else {
            self.seen = Some(now);
            return Ok(false);
        };
        if now.identity != seen.identity {
            return Ok(true);
        }
        if now == seen {
            return Ok(false);
        }
        let changes = total_changes(conn)?;
        if changes != self.own_changes {
            self.own_changes = changes;
            self.seen = Some(now);
            return Ok(false);
        }
        Ok(true)
    }
}

fn total_changes(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT total_changes()", [], |row| row.get(0))
}

fn file_id(path: &Path) -> Option<FileId> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(FileId {
        identity: identity(&metadata),
        modified: metadata.modified().ok(),
        len: metadata.len(),
    })
}

#[cfg(unix)]
fn identity(metadata: &std::fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino())
}

#[cfg(not(unix))]
fn identity(_: &std::fs::Metadata) -> (u64, u64) {
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_writes_arent_a_replacement_but_a_silent_change_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE t (x)").unwrap();
        let mut watch = Watch::default();
        watch.seen(&conn, Some(&path)).unwrap();
        assert!(!watch.replaced(&conn, &path).unwrap());

        // the connection's own write: longer file, newer time
        conn.execute_batch(&format!("INSERT INTO t VALUES ('{}')", "x".repeat(10_000)))
            .unwrap();
        assert!(!watch.replaced(&conn, &path).unwrap());

        // the same file grown with no commit the connection knows of
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.extend([0; 4096]);
        std::fs::write(&path, bytes).unwrap();
        assert!(watch.replaced(&conn, &path).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn another_file_renamed_over_it_is_a_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE t (x)").unwrap();
        let mut watch = Watch::default();
        watch.seen(&conn, Some(&path)).unwrap();

        let copy = dir.path().join("copy");
        std::fs::copy(&path, &copy).unwrap();
        std::fs::rename(&copy, &path).unwrap();
        assert!(watch.replaced(&conn, &path).unwrap());
    }
}

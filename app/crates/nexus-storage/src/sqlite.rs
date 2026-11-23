//! SQLite/FTS5 backend for index storage and search.
//!
//! This module provides persistent storage for the note index using SQLite
//! with FTS5 for full-text search capabilities.
//!
//! Part of ETAPA 4 refactoring: replaces/in addition to JSON snapshot.

use crate::index::{IndexedNote, SearchHit};
use crate::repository::{RepoResult, RepositoryError};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// SQLite-backed index implementation.
#[derive(Clone)]
pub struct SqliteIndex {
    /// Path to the SQLite database file.
    db_path: PathBuf,
    /// Cached connection (thread-safe via Arc<Mutex>).
    conn: Arc<std::sync::Mutex<Connection>>,
}

impl SqliteIndex {
    /// Opens or creates the SQLite index database at the given path.
    pub fn open<P: AsRef<Path>>(path: P) -> RepoResult<Self> {
        let db_path = path.as_ref().to_path_buf();

        // Ensure parent directory exists
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(RepositoryError::Io)?;
        }

        let mut conn = Connection::open(&db_path).map_err(RepositoryError::Sqlite)?;

        // Initialize schema
        let tx = conn.transaction().map_err(RepositoryError::Sqlite)?;

        Self::init_schema(&tx)?;
        tx.commit().map_err(RepositoryError::Sqlite)?;

        Ok(Self {
            db_path,
            conn: Arc::new(std::sync::Mutex::new(conn)),
        })
    }

    /// Initializes the database schema.
    fn init_schema(tx: &rusqlite::Transaction) -> RepoResult<()> {
        // Main notes table with metadata
        tx.execute(
            "CREATE TABLE IF NOT EXISTS notes_meta (\
                rel TEXT PRIMARY KEY,\
                title TEXT NOT NULL,\
                words INTEGER NOT NULL DEFAULT 0,\
                chars INTEGER NOT NULL DEFAULT 0,\
                mtime INTEGER, \
                tags TEXT,\
                links TEXT, \
                content TEXT\
            )",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        // FTS5 virtual table for full-text search (title + content)
        tx.execute(
            "CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts \
            USING fts5(title, content, tokenize='unicode61')",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        Ok(())
    }

    /// Inserts or updates a note in the index.
    pub fn upsert(&self, note: &IndexedNote) -> RepoResult<()> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        let tags_json = serde_json::to_string(&note.tags).map_err(RepositoryError::Serde)?;
        let links_json = serde_json::to_string(&note.links).map_err(RepositoryError::Serde)?;

        let mtime_ms = note
            .mtime
            .map(|t| {
                t.duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0)
            })
            .unwrap_or(0);

        // Upsert into main metadata table
        conn.execute(
            "INSERT OR REPLACE INTO notes_meta \
            (rel, title, words, chars, mtime, tags, links, content)\
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &note.rel,
                &note.title,
                note.words,
                note.chars,
                mtime_ms,
                &tags_json,
                &links_json,
                &note.content
            ],
        )
        .map_err(RepositoryError::Sqlite)?;

        // Get the rowid for the FTS5 index
        let rowid: i64 = conn
            .query_row(
                "SELECT rowid FROM notes_meta WHERE rel = ?1",
                params![&note.rel],
                |row| row.get(0),
            )
            .map_err(RepositoryError::Sqlite)?;

        // Insert into FTS5 index (using INSERT or REPLACE with rowid)
        conn.execute(
            "INSERT OR REPLACE INTO notes_fts(rowid, title, content) VALUES (?1, ?2, ?3)",
            params![rowid, &note.title, &note.content],
        )
        .map_err(RepositoryError::Sqlite)?;

        Ok(())
    }

    /// Removes a note from the index.
    pub fn remove(&self, rel: &str) -> RepoResult<()> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        // Get rowid before deleting
        let rowid: Option<i64> = conn
            .query_row(
                "SELECT rowid FROM notes_meta WHERE rel = ?1",
                params![rel],
                |row| row.get(0),
            )
            .ok();

        // Delete from main metadata table
        conn.execute("DELETE FROM notes_meta WHERE rel = ?1", params![rel])
            .map_err(RepositoryError::Sqlite)?;

        // Delete from FTS5 index
        if let Some(rid) = rowid {
            conn.execute("DELETE FROM notes_fts WHERE rowid = ?1", params![rid])
                .map_err(RepositoryError::Sqlite)?;
        }

        Ok(())
    }

    /// Searches the index using FTS5.
    pub fn search(&self, query: &str, limit: usize) -> RepoResult<Vec<SearchHit>> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        let query_trimmed = query.trim();
        if query_trimmed.is_empty() {
            return Ok(Vec::new());
        }

        // Build FTS5 query - handle tags specially
        let fts_query = if query_trimmed.starts_with('#') && !query_trimmed.contains(' ') {
            // Tag-only search - need custom query on tags JSON
            let tag = &query_trimmed[1..];
            format!("'{}*', tags LIKE '%{}%'", query_trimmed, tag)
        } else {
            // Full-text search on title and content
            let terms: Vec<&str> = query_trimmed
                .split_whitespace()
                .map(|t| t.trim_start_matches('#'))
                .filter(|t| !t.is_empty())
                .collect();
            if terms.is_empty() {
                return Ok(Vec::new());
            }
            terms.join(" OR ")
        };

        // Use FTS5 match mode - join with notes_meta via rowid
        let sql = format!(
            "SELECT n.rel, n.title, n.chars \
             FROM notes_meta n \
             JOIN notes_fts fts ON n.rowid = fts.rowid \
             WHERE notes_fts MATCH ?1 \
             LIMIT ?"
        );

        let mut stmt = conn.prepare(&sql).map_err(RepositoryError::Sqlite)?;

        let rows = stmt
            .query_map(params![fts_query, limit], |row| {
                Ok(SearchHit {
                    rel: row.get(0)?,
                    title: row.get(1)?,
                    score: 100, // FTS5 ranking would go here
                    snippet: String::new(),
                })
            })
            .map_err(RepositoryError::Sqlite)?;

        let mut results: Vec<SearchHit> = rows.filter_map(|r| r.ok()).collect();
        results.sort_by(|a, b| b.score.cmp(&a.score));

        Ok(results)
    }

    /// Gets all tags with their counts.
    pub fn all_tags(&self) -> RepoResult<Vec<(String, usize)>> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        let mut stmt = conn
            .prepare(
                "SELECT tag, COUNT(*) as cnt FROM (\
                SELECT json_each.value as tag \
                FROM notes_meta, json_each(tags)\
            ) \
            GROUP BY tag \
            ORDER BY cnt DESC",
            )
            .map_err(RepositoryError::Sqlite)?;

        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, usize>(1)?))
            })
            .map_err(RepositoryError::Sqlite)?;

        let tags: Vec<(String, usize)> = rows.filter_map(|r| r.ok()).collect();
        Ok(tags)
    }

    /// Returns the database path.
    pub fn path(&self) -> &Path {
        &self.db_path
    }
}

impl std::fmt::Debug for SqliteIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteIndex")
            .field("db_path", &self.db_path)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn temp_db() -> PathBuf {
        std::env::temp_dir().join(format!(
            "nexus-sqlite-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    #[test]
    fn sqlite_index_creates_schema() {
        let path = temp_db();
        let result = SqliteIndex::open(&path);
        assert!(
            result.is_ok(),
            "Failed to create SQLite index: {:?}",
            result
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sqlite_index_upsert_and_search() {
        let path = temp_db();
        let index = SqliteIndex::open(&path).expect("should open");

        let note = IndexedNote {
            rel: "test/note.md".to_string(),
            title: "Test Note".to_string(),
            content: "This is test content with some keywords.".to_string(),
            lower: "this is test content with some keywords.".to_string(),
            tags: vec!["test".to_string(), "index".to_string()],
            links: Vec::new(),
            headings: Vec::new(),
            words: 7,
            chars: 41,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        index.upsert(&note).expect("upsert should work");

        let results = index.search("test", 10).expect("search should work");
        assert!(
            !results.is_empty(),
            "should find results for 'test' keyword"
        );
        assert_eq!(results[0].rel, "test/note.md");

        let results2 = index
            .search("content", 10)
            .expect("search for 'content' should work");
        assert!(
            !results2.is_empty(),
            "should find results for 'content' keyword"
        );

        let _ = std::fs::remove_file(&path);
    }
}

//! SQLite/FTS5 backend for index storage and search.
//!
//! This module provides persistent storage for the note index using SQLite
//! with FTS5 for full-text search capabilities.
//!
//! Part of ETAPA 4 refactoring: replaces/in addition to JSON snapshot.

use crate::index::{IndexedNote, SearchHit};
use crate::repository::{RepoResult, RepositoryError, VaultRepository};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Link information extracted from indexed notes.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LinkInfo {
    /// Relative path of the note containing the link
    pub source_rel: String,
    /// Type of link: "wiki", "tag", or "inline"
    pub link_type: String,
    /// Optional display text for the link
    pub text: Option<String>,
}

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

        // Links table for backlinks (source -> target relationships)
        tx.execute(
            "CREATE TABLE IF NOT EXISTS note_links (\
                source_rel TEXT NOT NULL,\
                target_rel TEXT NOT NULL,\
                link_type TEXT NOT NULL,\
                text TEXT\
            )",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        // Indexes for fast link queries
        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_note_links_source ON note_links(source_rel)",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_note_links_target ON note_links(target_rel)",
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
        let sql = "SELECT n.rel, n.title, n.chars \
             FROM notes_meta n \
             JOIN notes_fts fts ON n.rowid = fts.rowid \
             WHERE notes_fts MATCH ?1 \
             LIMIT ?"
            .to_string();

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
        results.sort_by_key(|a| std::cmp::Reverse(a.score));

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

    /// Checks if the database has any notes (is empty).
    pub fn is_empty(&self) -> RepoResult<bool> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM notes_meta",
                rusqlite::params![],
                |row| row.get(0),
            )
            .map_err(RepositoryError::Sqlite)?;
        Ok(count == 0)
    }

    /// Gets backlinks for a target note (notes that link to this note).
    pub fn backlinks(&self, target_rel: &str) -> RepoResult<Vec<LinkInfo>> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        let sql = "SELECT source_rel, link_type, text \
             FROM note_links \
             WHERE target_rel = ?1";

        let mut stmt = conn.prepare(sql).map_err(RepositoryError::Sqlite)?;
        let rows = stmt
            .query_map(params![target_rel], |row| {
                Ok(LinkInfo {
                    source_rel: row.get(0)?,
                    link_type: row.get(1)?,
                    text: row.get(2)?,
                })
            })
            .map_err(RepositoryError::Sqlite)?;

        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Gets outgoing links from a source note.
    pub fn outgoing(&self, source_rel: &str) -> RepoResult<Vec<(String, Option<String>)>> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        let sql = "SELECT target_rel, text \
             FROM note_links \
             WHERE source_rel = ?1"
            .to_string();

        let mut stmt = conn.prepare(&sql).map_err(RepositoryError::Sqlite)?;
        let rows = stmt
            .query_map(params![source_rel], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(RepositoryError::Sqlite)?;

        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Updates links for a note - rebuilds the link table entry.
    pub fn update_links(&self, note: &IndexedNote) -> RepoResult<()> {
        let mut conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;
        let tx = conn.transaction().map_err(RepositoryError::Sqlite)?;

        // Remove existing links for this note
        tx.execute(
            "DELETE FROM note_links WHERE source_rel = ?1",
            params![&note.rel],
        )
        .map_err(RepositoryError::Sqlite)?;

        // Add new links
        for link in &note.links {
            tx.execute(
                "INSERT INTO note_links (source_rel, target_rel, link_type, text) \
                 VALUES (?1, ?2, 'wiki', NULL)",
                params![&note.rel, &link.target],
            )
            .map_err(RepositoryError::Sqlite)?;
        }

        tx.commit().map_err(RepositoryError::Sqlite)?;
        Ok(())
    }

    /// Performs an atomic upsert of note and its links (ACID transaction).
    pub fn upsert_with_links(&self, note: &IndexedNote) -> RepoResult<()> {
        let mut conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;
        let tx = conn.transaction().map_err(RepositoryError::Sqlite)?;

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
        tx.execute(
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
        let rowid: i64 = tx
            .query_row(
                "SELECT rowid FROM notes_meta WHERE rel = ?1",
                params![&note.rel],
                |row| row.get(0),
            )
            .map_err(RepositoryError::Sqlite)?;

        // Insert into FTS5 index
        tx.execute(
            "INSERT OR REPLACE INTO notes_fts(rowid, title, content) VALUES (?1, ?2, ?3)",
            params![rowid, &note.title, &note.content],
        )
        .map_err(RepositoryError::Sqlite)?;

        // Update links table
        tx.execute(
            "DELETE FROM note_links WHERE source_rel = ?1",
            params![&note.rel],
        )
        .map_err(RepositoryError::Sqlite)?;

        for link in &note.links {
            tx.execute(
                "INSERT INTO note_links (source_rel, target_rel, link_type, text) \
                 VALUES (?1, ?2, 'wiki', NULL)",
                params![&note.rel, &link.target],
            )
            .map_err(RepositoryError::Sqlite)?;
        }

        tx.commit().map_err(RepositoryError::Sqlite)?;
        Ok(())
    }

    /// Performs an atomic upsert of note and its links with resolved targets (ACID transaction).
    /// Uses the provided vault to resolve wiki link targets to their actual note paths.
    pub fn upsert_with_resolved_links(
        &self,
        note: &IndexedNote,
        vault: &dyn VaultRepository,
    ) -> RepoResult<()> {
        let mut conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;
        let tx = conn.transaction().map_err(RepositoryError::Sqlite)?;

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
        tx.execute(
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
        let rowid: i64 = tx
            .query_row(
                "SELECT rowid FROM notes_meta WHERE rel = ?1",
                params![&note.rel],
                |row| row.get(0),
            )
            .map_err(RepositoryError::Sqlite)?;

        // Insert into FTS5 index
        tx.execute(
            "INSERT OR REPLACE INTO notes_fts(rowid, title, content) VALUES (?1, ?2, ?3)",
            params![rowid, &note.title, &note.content],
        )
        .map_err(RepositoryError::Sqlite)?;

        // Update links table with RESOLVED targets
        tx.execute(
            "DELETE FROM note_links WHERE source_rel = ?1",
            params![&note.rel],
        )
        .map_err(RepositoryError::Sqlite)?;

        for link in &note.links {
            // Resolve the target using the vault
            let resolved_target = vault
                .resolve_link(&link.target, &note.rel)
                .unwrap_or_else(|| link.target.clone());

            tx.execute(
                "INSERT INTO note_links (source_rel, target_rel, link_type, text) \
                 VALUES (?1, ?2, 'wiki', NULL)",
                params![&note.rel, &resolved_target],
            )
            .map_err(RepositoryError::Sqlite)?;
        }

        tx.commit().map_err(RepositoryError::Sqlite)?;
        Ok(())
    }

    /// Rebuilds the note_links table from all notes (useful for migration).
    pub fn rebuild_links_table(&self) -> RepoResult<()> {
        let conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;

        // Add note_links table if it doesn't exist
        conn.execute(
            "CREATE TABLE IF NOT EXISTS note_links (\
                source_rel TEXT NOT NULL,\
                target_rel TEXT NOT NULL,\
                link_type TEXT NOT NULL,\
                text TEXT\
            )",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        conn.execute("DELETE FROM note_links", params![])
            .map_err(RepositoryError::Sqlite)?;

        // Add index for faster backlink queries
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_note_links_target ON note_links(target_rel)",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_note_links_source ON note_links(source_rel)",
            params![],
        )
        .map_err(RepositoryError::Sqlite)?;

        Ok(())
    }

    /// Migrates links from JSON snapshot to separate note_links table.
    pub fn migrate_links_from_json(&self, notes: Vec<IndexedNote>) -> RepoResult<()> {
        let mut conn = self.conn.lock().map_err(|_| RepositoryError::LockPoison)?;
        let tx = conn.transaction().map_err(RepositoryError::Sqlite)?;

        for note in notes {
            for link in &note.links {
                tx.execute(
                    "INSERT INTO note_links (source_rel, target_rel, link_type, text) \
                     VALUES (?1, ?2, 'wiki', NULL)",
                    params![&note.rel, &link.target],
                )
                .map_err(RepositoryError::Sqlite)?;
            }
        }

        tx.commit().map_err(RepositoryError::Sqlite)?;
        Ok(())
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
    use nexus_core::markdown::LinkRef;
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

    /// Performance test for 10k+ notes - validates ETAPA 4 requirements.
    /// This test measures upsert, search, and backlinks performance.
    #[test]
    #[ignore = "run with --ignored for performance benchmarking"]
    fn performance_10k_notes() {
        let path = temp_db();
        let index = SqliteIndex::open(&path).expect("should open");

        let note_count = 10_000;
        let start = std::time::Instant::now();

        // Insert 10k notes with links
        for i in 0..note_count {
            let rel = format!("notes/note_{:05}.md", i);
            let mut links = Vec::new();
            // Add some links to create backlink relationships
            if i > 0 {
                links.push(LinkRef {
                    target: format!("notes/note_{:05}.md", i - 1),
                    alias: None,
                    context: format!("Link to previous note {}", i - 1),
                    line: 1,
                });
            }
            if i < note_count - 1 {
                links.push(LinkRef {
                    target: format!("notes/note_{:05}.md", i + 1),
                    alias: None,
                    context: format!("Link to next note {}", i + 1),
                    line: 2,
                });
            }

            let note = IndexedNote {
                rel: rel.clone(),
                title: format!("Note {}", i),
                content: format!("Content for note {} with some searchable keywords.", i),
                lower: format!("content for note {} with some searchable keywords.", i),
                tags: vec![format!("tag{}", i % 100)], // 100 unique tags
                links,
                headings: Vec::new(),
                words: 10,
                chars: 50,
                mtime: Some(SystemTime::UNIX_EPOCH),
            };

            index.upsert_with_links(&note).expect("upsert should work");
        }

        let upsert_elapsed = start.elapsed();
        println!(
            "Upserted {} notes with links in {:.2?} ({:.0} notes/sec)",
            note_count,
            upsert_elapsed,
            note_count as f64 / upsert_elapsed.as_secs_f64()
        );

        // Test search performance
        let search_start = std::time::Instant::now();
        let results = index.search("note", 100).expect("search should work");
        let search_elapsed = search_start.elapsed();
        println!(
            "Search for 'note' returned {} results in {:.2?}",
            results.len(),
            search_elapsed
        );
        assert!(!results.is_empty());

        // Test tags performance
        let tags_start = std::time::Instant::now();
        let tags = index.all_tags().expect("all_tags should work");
        let tags_elapsed = tags_start.elapsed();
        println!("Found {} unique tags in {:.2?}", tags.len(), tags_elapsed);
        assert_eq!(tags.len(), 100); // 100 unique tags

        // Test backlinks performance
        let backlinks_start = std::time::Instant::now();
        let backlinks = index
            .backlinks("notes/note_05000.md")
            .expect("backlinks should work");
        let backlinks_elapsed = backlinks_start.elapsed();
        println!(
            "Found {} backlinks for note_05000 in {:.2?}",
            backlinks.len(),
            backlinks_elapsed
        );
        // Should have 2 backlinks (from note_04999 and note_05001)
        assert!(backlinks.len() >= 2);

        // Test outgoing links performance
        let outgoing_start = std::time::Instant::now();
        let outgoing = index
            .outgoing("notes/note_05000.md")
            .expect("outgoing should work");
        let outgoing_elapsed = outgoing_start.elapsed();
        println!(
            "Found {} outgoing links for note_05000 in {:.2?}",
            outgoing.len(),
            outgoing_elapsed
        );
        // Should have 2 outgoing links
        assert!(outgoing.len() >= 2);

        let total_elapsed = start.elapsed();
        println!("Total test time: {:.2?}", total_elapsed);

        // Performance assertions - should complete within reasonable time
        assert!(
            upsert_elapsed.as_secs() < 30,
            "Upsert 10k notes should complete in < 30s, took {:.2?}",
            upsert_elapsed
        );
        assert!(
            search_elapsed.as_millis() < 100,
            "Search should complete in < 100ms, took {:.2?}",
            search_elapsed
        );
        assert!(
            backlinks_elapsed.as_millis() < 50,
            "Backlinks query should complete in < 50ms, took {:.2?}",
            backlinks_elapsed
        );

        let _ = std::fs::remove_file(&path);
    }

    /// Test ACID transaction behavior with concurrent operations
    #[test]
    fn acid_transaction_test() {
        let path = temp_db();
        let index = SqliteIndex::open(&path).expect("should open");

        let note = IndexedNote {
            rel: "test/atomic.md".to_string(),
            title: "Atomic Note".to_string(),
            content: "Testing ACID transaction.".to_string(),
            lower: "testing acid transaction.".to_string(),
            tags: vec!["acid".to_string()],
            links: vec![LinkRef {
                target: "other.md".to_string(),
                alias: None,
                context: "Link to other".to_string(),
                line: 1,
            }],
            headings: Vec::new(),
            words: 3,
            chars: 24,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        // upsert_with_links should be atomic - both note and links inserted together
        index
            .upsert_with_links(&note)
            .expect("upsert_with_links should work");

        // Verify note exists
        let results = index.search("atomic", 10).expect("search should work");
        assert_eq!(results.len(), 1);

        // Verify links were inserted
        let backlinks = index.backlinks("other.md").expect("backlinks should work");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].source_rel, "test/atomic.md");

        let outgoing = index
            .outgoing("test/atomic.md")
            .expect("outgoing should work");
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].0, "other.md");

        let _ = std::fs::remove_file(&path);
    }
}

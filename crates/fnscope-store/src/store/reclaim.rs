//! SQLite auto-vacuum configuration and bounded page-reclaim operations.

use crate::*;
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

/// Free-space threshold above which startup may run a one-time safe compaction.
pub const DEFAULT_COMPACT_MIN_FREE_BYTES: u64 = 64 * 1024 * 1024;

/// Current SQLite page accounting for the open store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseSpace {
    /// SQLite page size in bytes.
    pub page_size: i64,
    /// Total page count in the database.
    pub page_count: i64,
    /// Pages currently on the freelist.
    pub freelist_count: i64,
    /// SQLite `auto_vacuum` mode: 0 none, 1 full, 2 incremental.
    pub auto_vacuum: i64,
    /// Estimated live bytes (`(page_count - freelist_count) * page_size`).
    pub live_bytes: u64,
    /// Free bytes currently held in the freelist.
    pub free_bytes: u64,
}

fn pragma_i64(connection: &Connection, name: &str) -> Result<i64> {
    let value = connection.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?;
    Ok(value)
}

pub(crate) fn initialize_auto_vacuum(connection: &Connection) -> Result<()> {
    // A brand-new database has zero pages; setting auto_vacuum here takes effect
    // before the first table exists so no future VACUUM is needed to activate it.
    if pragma_i64(connection, "page_count")? == 0 {
        connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    }
    Ok(())
}

pub(crate) fn database_space_in(connection: &Connection) -> Result<DatabaseSpace> {
    let page_size = pragma_i64(connection, "page_size")?;
    let page_count = pragma_i64(connection, "page_count")?;
    let freelist_count = pragma_i64(connection, "freelist_count")?;
    let auto_vacuum = pragma_i64(connection, "auto_vacuum")?;
    let live_pages = (page_count - freelist_count).max(0);
    Ok(DatabaseSpace {
        page_size,
        page_count,
        freelist_count,
        auto_vacuum,
        live_bytes: (live_pages * page_size).max(0) as u64,
        free_bytes: (freelist_count * page_size).max(0) as u64,
    })
}

pub(crate) fn reclaim_pages_in(connection: &Connection, max_pages: Option<u32>) -> Result<usize> {
    if pragma_i64(connection, "auto_vacuum")? != 2 {
        return Ok(0);
    }
    let before = pragma_i64(connection, "freelist_count")?;
    match max_pages {
        Some(limit) if limit > 0 => {
            connection.execute_batch(&format!("PRAGMA incremental_vacuum({limit});"))?;
        }
        Some(_) => return Ok(0),
        None => {
            connection.execute_batch("PRAGMA incremental_vacuum;")?;
        }
    }
    let after = pragma_i64(connection, "freelist_count")?;
    if before != after {
        let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    Ok((before - after).max(0) as usize)
}

impl Store {
    /// Reads current page accounting without mutating the database.
    pub fn database_space(&self) -> Result<DatabaseSpace> {
        let connection = self.lock();
        database_space_in(&connection)
    }

    /// Alias for `database_space`, for callers naming storage statistics.
    pub fn storage_stats(&self) -> Result<DatabaseSpace> {
        self.database_space()
    }

    /// Reclaims at most `max_pages` free pages when incremental auto-vacuum is active.
    pub fn reclaim_pages(&self, max_pages: u32) -> Result<usize> {
        let connection = self.lock();
        reclaim_pages_in(&connection, Some(max_pages))
    }

    /// Reclaims every free page when incremental auto-vacuum is active.
    pub fn reclaim_all_pages(&self) -> Result<usize> {
        let connection = self.lock();
        reclaim_pages_in(&connection, None)
    }

    /// Alias for `reclaim_all_pages`.
    pub fn reclaim_free_pages(&self) -> Result<usize> {
        self.reclaim_all_pages()
    }

    /// Explicitly compacts the database once and activates incremental auto-vacuum.
    ///
    /// Call only while no long-running turn is writing; startup uses the guarded
    /// `compact_if_needed` path instead of an unconditional VACUUM.
    pub fn compact_database(&self) -> Result<DatabaseSpace> {
        let connection = self.lock();
        connection.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
        connection.execute_batch("VACUUM;")?;
        let _ = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        database_space_in(&connection)
    }

    /// Alias for `compact_database`.
    pub fn reclaim_database(&self) -> Result<DatabaseSpace> {
        self.compact_database()
    }

    /// Alias for `compact_database`, for callers naming the SQLite operation.
    pub fn vacuum(&self) -> Result<DatabaseSpace> {
        self.compact_database()
    }

    /// One-time safe compaction when free space is large and the DB is mostly free pages.
    pub fn compact_if_needed(&self, min_free_bytes: u64) -> Result<Option<DatabaseSpace>> {
        let stats = self.database_space()?;
        if stats.free_bytes == 0 {
            return Ok(None);
        }
        if stats.auto_vacuum == 2 {
            if stats.free_bytes >= min_free_bytes {
                self.reclaim_all_pages()?;
                return Ok(Some(self.database_space()?));
            }
            return Ok(None);
        }
        let total_bytes = (stats.page_count.max(0) as u64) * (stats.page_size.max(1) as u64);
        let mostly_free = stats.free_bytes.saturating_mul(2) >= total_bytes;
        if stats.free_bytes >= min_free_bytes && mostly_free {
            return Ok(Some(self.compact_database()?));
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "reclaim_tests.rs"]
mod tests;

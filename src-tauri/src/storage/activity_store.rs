//! 全局活动库 activity.sqlite
//! 代码路径: kk_novel_ai/src-tauri/src/storage/activity_store.rs

use super::schema;
use super::{activity_sqlite_path, open_schema_db};
use crate::chat::ChatSession;
use crate::error::{AppError, AppResult};
use crate::genlog::GenLogEntry;
use rusqlite::{params, OptionalExtension};

pub fn open_activity_db() -> AppResult<rusqlite::Connection> {
    let path = activity_sqlite_path()?;
    open_schema_db(
        &path,
        schema::ACTIVITY_SCHEMA_VERSION,
        schema::init_activity_schema,
    )
}

pub fn append_gen_log(entry: &GenLogEntry) -> AppResult<()> {
    let conn = open_activity_db()?;
    let id = if entry.id.is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        entry.id.clone()
    };
    conn.execute(
        "INSERT INTO gen_log(id, ts, line_json) VALUES(?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET ts=excluded.ts, line_json=excluded.line_json",
        params![id, entry.ts, serde_json::to_string(entry)?],
    )
    .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}

pub fn list_gen_log(limit: usize) -> AppResult<Vec<GenLogEntry>> {
    let path = activity_sqlite_path()?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let conn = open_activity_db()?;
    let mut stmt = conn
        .prepare("SELECT line_json FROM gen_log ORDER BY ts DESC LIMIT ?1")
        .map_err(|e| AppError::msg(e.to_string()))?;
    let rows = stmt
        .query_map(params![limit as i64], |r| r.get::<_, String>(0))
        .map_err(|e| AppError::msg(e.to_string()))?;
    let mut out = Vec::new();
    for row in rows {
        let s = row.map_err(|e| AppError::msg(e.to_string()))?;
        if let Ok(e) = serde_json::from_str(&s) {
            out.push(e);
        }
    }
    Ok(out)
}

/// 当前 `gen_log` 行数。
pub fn count_gen_log(conn: &rusqlite::Connection) -> AppResult<usize> {
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM gen_log", [], |r| r.get(0))
        .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(n.max(0) as usize)
}

/// 只保留按 `ts` 最新的 `keep` 条，返回删除条数。
pub fn prune_gen_log_conn(conn: &rusqlite::Connection, keep: usize) -> AppResult<usize> {
    let total = count_gen_log(conn)?;
    if total <= keep {
        return Ok(0);
    }
    let excess = total - keep;
    let deleted = conn
        .execute(
            "DELETE FROM gen_log WHERE id IN (
                 SELECT id FROM gen_log ORDER BY ts ASC LIMIT ?1
             )",
            params![excess as i64],
        )
        .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(deleted)
}

pub fn replace_gen_log(entries: &[GenLogEntry]) -> AppResult<()> {
    let conn = open_activity_db()?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::msg(e.to_string()))?;
    tx.execute("DELETE FROM gen_log", [])
        .map_err(|e| AppError::msg(e.to_string()))?;
    for entry in entries {
        let id = if entry.id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            entry.id.clone()
        };
        tx.execute(
            "INSERT INTO gen_log(id, ts, line_json) VALUES(?1,?2,?3)",
            params![id, entry.ts, serde_json::to_string(entry)?],
        )
        .map_err(|e| AppError::msg(e.to_string()))?;
    }
    tx.commit().map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::schema;

    #[test]
    fn prune_gen_log_keeps_newest_rows() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::init_activity_schema(&conn).unwrap();
        for i in 0..5 {
            conn.execute(
                "INSERT INTO gen_log(id, ts, line_json) VALUES(?1, ?2, ?3)",
                params![
                    format!("id-{i}"),
                    format!("2026-01-0{}T00:00:00Z", i + 1),
                    "{}"
                ],
            )
            .unwrap();
        }

        assert_eq!(count_gen_log(&conn).unwrap(), 5);
        assert_eq!(prune_gen_log_conn(&conn, 3).unwrap(), 2);
        assert_eq!(count_gen_log(&conn).unwrap(), 3);

        let oldest: String = conn
            .query_row("SELECT id FROM gen_log ORDER BY ts ASC LIMIT 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(oldest, "id-2");
    }

    #[test]
    fn prune_gen_log_noop_when_under_limit() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::init_activity_schema(&conn).unwrap();
        assert_eq!(prune_gen_log_conn(&conn, 10).unwrap(), 0);
    }
}

pub fn save_chat_free(session: &ChatSession) -> AppResult<()> {
    let conn = open_activity_db()?;
    conn.execute(
        "INSERT INTO chat_free(id, value_json) VALUES(1, ?1)
         ON CONFLICT(id) DO UPDATE SET value_json = excluded.value_json",
        params![serde_json::to_string(session)?],
    )
    .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}

pub fn load_chat_free() -> AppResult<Option<ChatSession>> {
    let path = activity_sqlite_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let conn = open_activity_db()?;
    let json: Option<String> = conn
        .query_row("SELECT value_json FROM chat_free WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(json.and_then(|s| serde_json::from_str(&s).ok()))
}

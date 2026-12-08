//! 分域多 SQLite 存储与启动迁移
//! 代码路径: kk_novel_ai/src-tauri/src/storage/mod.rs

pub mod activity_store;
pub mod app_store;
mod backup_startup;
pub mod characters_store;
pub mod kb_store;
pub mod legacy_archive;
pub mod library_store;
mod migrate;
pub mod schema;
pub mod work_store;

#[allow(unused_imports)]
pub use migrate::{migration_run, migration_status, MigrationProgress, MigrationStatus};

use crate::error::{AppError, AppResult};
use crate::paths::app_data_dir;
use parking_lot::Mutex;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

static MIGRATE_LOCK: AtomicBool = AtomicBool::new(false);
static MIGRATED_CACHE: AtomicBool = AtomicBool::new(false);
static MIGRATED_KNOWN: AtomicBool = AtomicBool::new(false);
static PROGRESS_FN: OnceLock<Mutex<Option<ProgressFn>>> = OnceLock::new();

// 仅测试可见：让本线程的存储读写强制走 legacy JSON 路径。
//
// 背景：`is_storage_migrated()` 读取的是进程外的 appdata 状态，同一份测试在
// “跑过 App 的机器”上会走 SQLite、在干净机器上会走 JSON，结果不可复现。
// 线程级开关只影响显式使用它的用例，生产路由不变。
#[cfg(test)]
thread_local! {
    static FORCE_LEGACY_STORAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub struct TestLegacyStorageGuard(());

#[cfg(test)]
impl Drop for TestLegacyStorageGuard {
    fn drop(&mut self) {
        FORCE_LEGACY_STORAGE.with(|c| c.set(false));
    }
}

/// 测试用：本线程内强制 legacy 存储，drop 后恢复。
#[cfg(test)]
pub fn force_legacy_storage_for_test() -> TestLegacyStorageGuard {
    FORCE_LEGACY_STORAGE.with(|c| c.set(true));
    TestLegacyStorageGuard(())
}

pub type ProgressFn = Arc<dyn Fn(MigrationProgress) + Send + Sync>;

pub fn migration_in_progress() -> bool {
    MIGRATE_LOCK.load(Ordering::SeqCst)
}

pub fn set_migration_in_progress(v: bool) {
    MIGRATE_LOCK.store(v, Ordering::SeqCst);
}

pub fn app_sqlite_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("app.sqlite"))
}

pub fn characters_sqlite_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("characters.sqlite"))
}

pub fn kb_sqlite_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("kb.sqlite"))
}

pub fn activity_sqlite_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("activity.sqlite"))
}

pub fn library_sqlite_path() -> AppResult<PathBuf> {
    Ok(crate::paths::trope_library_dir()?.join("library.sqlite"))
}

pub fn work_sqlite_path(root: &Path) -> PathBuf {
    root.join("work.sqlite")
}

pub fn open_db(path: &Path) -> AppResult<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let existed = path.is_file();
    let conn = Connection::open(path)
        .map_err(|e| AppError::msg(format!("打开 SQLite 失败 {}: {e}", path.display())))?;
    // journal_mode 会写进库头，已有 WAL 库不必每次重设（切 WAL 要拿写锁，184 本汇总时开销明显）。
    let wal = !existed || {
        conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .map(|m| m.eq_ignore_ascii_case("wal"))
            .unwrap_or(false)
    };
    if !wal {
        conn.execute_batch("PRAGMA journal_mode=WAL;")
            .map_err(|e| AppError::msg(format!("PRAGMA journal_mode 失败: {e}")))?;
    }
    conn.execute_batch(
        "PRAGMA busy_timeout=5000;
         PRAGMA synchronous=NORMAL;",
    )
    .map_err(|e| AppError::msg(format!("PRAGMA 失败: {e}")))?;
    Ok(conn)
}

/// 打开库并只在「新库 / 版本落后」时建表。
///
/// 之前每个 store 每次打开都跑一遍 `CREATE TABLE IF NOT EXISTS`（work 库 30+ 条），
/// 单次 2–4ms；作品页一次汇总 184 本 × 每章一次连接时会被放大到秒级。
/// 用 SQLite 自带的 `PRAGMA user_version` 记录已建表版本，已有库直接跳过 DDL。
pub fn open_schema_db(
    path: &Path,
    version: i64,
    init: fn(&Connection) -> AppResult<()>,
) -> AppResult<Connection> {
    let existed = path.is_file();
    let conn = open_db(path)?;
    let current: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if !existed || current < version {
        init(&conn)?;
        conn.execute_batch(&format!("PRAGMA user_version = {version};"))
            .map_err(|e| AppError::msg(format!("写入 user_version 失败: {e}")))?;
    }
    Ok(conn)
}

pub fn invalidate_migrated_cache() {
    MIGRATED_KNOWN.store(false, Ordering::SeqCst);
}

pub fn is_storage_migrated() -> bool {
    #[cfg(test)]
    if FORCE_LEGACY_STORAGE.with(|c| c.get()) {
        return false;
    }
    if MIGRATED_KNOWN.load(Ordering::SeqCst) {
        return MIGRATED_CACHE.load(Ordering::SeqCst);
    }
    let done = app_store::read_migration_done().unwrap_or(false);
    MIGRATED_CACHE.store(done, Ordering::SeqCst);
    MIGRATED_KNOWN.store(true, Ordering::SeqCst);
    done
}

pub fn mark_storage_migrated_cached(done: bool) {
    MIGRATED_CACHE.store(done, Ordering::SeqCst);
    MIGRATED_KNOWN.store(true, Ordering::SeqCst);
}

pub fn work_db_exists(root: &Path) -> bool {
    work_sqlite_path(root).is_file()
}

pub fn is_project_root(dir: &Path) -> bool {
    work_sqlite_path(dir).is_file() || dir.join("project.json").is_file()
}

#[cfg(test)]
mod project_root_tests {
    use super::*;
    use std::fs;

    #[test]
    fn is_project_root_accepts_sqlite_or_json() {
        let dir = std::env::temp_dir().join(format!("kk_novel_ai_root_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(!is_project_root(&dir));

        fs::write(dir.join("work.sqlite"), b"").unwrap();
        assert!(is_project_root(&dir));
        fs::remove_file(dir.join("work.sqlite")).unwrap();
        assert!(!is_project_root(&dir));

        fs::write(dir.join("project.json"), b"{}").unwrap();
        assert!(is_project_root(&dir));
        let _ = fs::remove_dir_all(&dir);
    }
}

pub fn set_progress_emitter(f: Option<ProgressFn>) {
    let cell = PROGRESS_FN.get_or_init(|| Mutex::new(None));
    *cell.lock() = f;
}

pub fn emit_progress(p: MigrationProgress) {
    if let Some(cell) = PROGRESS_FN.get() {
        if let Some(ref f) = *cell.lock() {
            f(p);
        }
    }
}

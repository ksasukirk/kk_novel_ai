//! 本机 GUI 自动化：IPC 命令 → 前端执行 → 回传结果
//! 代码路径: kk_novel_ai/src-tauri/src/automation.rs

use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use tokio::sync::oneshot;

/// 等待前端回传 UI 自动化结果
#[derive(Default)]
pub struct AutomationRegistry {
    waiters: Mutex<HashMap<String, oneshot::Sender<Value>>>,
}

impl AutomationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, id: &str) -> oneshot::Receiver<Value> {
        let (tx, rx) = oneshot::channel();
        self.waiters.lock().insert(id.to_string(), tx);
        rx
    }

    pub fn resolve(&self, id: &str, value: Value) -> bool {
        if let Some(tx) = self.waiters.lock().remove(id) {
            tx.send(value).is_ok()
        } else {
            false
        }
    }

    pub fn cancel(&self, id: &str) {
        let _ = self.waiters.lock().remove(id);
    }
}

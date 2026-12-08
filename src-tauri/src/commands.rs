//! Tauri 命令
//! 代码路径: kk_novel_ai/src-tauri/src/commands.rs

use crate::api;
use crate::genlog;
use crate::gui_writing;
use crate::ipc::PrepareRegistry;
use crate::llm::{stream::CancelRegistry, ChatMessage, ChatOptions, LmStudioClient};
use crate::project::LoreEntry;
use crate::settings::AppSettings;
use crate::writing::WritingRequest;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// 把可能阻塞的同步工作丢到线程池。
///
/// Tauri 的同步命令在主线程执行，扫描/汇总类命令一旦跑几百毫秒到几秒，
/// 整个窗口都会停止绘制与响应。异步命令 + `spawn_blocking` 可以让界面保持可交互。
async fn run_blocking<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn ping() -> Value {
    json!({ "ok": true, "message": "pong" })
}

#[tauri::command]
pub fn settings_get() -> Result<Value, String> {
    api::settings_get().map_err(Into::into)
}

#[tauri::command]
pub fn settings_save(settings: AppSettings) -> Result<Value, String> {
    let saved = api::settings_save(settings).map_err(String::from)?;
    // 语言可能变了：后台预热文案翻译（不阻塞保存）。
    tauri::async_runtime::spawn(async move {
        crate::i18n_translate::reset_memory();
        crate::i18n_translate::prewarm().await;
    });
    Ok(saved)
}

#[tauri::command]
pub async fn prompts_list(locale: String) -> Result<Value, String> {
    let _ = crate::i18n_translate::ensure_prompt_meta(&crate::i18n::ui_locale()).await;
    let rows = crate::prompt_store::list(&locale).map_err(|e| e.to_string())?;
    Ok(json!({ "prompts": rows }))
}

#[tauri::command]
pub async fn prompt_get(name: String, locale: String) -> Result<Value, String> {
    let _ = crate::i18n_translate::ensure_prompt_meta(&crate::i18n::ui_locale()).await;
    let row = crate::prompt_store::get(&name, &locale).map_err(|e| e.to_string())?;
    Ok(json!({ "prompt": row }))
}

#[tauri::command]
pub async fn prompt_save(name: String, locale: String, text: String) -> Result<Value, String> {
    let _ = crate::i18n_translate::ensure_prompt_meta(&crate::i18n::ui_locale()).await;
    let row = crate::prompt_store::save(&name, &locale, &text).map_err(|e| e.to_string())?;
    Ok(json!({ "prompt": row }))
}

#[tauri::command]
pub async fn prompt_reset(name: String, locale: String) -> Result<Value, String> {
    let _ = crate::i18n_translate::ensure_prompt_meta(&crate::i18n::ui_locale()).await;
    let row = crate::prompt_store::reset(&name, &locale).map_err(|e| e.to_string())?;
    Ok(json!({ "prompt": row }))
}

/// 取某个提示词的当前生效文本（按写作语言；非中文时先确保已翻译）。
#[tauri::command]
pub async fn prompt_effective(name: String) -> Result<Value, String> {
    let locale = crate::prompt_i18n::writing_locale();
    crate::prompt_translate::ensure(&name, &locale).await;
    let text = crate::prompt_i18n::prompt_in_locale(&name, &locale).to_string();
    Ok(json!({ "name": name, "locale": locale, "text": text }))
}

#[tauri::command]
pub fn longform_config_get(root: String) -> Result<Value, String> {
    let cfg =
        crate::longform::load_config(std::path::Path::new(&root)).map_err(|e| e.to_string())?;
    Ok(json!({ "config": cfg }))
}

#[tauri::command]
pub fn longform_config_save(
    root: String,
    config: crate::longform::LongformConfig,
) -> Result<Value, String> {
    let cfg = crate::longform::save_config(std::path::Path::new(&root), config)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "config": cfg }))
}

#[tauri::command]
pub fn longform_progress(root: String) -> Result<Value, String> {
    let p = crate::longform::progress(std::path::Path::new(&root)).map_err(|e| e.to_string())?;
    Ok(json!({ "progress": p }))
}

#[tauri::command]
pub fn longform_contract_get(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::get_contract(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "contract": row }))
}

#[tauri::command]
pub fn longform_contract_save(
    root: String,
    chapter_id: String,
    status: String,
    contract: Value,
) -> Result<Value, String> {
    let row =
        crate::longform::save_contract(std::path::Path::new(&root), &chapter_id, &status, contract)
            .map_err(|e| e.to_string())?;
    Ok(json!({ "contract": row }))
}

#[tauri::command]
pub fn longform_contract_list(root: String) -> Result<Value, String> {
    let rows =
        crate::longform::list_contracts(std::path::Path::new(&root)).map_err(|e| e.to_string())?;
    Ok(json!({ "contracts": rows }))
}

#[tauri::command]
pub fn longform_plan_save(
    root: String,
    id: String,
    kind: String,
    title: String,
    status: String,
    plan: Value,
) -> Result<Value, String> {
    let row = crate::longform::save_plan(
        std::path::Path::new(&root),
        &id,
        &kind,
        &title,
        &status,
        plan,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "plan": row }))
}

#[tauri::command]
pub fn longform_plan_get(root: String, id: String) -> Result<Value, String> {
    let row =
        crate::longform::get_plan(std::path::Path::new(&root), &id).map_err(|e| e.to_string())?;
    Ok(json!({ "plan": row }))
}

#[tauri::command]
pub fn longform_plan_list(root: String, kind: String) -> Result<Value, String> {
    let rows = crate::longform::list_plans(std::path::Path::new(&root), &kind)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "plans": rows }))
}

#[tauri::command]
pub fn longform_entity_upsert(
    root: String,
    id: String,
    kind: String,
    name: String,
    value: Value,
) -> Result<Value, String> {
    let row = crate::longform::upsert_entity(std::path::Path::new(&root), &id, &kind, &name, value)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "entity": row }))
}

#[tauri::command]
pub fn longform_entity_list(
    root: String,
    kind: String,
    limit: Option<i64>,
) -> Result<Value, String> {
    let rows =
        crate::longform::list_entities(std::path::Path::new(&root), &kind, limit.unwrap_or(200))
            .map_err(|e| e.to_string())?;
    Ok(json!({ "entities": rows }))
}

#[tauri::command]
pub fn longform_event_append(
    root: String,
    chapter_id: String,
    value: Value,
) -> Result<Value, String> {
    let row = crate::longform::append_event(std::path::Path::new(&root), &chapter_id, value)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "event": row }))
}

#[tauri::command]
pub fn longform_event_list(
    root: String,
    chapter_id: String,
    limit: Option<i64>,
) -> Result<Value, String> {
    let rows = crate::longform::list_events(
        std::path::Path::new(&root),
        &chapter_id,
        limit.unwrap_or(200),
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "events": rows }))
}

#[tauri::command]
pub fn longform_thread_upsert(
    root: String,
    id: String,
    status: String,
    value: Value,
) -> Result<Value, String> {
    let row = crate::longform::upsert_thread(std::path::Path::new(&root), &id, &status, value)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "thread": row }))
}

#[tauri::command]
pub fn longform_thread_list(
    root: String,
    status: String,
    limit: Option<i64>,
) -> Result<Value, String> {
    let rows =
        crate::longform::list_threads(std::path::Path::new(&root), &status, limit.unwrap_or(200))
            .map_err(|e| e.to_string())?;
    Ok(json!({ "threads": rows }))
}

#[tauri::command]
pub fn longform_knowledge_upsert(
    root: String,
    id: String,
    character: String,
    fact: String,
    chapter_id: String,
    value: Value,
) -> Result<Value, String> {
    let row = crate::longform::upsert_knowledge(
        std::path::Path::new(&root),
        &id,
        &character,
        &fact,
        &chapter_id,
        value,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "knowledge": row }))
}

#[tauri::command]
pub fn longform_knowledge_list(
    root: String,
    character: String,
    limit: Option<i64>,
) -> Result<Value, String> {
    let rows = crate::longform::list_knowledge(
        std::path::Path::new(&root),
        &character,
        limit.unwrap_or(200),
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "knowledge": rows }))
}

#[tauri::command]
pub fn longform_snapshot_save(
    root: String,
    chapter_id: String,
    value: Value,
) -> Result<Value, String> {
    let row = crate::longform::save_snapshot(std::path::Path::new(&root), &chapter_id, value)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "snapshot": row }))
}

#[tauri::command]
pub fn longform_snapshot_get(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::get_snapshot(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "snapshot": row }))
}

#[tauri::command]
pub fn longform_state_summary(root: String) -> Result<Value, String> {
    let summary =
        crate::longform::state_summary(std::path::Path::new(&root)).map_err(|e| e.to_string())?;
    Ok(json!({ "summary": summary }))
}

#[tauri::command]
pub fn longform_chapter_state_clear(root: String, chapter_id: String) -> Result<Value, String> {
    crate::longform::clear_chapter_state(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn longform_state_backup_save(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::save_state_backup(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "backup": row }))
}

#[tauri::command]
pub fn longform_state_backup_get(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::get_state_backup(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "backup": row }))
}

#[tauri::command]
pub fn longform_rollback_to(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::rollback_to(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "result": row }))
}

#[tauri::command]
pub fn longform_volume_cost_get(root: String, volume_id: String) -> Result<Value, String> {
    let cost = crate::longform::get_volume_cost(std::path::Path::new(&root), &volume_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "cost": cost }))
}

#[tauri::command]
pub fn longform_volume_cost_add(
    root: String,
    volume_id: String,
    cost: f64,
) -> Result<Value, String> {
    let total = crate::longform::add_volume_cost(std::path::Path::new(&root), &volume_id, cost)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "cost": total }))
}

#[tauri::command]
pub fn longform_audit_text(
    root: String,
    chapter_id: String,
    text: String,
) -> Result<Value, String> {
    let audit =
        crate::longform::deterministic_audit(std::path::Path::new(&root), &chapter_id, &text)
            .map_err(|e| e.to_string())?;
    Ok(json!({ "audit": audit }))
}

#[tauri::command]
pub fn longform_quality_save(
    root: String,
    chapter_id: String,
    verdict: String,
    report: Value,
) -> Result<Value, String> {
    let row =
        crate::longform::save_quality(std::path::Path::new(&root), &chapter_id, &verdict, report)
            .map_err(|e| e.to_string())?;
    Ok(json!({ "quality": row }))
}

#[tauri::command]
pub fn longform_quality_get(root: String, chapter_id: String) -> Result<Value, String> {
    let row = crate::longform::get_quality(std::path::Path::new(&root), &chapter_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "quality": row }))
}

#[tauri::command]
pub fn longform_pacing_audit(
    root: String,
    chapter_id: String,
    text: String,
    genre_pack: Option<String>,
) -> Result<Value, String> {
    let genre = genre_pack
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            crate::longform::load_config(std::path::Path::new(&root))
                .map(|c| c.genre_pack)
                .unwrap_or_else(|_| "auto".into())
        });
    let audit =
        crate::longform::pacing::audit(std::path::Path::new(&root), &chapter_id, &text, &genre)
            .map_err(|e| e.to_string())?;
    Ok(json!({ "audit": audit }))
}

#[tauri::command]
pub fn longform_metrics(root: String) -> Result<Value, String> {
    let metrics =
        crate::longform::metrics(std::path::Path::new(&root)).map_err(|e| e.to_string())?;
    Ok(json!({ "metrics": metrics }))
}

#[tauri::command]
pub fn longform_probe(root: String, kind: String, query: String) -> Result<Value, String> {
    let result = crate::longform::probe(std::path::Path::new(&root), &kind, &query)
        .map_err(|e| e.to_string())?;
    Ok(json!({ "result": result }))
}

#[tauri::command]
pub async fn llm_health() -> Result<Value, String> {
    api::llm_health().await.map_err(Into::into)
}

#[tauri::command]
pub async fn llm_list_models() -> Result<Value, String> {
    api::llm_list_models().await.map_err(Into::into)
}

#[tauri::command]
pub async fn llm_chat(
    messages: Vec<ChatMessage>,
    options: Option<ChatOptions>,
) -> Result<Value, String> {
    api::llm_chat(messages, options.unwrap_or_default())
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn llm_chat_stream(
    app: AppHandle,
    cancel_reg: State<'_, Arc<CancelRegistry>>,
    messages: Vec<ChatMessage>,
    options: Option<ChatOptions>,
) -> Result<Value, String> {
    let request_id = Uuid::new_v4().to_string();
    let cancel = cancel_reg.register(&request_id);
    let settings = crate::settings::load_settings().map_err(|e| e.to_string())?;
    let client = LmStudioClient::new();
    let opts = options.unwrap_or(ChatOptions {
        stream: true,
        ..Default::default()
    });
    let _ = app.emit(
        "llm-start",
        json!({
            "request_id": request_id,
            "task": "llm_chat",
        }),
    );
    let app2 = app.clone();
    let rid = request_id.clone();
    let result = client
        .chat_stream(&settings, &messages, &opts, cancel, move |delta| {
            let _ = app2.emit(
                "llm-chunk",
                json!({ "request_id": rid, "delta": delta, "task": "llm_chat" }),
            );
        })
        .await;
    cancel_reg.remove(&request_id);
    match result {
        Ok(r) => {
            let model = opts.model.clone().unwrap_or_else(|| settings.model.clone());
            let (log_id, cost_cny) = match crate::genlog::record_llm_call(
                "llm_chat",
                "",
                "",
                &r.text,
                &r.text,
                "llm_chat_stream",
                false,
                &model,
                "",
                &messages,
                Some(r.usage.clone()),
                &settings,
            ) {
                Ok(entry) => (entry.id, entry.cost_cny),
                Err(_) => (String::new(), 0.0),
            };
            let _ = app.emit(
                "llm-done",
                json!({
                    "request_id": request_id,
                    "task": "llm_chat",
                    "text": r.text,
                    "usage": r.usage,
                    "log_id": log_id,
                    "cost_cny": cost_cny,
                }),
            );
            Ok(json!({
                "ok": true,
                "request_id": request_id,
                "text": r.text,
                "usage": r.usage,
                "log_id": log_id,
                "cost_cny": cost_cny,
            }))
        }
        Err(e) => {
            let _ = app.emit(
                "llm-error",
                json!({
                    "request_id": request_id,
                    "task": "llm_chat",
                    "error": e.to_string()
                }),
            );
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub fn llm_cancel(cancel_reg: State<'_, Arc<CancelRegistry>>, request_id: String) -> Value {
    let ok = cancel_reg.cancel(&request_id);
    json!({ "ok": ok, "request_id": request_id })
}

#[tauri::command]
pub async fn writing_run(
    app: AppHandle,
    cancel_reg: State<'_, Arc<CancelRegistry>>,
    request: WritingRequest,
) -> Result<Value, String> {
    gui_writing::run_writing_emit(app, cancel_reg.inner().clone(), request, "gui", |_| {})
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub fn ipc_prepare_ack(prepare_reg: State<'_, Arc<PrepareRegistry>>, prepare_id: String) -> Value {
    crate::ipc::prepare_ack(prepare_reg.inner(), &prepare_id)
}

/// 长篇单章流水线：合同 → 正文 → 审计 → 修复 → 提交 → 状态抽取
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn longform_run_chapter(
    app: AppHandle,
    root: String,
    chapter_id: String,
    force: Option<bool>,
    repair: Option<bool>,
    dry_run: Option<bool>,
    max_p0_retries: Option<usize>,
) -> Result<Value, String> {
    let app2 = app.clone();
    let cid = chapter_id.clone();
    let on_step: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |step: &str| {
        let _ = app2.emit(
            "longform-run-progress",
            json!({ "chapter_id": cid, "step": step }),
        );
    });
    let out = api::longform_run_chapter(
        &root,
        &chapter_id,
        force.unwrap_or(false),
        repair.unwrap_or(true),
        dry_run.unwrap_or(false),
        max_p0_retries.unwrap_or(2),
        Some(on_step),
    )
    .await
    .map_err(|e| e.to_string())?;
    if out.committed {
        crate::rag::spawn_index_chapter(root.clone(), chapter_id.clone(), out.text.clone());
    }
    serde_json::to_value(out).map_err(|e| e.to_string())
}

/// 前端回传 UI 自动化结果
#[tauri::command]
pub fn automation_reply(
    automation_reg: State<'_, Arc<crate::automation::AutomationRegistry>>,
    id: String,
    result: Value,
) -> Result<Value, String> {
    let ok = automation_reg.resolve(&id, result);
    Ok(json!({ "ok": ok }))
}

#[tauri::command]
pub async fn project_create(root: String, title: String) -> Result<Value, String> {
    run_blocking(move || api::project_create(&root, &title).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_create_in_novels(title: String) -> Result<Value, String> {
    run_blocking(move || api::project_create_in_novels(&title).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn novels_dir_info() -> Result<Value, String> {
    api::novels_dir_info().map_err(Into::into)
}

#[tauri::command]
pub async fn novels_list_projects() -> Result<Value, String> {
    run_blocking(|| api::novels_list_projects().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn work_catalog_ensure(force: Option<bool>) -> Result<Value, String> {
    run_blocking(move || {
        api::work_catalog_ensure(force.unwrap_or(false)).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn novels_search(query: String, mode: Option<String>) -> Result<Value, String> {
    api::novels_search(&query, mode.as_deref().unwrap_or("local"))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn project_open(root: String) -> Result<Value, String> {
    run_blocking(move || api::project_open(&root).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_import_directory(
    root: String,
    max_depth: Option<u32>,
) -> Result<Value, String> {
    run_blocking(move || api::project_import_directory(&root, max_depth).map_err(|e| e.to_string()))
        .await
}

#[tauri::command]
pub async fn project_forget_recent(root: String) -> Result<Value, String> {
    run_blocking(move || api::project_forget_recent(&root).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn recent_projects_prune_stale() -> Result<Value, String> {
    run_blocking(|| api::recent_projects_prune_stale().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_delete(root: String, purge: Option<bool>) -> Result<Value, String> {
    run_blocking(move || {
        api::project_delete(&root, purge.unwrap_or(false)).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn project_get(root: String) -> Result<Value, String> {
    api::project_get(&root).map_err(Into::into)
}

#[tauri::command]
pub async fn project_save_meta(
    root: String,
    project: crate::project::NovelProject,
) -> Result<Value, String> {
    run_blocking(move || api::project_save_meta(&root, project).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_suggest_title(root: String) -> Result<Value, String> {
    api::project_suggest_title(&root).await.map_err(Into::into)
}

#[tauri::command]
pub fn project_content_substance(root: String) -> Result<Value, String> {
    api::project_content_substance(&root).map_err(Into::into)
}

#[tauri::command]
pub async fn project_apply_title(
    root: String,
    title: String,
    rename_folder: Option<bool>,
) -> Result<Value, String> {
    run_blocking(move || {
        api::project_apply_title(&root, &title, rename_folder.unwrap_or(false))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn chapter_read(root: String, chapter_id: String) -> Result<Value, String> {
    api::chapter_read(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub async fn chapters_peek_batch(root: String, chapter_ids: Vec<String>) -> Result<Value, String> {
    run_blocking(move || api::chapters_peek_batch(&root, &chapter_ids).map_err(|e| e.to_string()))
        .await
}

#[tauri::command]
pub fn chapter_io_debug_stats() -> Value {
    api::chapter_io_debug_stats()
}

#[tauri::command]
pub fn chapter_io_debug_reset() -> Value {
    api::chapter_io_debug_reset();
    json!({ "ok": true })
}

#[tauri::command]
pub fn chapter_write(
    root: String,
    chapter_id: String,
    content: String,
    blocks: Option<Value>,
) -> Result<Value, String> {
    api::chapter_write(&root, &chapter_id, &content, blocks.as_ref()).map_err(Into::into)
}

#[tauri::command]
pub async fn chapters_search(
    root: String,
    query: String,
    limit: Option<usize>,
) -> Result<Value, String> {
    run_blocking(move || api::chapters_search(&root, &query, limit).map_err(|e| e.to_string()))
        .await
}

#[tauri::command]
pub fn chapter_history_list(root: String, chapter_id: String) -> Result<Value, String> {
    api::chapter_history_list(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_history_read(
    root: String,
    chapter_id: String,
    name: String,
) -> Result<Value, String> {
    api::chapter_history_read(&root, &chapter_id, &name).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_history_restore(
    root: String,
    chapter_id: String,
    name: String,
) -> Result<Value, String> {
    api::chapter_history_restore(&root, &chapter_id, &name).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_history_clear(root: String, chapter_id: String) -> Result<Value, String> {
    api::chapter_history_clear(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_create(
    root: String,
    title: String,
    summary: Option<String>,
) -> Result<Value, String> {
    api::chapter_create(&root, &title, summary.as_deref().unwrap_or("")).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_delete(root: String, chapter_id: String) -> Result<Value, String> {
    api::chapter_delete(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_update_meta(
    root: String,
    chapter_id: String,
    patch: Option<crate::project::ChapterMetaPatch>,
    title: Option<String>,
    summary: Option<String>,
    status: Option<String>,
) -> Result<Value, String> {
    let mut p = patch.unwrap_or_default();
    if title.is_some() {
        p.title = title;
    }
    if summary.is_some() {
        p.summary = summary;
    }
    if status.is_some() {
        p.status = status;
    }
    api::chapter_update_meta(&root, &chapter_id, p).map_err(Into::into)
}

#[tauri::command]
pub fn beat_progress_get(root: String, chapter_id: String) -> Result<Value, String> {
    api::beat_progress_get(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub fn beat_progress_advance(
    root: String,
    chapter_id: String,
    beat_id: String,
) -> Result<Value, String> {
    api::beat_progress_advance(&root, &chapter_id, &beat_id).map_err(Into::into)
}

#[tauri::command]
pub fn beat_progress_reset(root: String, chapter_id: String) -> Result<Value, String> {
    api::beat_progress_reset(&root, &chapter_id).map_err(Into::into)
}

#[tauri::command]
pub fn beat_progress_skip(
    root: String,
    chapter_id: String,
    beat_id: String,
) -> Result<Value, String> {
    api::beat_progress_skip(&root, &chapter_id, &beat_id).map_err(Into::into)
}

#[tauri::command]
pub fn story_plot_get(root: String) -> Result<Value, String> {
    api::story_plot_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn story_plot_save(root: String, plot: crate::story::PlotStore) -> Result<Value, String> {
    api::story_plot_save(&root, plot).map_err(Into::into)
}

#[tauri::command]
pub fn story_timeline_get(root: String) -> Result<Value, String> {
    api::story_timeline_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn story_timeline_save(
    root: String,
    timeline: crate::story::TimelineStore,
) -> Result<Value, String> {
    api::story_timeline_save(&root, timeline).map_err(Into::into)
}

#[tauri::command]
pub fn story_relations_get(root: String) -> Result<Value, String> {
    api::story_relations_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn story_relations_save(
    root: String,
    relations: crate::story::RelationsStore,
) -> Result<Value, String> {
    api::story_relations_save(&root, relations).map_err(Into::into)
}

#[tauri::command]
pub fn story_canon_get(root: String) -> Result<Value, String> {
    api::story_canon_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn story_canon_save(root: String, canon: crate::story::CanonStore) -> Result<Value, String> {
    api::story_canon_save(&root, canon).map_err(Into::into)
}

#[tauri::command]
pub fn story_apply_patch(root: String, patch: Value) -> Result<Value, String> {
    api::story_apply_patch(&root, patch).map_err(Into::into)
}

#[tauri::command]
pub fn story_dashboard(root: String) -> Result<Value, String> {
    api::story_dashboard(&root).map_err(Into::into)
}

#[tauri::command]
pub fn chat_session_get(mode: String, root: Option<String>) -> Result<Value, String> {
    api::chat_session_get(&mode, root.as_deref()).map_err(Into::into)
}

#[tauri::command]
pub fn chat_session_save(
    mode: String,
    root: Option<String>,
    session: crate::chat::ChatSession,
) -> Result<Value, String> {
    api::chat_session_save(&mode, root.as_deref(), session).map_err(Into::into)
}

#[tauri::command]
pub fn story_storyboard_get(root: String) -> Result<Value, String> {
    api::story_storyboard_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn story_storyboard_save(
    root: String,
    storyboard: crate::story::StoryboardStore,
) -> Result<Value, String> {
    api::story_storyboard_save(&root, storyboard).map_err(Into::into)
}

#[tauri::command]
pub async fn lore_list(root: String) -> Result<Value, String> {
    run_blocking(move || api::lore_list(&root).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn lore_list_scoped(root: String, lite: Option<bool>) -> Result<Value, String> {
    run_blocking(move || {
        api::lore_list_scoped(&root, lite.unwrap_or(false)).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn character_roster_ensure() -> Result<Value, String> {
    run_blocking(|| api::character_roster_ensure().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn trope_library_ensure(maintain: Option<bool>) -> Result<Value, String> {
    run_blocking(move || api::trope_library_ensure(maintain).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn trope_library_list() -> Result<Value, String> {
    run_blocking(|| api::trope_library_list().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn storage_migration_status() -> Result<Value, String> {
    api::storage_migration_status().map_err(Into::into)
}

#[tauri::command]
pub async fn storage_migration_run(app: AppHandle) -> Result<Value, String> {
    run_blocking(move || api::storage_migration_run(app).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn trope_summary_status(roots: Vec<String>) -> Result<Value, String> {
    run_blocking(move || api::trope_summary_status(roots).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_ensure_characters_link(root: String) -> Result<Value, String> {
    run_blocking(move || api::project_ensure_characters_link(&root).map_err(|e| e.to_string()))
        .await
}

#[tauri::command]
pub fn lore_upsert(root: String, entry: LoreEntry) -> Result<Value, String> {
    api::lore_upsert(&root, entry).map_err(Into::into)
}

#[tauri::command]
pub fn memory_get(root: String) -> Result<Value, String> {
    api::memory_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn memory_upsert_block_note(
    root: String,
    chapter_id: String,
    block_key: String,
    summary: String,
) -> Result<Value, String> {
    api::memory_upsert_block_note(&root, &chapter_id, &block_key, &summary).map_err(Into::into)
}

#[tauri::command]
pub fn memory_remove_block_note(
    root: String,
    chapter_id: String,
    block_key: String,
) -> Result<Value, String> {
    api::memory_remove_block_note(&root, &chapter_id, &block_key).map_err(Into::into)
}

#[tauri::command]
pub fn memory_sync_chapter_snapshot(
    root: String,
    chapter_id: String,
    fallback: Option<String>,
) -> Result<Value, String> {
    api::memory_sync_chapter_snapshot(&root, &chapter_id, fallback.as_deref().unwrap_or(""))
        .map_err(Into::into)
}

#[tauri::command]
pub fn lore_delete(root: String, lore_id: String) -> Result<Value, String> {
    api::lore_delete(&root, &lore_id).map_err(Into::into)
}

#[tauri::command]
pub async fn export_txt(root: String, output: String) -> Result<Value, String> {
    run_blocking(move || api::export_txt(&root, &output).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn export_markdown(root: String, output: String) -> Result<Value, String> {
    run_blocking(move || api::export_markdown(&root, &output).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn export_docx(root: String, output: String) -> Result<Value, String> {
    run_blocking(move || api::export_docx(&root, &output).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn export_epub(root: String, output: String) -> Result<Value, String> {
    run_blocking(move || api::export_epub(&root, &output).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn export_pdf(root: String, output: String) -> Result<Value, String> {
    run_blocking(move || api::export_pdf(&root, &output).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn import_txt(root: String, file: String, title: String) -> Result<Value, String> {
    run_blocking(move || api::import_txt(&root, &file, &title).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn import_novel_txt(
    file: String,
    title: Option<String>,
    translate_titles: Option<bool>,
    translate_locale: Option<String>,
) -> Result<Value, String> {
    api::import_novel_txt(
        &file,
        title.as_deref().unwrap_or(""),
        translate_titles.unwrap_or(false),
        translate_locale.as_deref().unwrap_or(""),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn import_novel_epub(
    file: String,
    title: Option<String>,
    translate_titles: Option<bool>,
    translate_locale: Option<String>,
) -> Result<Value, String> {
    api::import_novel_epub(
        &file,
        title.as_deref().unwrap_or(""),
        translate_titles.unwrap_or(false),
        translate_locale.as_deref().unwrap_or(""),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn import_distill(
    root: String,
    from: u64,
    to: u64,
    apply: Option<String>,
    resume: Option<bool>,
    job_id: Option<String>,
    instruction: Option<String>,
) -> Result<Value, String> {
    api::import_distill(
        &root,
        from,
        to,
        apply.as_deref().unwrap_or("none"),
        resume.unwrap_or(false),
        job_id.as_deref(),
        instruction.as_deref().unwrap_or(""),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn tropes_scan(
    app: AppHandle,
    cancel_reg: State<'_, Arc<CancelRegistry>>,
    root: String,
    from: Option<u64>,
    to: Option<u64>,
) -> Result<Value, String> {
    let request_id = Uuid::new_v4().to_string();
    let cancel = cancel_reg.register(&request_id);
    let from = from.unwrap_or(1).max(1);
    let to = to.unwrap_or(0);
    let _ = app.emit(
        "tropes-scan-start",
        json!({
            "request_id": request_id,
            "root": root,
        }),
    );
    let app2 = app.clone();
    let rid = request_id.clone();
    let result = api::tropes_scan(&root, from, to, cancel, move |p| {
        let mut payload = p;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("request_id".into(), json!(rid.clone()));
        }
        let _ = app2.emit("tropes-scan-progress", payload);
    })
    .await;
    cancel_reg.remove(&request_id);
    match result {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("request_id".into(), json!(request_id));
            }
            Ok(v)
        }
        Err(e) => {
            let _ = app.emit(
                "tropes-scan-error",
                json!({
                    "request_id": request_id,
                    "error": e.to_string(),
                }),
            );
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn rebuild_structure_from_prose(
    app: AppHandle,
    cancel_reg: State<'_, Arc<CancelRegistry>>,
    root: String,
    from: Option<u64>,
    to: Option<u64>,
) -> Result<Value, String> {
    let request_id = Uuid::new_v4().to_string();
    let cancel = cancel_reg.register(&request_id);
    let from = from.unwrap_or(1).max(1);
    let to = to.unwrap_or(0);
    let _ = app.emit(
        "rebuild-structure-start",
        json!({
            "request_id": request_id,
            "root": root,
            "phase": "structure",
        }),
    );
    let app2 = app.clone();
    let rid = request_id.clone();
    let result = api::rebuild_structure_from_prose(&root, from, to, cancel, move |p| {
        let mut payload = p;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("request_id".into(), json!(rid.clone()));
        }
        let _ = app2.emit("rebuild-structure-progress", payload);
    })
    .await;
    cancel_reg.remove(&request_id);
    match result {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("request_id".into(), json!(request_id));
            }
            Ok(v)
        }
        Err(e) => {
            let _ = app.emit(
                "rebuild-structure-error",
                json!({
                    "request_id": request_id,
                    "error": e.to_string(),
                    "phase": "structure",
                }),
            );
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn import_apply_pending(root: String, job_id: String) -> Result<Value, String> {
    run_blocking(move || api::import_apply_pending(&root, &job_id).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn pick_file(title: Option<String>, extensions: Option<Vec<String>>) -> Result<Value, String> {
    api::pick_file(title.as_deref(), extensions).map_err(Into::into)
}

#[tauri::command]
pub fn kb_registry_list() -> Result<Value, String> {
    api::kb_registry_list().map_err(Into::into)
}

#[tauri::command]
pub fn kb_universal_open() -> Result<Value, String> {
    api::kb_universal_open().map_err(Into::into)
}

#[tauri::command]
pub async fn kb_sync(root: String) -> Result<Value, String> {
    run_blocking(move || api::kb_sync(&root).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn kb_sync_all() -> Result<Value, String> {
    run_blocking(|| api::kb_sync_all().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn kb_universal_rebuild_rag() -> Result<Value, String> {
    api::kb_universal_rebuild_rag().await.map_err(Into::into)
}

#[tauri::command]
pub async fn kb_migrate(
    root: String,
    source_file: Option<String>,
    sync: Option<bool>,
) -> Result<Value, String> {
    run_blocking(move || {
        api::kb_migrate(&root, source_file.as_deref(), sync.unwrap_or(true))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn stats_get(root: String) -> Result<Value, String> {
    api::stats_get(&root).map_err(Into::into)
}

#[tauri::command]
pub fn stats_set_goal(root: String, goal_chars: u64) -> Result<Value, String> {
    api::stats_set_goal(&root, goal_chars).map_err(Into::into)
}

#[tauri::command]
pub fn chapter_push_history(
    root: String,
    chapter_id: String,
    content: String,
) -> Result<Value, String> {
    api::chapter_push_history(&root, &chapter_id, &content).map_err(Into::into)
}

#[tauri::command]
pub async fn chapter_translate(
    root: String,
    chapter_id: String,
    locale: Option<String>,
    selection: Option<String>,
) -> Result<Value, String> {
    api::chapter_translate(
        &root,
        &chapter_id,
        locale.as_deref().unwrap_or(""),
        selection.as_deref().unwrap_or(""),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn rag_rebuild(root: String) -> Result<Value, String> {
    api::rag_rebuild(&root).await.map_err(Into::into)
}

#[tauri::command]
pub fn pick_directory() -> Result<Value, String> {
    api::pick_directory().map_err(Into::into)
}

#[tauri::command]
pub fn pick_import_directory() -> Result<Value, String> {
    api::pick_import_directory().map_err(Into::into)
}

#[tauri::command]
pub async fn provider_balance() -> Result<Value, String> {
    let s = crate::settings::load_settings().map_err(|e| e.to_string())?;
    crate::llm::balance::fetch_provider_balance(&s)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub fn gen_log_list(limit: Option<u32>) -> Result<Value, String> {
    genlog::list_as_json(limit.unwrap_or(50) as usize).map_err(Into::into)
}

/// 清理旧生成履历（默认保留 3000 条），可压缩 activity.sqlite。
#[tauri::command]
pub async fn genlog_prune(keep: Option<usize>, vacuum: Option<bool>) -> Result<Value, String> {
    run_blocking(move || api::genlog_prune(keep, vacuum).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn project_gen_log_list(root: String, limit: Option<u32>) -> Result<Value, String> {
    crate::project_genlog::list_as_json(std::path::Path::new(&root), limit.unwrap_or(200) as usize)
        .map_err(Into::into)
}

#[tauri::command]
pub fn usage_summary(root: Option<String>) -> Result<Value, String> {
    api::usage_summary(root.as_deref()).map_err(Into::into)
}

/// 按当前单价重算历史花费，重建账本，并回写各作品 gen_activity / .genlog
#[tauri::command]
pub fn usage_backfill_costs() -> Result<Value, String> {
    let s = crate::settings::load_settings().map_err(|e| e.to_string())?;
    crate::usage::backfill_costs_from_genlog(&s).map_err(Into::into)
}

#[tauri::command]
pub async fn project_export_backup(root: String) -> Result<Value, String> {
    run_blocking(move || api::project_export_backup(&root).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn project_import_backup_base64(
    data_b64: String,
    title: Option<String>,
) -> Result<Value, String> {
    run_blocking(move || {
        api::project_import_backup_base64(&data_b64, title.as_deref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn export_file_read_base64(path: String) -> Result<Value, String> {
    run_blocking(move || api::export_file_read_base64(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn platform_info() -> Result<Value, String> {
    api::platform_info().map_err(Into::into)
}

#[tauri::command]
pub fn app_version() -> Value {
    json!({
        "version": crate::update::current_version(),
        "github_url": crate::update::github_repo_url(),
    })
}

#[tauri::command]
pub async fn update_check() -> Result<Value, String> {
    crate::update::check_update().await.map_err(Into::into)
}

#[tauri::command]
pub async fn update_download(
    app: AppHandle,
    download_url: String,
    asset_name: String,
    latest: String,
    api_download_url: Option<String>,
    sha256_url: Option<String>,
) -> Result<Value, String> {
    crate::update::download_update(
        app,
        download_url,
        asset_name,
        latest,
        api_download_url.unwrap_or_default(),
        sha256_url.unwrap_or_default(),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub fn update_reveal(path: String) -> Result<Value, String> {
    crate::update::reveal_path(path).map_err(Into::into)
}

#[tauri::command]
pub fn update_launch_and_quit(app: AppHandle, path: String) -> Result<Value, String> {
    crate::update::launch_and_quit(app, path).map_err(Into::into)
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<Value, String> {
    crate::update::open_external_url(url).map_err(Into::into)
}

#[tauri::command]
pub async fn image_generate(request: crate::image::ImageGenerateRequest) -> Result<Value, String> {
    let settings = crate::settings::load_settings().map_err(Into::<String>::into)?;
    crate::image::generate(&settings, request)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub fn image_read_data_url(root: String, rel: String) -> Result<Value, String> {
    crate::image::read_data_url(&root, &rel).map_err(Into::into)
}

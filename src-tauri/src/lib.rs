//! Kk Novel Ai Tauri 主逻辑
//! 代码路径: kk_novel_ai/src-tauri/src/lib.rs

#![recursion_limit = "256"]

pub mod cli;

mod api;
mod automation;
mod chat;
mod commands;
mod error;
mod export;
mod genlog;
mod gui_writing;
mod i18n;
mod i18n_translate;
mod image;
mod import;
mod ipc;
mod kb;
mod llm;
mod longform;
mod paths;
mod project;
mod project_genlog;
mod prompt_i18n;
mod prompt_store;
mod prompt_translate;
mod rag;
mod settings;
mod storage;
mod story;
mod update;
mod usage;
mod writing;

pub use api::{dispatch_rpc, writing_run_stream, writing_run_stream_full};
pub use error::{AppError, AppResult};
use ipc::PrepareRegistry;
use llm::stream::CancelRegistry;
use std::sync::Arc;
use tauri::RunEvent;
pub use writing::WritingRequest;

/// 启动 GUI（无 CLI 参数时由 main 调用）
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cancel_reg = Arc::new(CancelRegistry::new());
    let prepare_reg = Arc::new(PrepareRegistry::new());
    let automation_reg = Arc::new(automation::AutomationRegistry::new());
    let cancel_for_setup = cancel_reg.clone();
    let prepare_for_setup = prepare_reg.clone();
    let automation_for_setup = automation_reg.clone();

    tauri::Builder::default()
        .manage(cancel_reg)
        .manage(prepare_reg)
        .manage(automation_reg)
        .setup(move |app| {
            // 非中文界面 / 写作语言：后台预热后端文案与提示词元数据翻译。
            tauri::async_runtime::spawn(async move {
                crate::i18n_translate::prewarm().await;
            });
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                ipc::start_ipc_server(
                    app.handle().clone(),
                    cancel_for_setup,
                    prepare_for_setup,
                    automation_for_setup,
                );
                // 启动后延迟裁剪生成履历，避免 activity.sqlite 无限增长。
                // 不自动 VACUUM：压缩会拿写锁，交给日志页的手动清理。
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                    let _ = tauri::async_runtime::spawn_blocking(|| {
                        // 迁移进行中不动数据，等下次启动再裁剪。
                        if crate::storage::migration_in_progress() {
                            return;
                        }
                        let _ = crate::genlog::prune(crate::genlog::DEFAULT_GENLOG_KEEP, false);
                    })
                    .await;
                });
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let _ = (
                    app,
                    cancel_for_setup,
                    prepare_for_setup,
                    automation_for_setup,
                );
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::ping,
            commands::settings_get,
            commands::settings_save,
            commands::prompts_list,
            commands::prompt_get,
            commands::prompt_save,
            commands::prompt_reset,
            commands::prompt_effective,
            commands::longform_config_get,
            commands::longform_config_save,
            commands::longform_progress,
            commands::longform_contract_get,
            commands::longform_contract_save,
            commands::longform_contract_list,
            commands::longform_plan_save,
            commands::longform_plan_get,
            commands::longform_plan_list,
            commands::longform_entity_upsert,
            commands::longform_entity_list,
            commands::longform_event_append,
            commands::longform_event_list,
            commands::longform_thread_upsert,
            commands::longform_thread_list,
            commands::longform_knowledge_upsert,
            commands::longform_knowledge_list,
            commands::longform_snapshot_save,
            commands::longform_snapshot_get,
            commands::longform_state_summary,
            commands::longform_chapter_state_clear,
            commands::longform_state_backup_save,
            commands::longform_state_backup_get,
            commands::longform_rollback_to,
            commands::longform_volume_cost_get,
            commands::longform_volume_cost_add,
            commands::longform_audit_text,
            commands::longform_quality_save,
            commands::longform_quality_get,
            commands::longform_pacing_audit,
            commands::longform_metrics,
            commands::longform_probe,
            commands::llm_health,
            commands::llm_list_models,
            commands::llm_chat,
            commands::llm_chat_stream,
            commands::llm_cancel,
            commands::chat_session_get,
            commands::chat_session_save,
            commands::writing_run,
            commands::ipc_prepare_ack,
            commands::longform_run_chapter,
            commands::automation_reply,
            commands::project_create,
            commands::project_create_in_novels,
            commands::novels_dir_info,
            commands::novels_list_projects,
            commands::work_catalog_ensure,
            commands::novels_search,
            commands::project_open,
            commands::project_import_directory,
            commands::project_forget_recent,
            commands::recent_projects_prune_stale,
            commands::project_delete,
            commands::project_get,
            commands::project_save_meta,
            commands::project_suggest_title,
            commands::project_content_substance,
            commands::project_apply_title,
            commands::chapter_read,
            commands::chapters_peek_batch,
            commands::chapter_io_debug_stats,
            commands::chapter_io_debug_reset,
            commands::chapter_write,
            commands::chapters_search,
            commands::chapter_history_list,
            commands::chapter_history_read,
            commands::chapter_history_restore,
            commands::chapter_history_clear,
            commands::chapter_create,
            commands::chapter_delete,
            commands::chapter_update_meta,
            commands::beat_progress_get,
            commands::beat_progress_advance,
            commands::beat_progress_reset,
            commands::beat_progress_skip,
            commands::lore_list,
            commands::lore_list_scoped,
            commands::character_roster_ensure,
            commands::trope_library_ensure,
            commands::trope_library_list,
            commands::storage_migration_status,
            commands::storage_migration_run,
            commands::trope_summary_status,
            commands::project_ensure_characters_link,
            commands::lore_upsert,
            commands::memory_get,
            commands::memory_upsert_block_note,
            commands::memory_remove_block_note,
            commands::memory_sync_chapter_snapshot,
            commands::lore_delete,
            commands::story_plot_get,
            commands::story_plot_save,
            commands::story_timeline_get,
            commands::story_timeline_save,
            commands::story_relations_get,
            commands::story_relations_save,
            commands::story_canon_get,
            commands::story_canon_save,
            commands::story_apply_patch,
            commands::story_dashboard,
            commands::story_storyboard_get,
            commands::story_storyboard_save,
            commands::export_txt,
            commands::export_markdown,
            commands::export_docx,
            commands::export_epub,
            commands::export_pdf,
            commands::import_txt,
            commands::import_novel_txt,
            commands::import_novel_epub,
            commands::import_distill,
            commands::tropes_scan,
            commands::rebuild_structure_from_prose,
            commands::import_apply_pending,
            commands::pick_file,
            commands::kb_registry_list,
            commands::kb_universal_open,
            commands::kb_sync,
            commands::kb_sync_all,
            commands::kb_universal_rebuild_rag,
            commands::kb_migrate,
            commands::stats_get,
            commands::stats_set_goal,
            commands::chapter_push_history,
            commands::chapter_translate,
            commands::rag_rebuild,
            commands::pick_directory,
            commands::pick_import_directory,
            commands::gen_log_list,
            commands::genlog_prune,
            commands::project_gen_log_list,
            commands::usage_summary,
            commands::usage_backfill_costs,
            commands::provider_balance,
            commands::project_export_backup,
            commands::project_import_backup_base64,
            commands::export_file_read_base64,
            commands::platform_info,
            commands::app_version,
            commands::update_check,
            commands::update_download,
            commands::update_reveal,
            commands::update_launch_and_quit,
            commands::open_external_url,
            commands::image_generate,
            commands::image_read_data_url,
        ])
        .build(tauri::generate_context!())
        .expect("构建 Tauri 应用失败")
        .run(|_app, event| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
                ipc::on_gui_exit();
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let _ = event;
            }
        });
}

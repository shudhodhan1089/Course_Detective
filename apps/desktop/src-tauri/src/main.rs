#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cloud;
mod commands;
mod library;
mod network;
mod player;
mod source_metadata;
mod transcript;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let library = library::Library::initialize(data_dir.join("library.sqlite3"))?;
            app.manage(library);
            app.manage(cloud::CloudState::new()?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_courses,
            commands::create_course,
            commands::attach_course_captions,
            source_metadata::lookup_source_metadata,
            commands::get_course,
            commands::get_course_outline,
            commands::export_course,
            commands::export_sync_layout,
            commands::import_sync_layout,
            commands::get_study_activity,
            commands::record_study_time,
            commands::get_course_placement,
            commands::get_placement_quiz,
            commands::grade_placement_quiz,
            library::roadmaps::list_roadmaps,
            library::roadmaps::save_roadmap,
            library::roadmaps::delete_roadmap,
            commands::set_lesson_completed,
            commands::update_course,
            commands::delete_course,
            commands::list_lesson_cues,
            commands::list_lesson_notes,
            commands::create_lesson_note,
            commands::save_lesson_note,
            commands::delete_lesson_note,
            commands::list_lesson_flashcards,
            commands::create_flashcard,
            commands::update_flashcard,
            commands::review_flashcard,
            commands::delete_flashcard,
            commands::get_lesson_quiz,
            commands::grade_lesson_quiz,
            cloud::cloud_session_status,
            cloud::cloud_sign_in,
            cloud::cloud_connection_mode,
            cloud::cloud_sign_in_managed,
            cloud::cloud_sign_up_managed,
            cloud::cloud_sign_out,
            cloud::recovery::cloud_active_draft,
            cloud::recovery::cloud_cancel_active_draft,
            cloud::account::cloud_account_activity,
            cloud::account::cloud_delete_account,
            cloud::sync::cloud_sync_status,
            cloud::sync::cloud_sync_run,
            cloud::sync::cloud_sync_disable,
            cloud::lesson_tutor_available,
            cloud::ask_lesson_tutor,
            cloud::video_tutor_available,
            cloud::ask_video_tutor,
            cloud::video_study_available,
            cloud::local_video_study_window,
            cloud::analyze_video_study_window,
            cloud::cloud_generation,
            cloud::course_generation_status,
            cloud::course_generation_step,
            cloud::chapter_chunks::chapter_chunk_status,
            cloud::chapter_chunks::chapter_chunk_step,
            cloud::local_generation_draft,
            cloud::local_draft_citations,
            network::youtube_reachable,
            player::open_lesson_player,
        ])
        .run(tauri::generate_context!())
        .expect("CourseDetective could not start");
}

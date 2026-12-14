#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cloud;
mod commands;
mod library;
mod network;
mod player;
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
            commands::get_course,
            commands::get_course_outline,
            commands::set_lesson_completed,
            commands::update_course,
            commands::delete_course,
            commands::list_lesson_cues,
            cloud::cloud_session_status,
            cloud::cloud_sign_in,
            cloud::cloud_sign_out,
            cloud::cloud_generation,
            cloud::course_generation_status,
            cloud::course_generation_step,
            cloud::local_generation_draft,
            cloud::local_draft_citations,
            network::youtube_reachable,
            player::open_lesson_player,
        ])
        .run(tauri::generate_context!())
        .expect("CousreDetective could not start");
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod library;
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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_courses,
            commands::create_course,
            commands::get_course,
            commands::set_lesson_completed,
            commands::update_course,
            commands::delete_course,
            commands::list_lesson_cues,
            player::open_lesson_player,
        ])
        .run(tauri::generate_context!())
        .expect("CousreDetective could not start");
}

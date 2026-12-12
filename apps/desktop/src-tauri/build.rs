fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "list_courses",
        "create_course",
        "get_course",
        "set_lesson_completed",
        "update_course",
        "delete_course",
        "list_lesson_cues",
        "open_lesson_player",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("Failed to configure the desktop application");
}

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "list_courses",
        "create_course",
        "get_course",
        "get_course_outline",
        "set_lesson_completed",
        "update_course",
        "delete_course",
        "list_lesson_cues",
        "cloud_session_status",
        "cloud_sign_in",
        "cloud_sign_out",
        "cloud_generation",
        "course_generation_status",
        "course_generation_step",
        "local_generation_draft",
        "local_draft_citations",
        "youtube_reachable",
        "open_lesson_player",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("Failed to configure the desktop application");
}

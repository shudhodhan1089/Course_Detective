fn main() {
    verify_release_configuration();
    let manifest = tauri_build::AppManifest::new().commands(&[
        "list_courses",
        "create_course",
        "attach_course_captions",
        "lookup_source_metadata",
        "get_course",
        "get_course_outline",
        "export_course",
        "export_sync_layout",
        "import_sync_layout",
        "get_study_activity",
        "record_study_time",
        "get_course_placement",
        "get_placement_quiz",
        "grade_placement_quiz",
        "list_roadmaps",
        "save_roadmap",
        "delete_roadmap",
        "set_lesson_completed",
        "update_course",
        "delete_course",
        "list_lesson_cues",
        "list_lesson_notes",
        "create_lesson_note",
        "save_lesson_note",
        "delete_lesson_note",
        "list_lesson_flashcards",
        "create_flashcard",
        "update_flashcard",
        "review_flashcard",
        "delete_flashcard",
        "get_lesson_quiz",
        "grade_lesson_quiz",
        "cloud_session_status",
        "cloud_sign_in",
        "cloud_connection_mode",
        "cloud_sign_in_managed",
        "cloud_sign_up_managed",
        "cloud_sign_out",
        "cloud_active_draft",
        "cloud_cancel_active_draft",
        "cloud_account_activity",
        "cloud_delete_account",
        "cloud_sync_status",
        "cloud_sync_run",
        "cloud_sync_disable",
        "lesson_tutor_available",
        "ask_lesson_tutor",
        "video_tutor_available",
        "ask_video_tutor",
        "video_study_available",
        "local_video_study_window",
        "analyze_video_study_window",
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

fn verify_release_configuration() {
    const REQUIRED: &str = "COUSREDETECTIVE_REQUIRE_MANAGED_CLOUD";
    const PROJECT: &str = "COUSREDETECTIVE_SUPABASE_PROJECT_REF";
    const KEY: &str = "COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY";
    for name in [REQUIRED, PROJECT, KEY] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if std::env::var("PROFILE").as_deref() != Ok("release")
        && std::env::var(REQUIRED).as_deref() != Ok("1")
    {
        return;
    }
    let project = std::env::var(PROJECT).unwrap_or_default();
    let key = std::env::var(KEY).unwrap_or_default();
    let valid_project = project.len() == 20
        && project
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let valid_key = key.strip_prefix("sb_publishable_").is_some_and(|token| {
        (1..=240).contains(&token.len())
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    });
    assert!(valid_project && valid_key,
        "Set {PROJECT} and {KEY} in the release build environment. Learners use their account credentials.");
}

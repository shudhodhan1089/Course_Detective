use std::{fs::File, path::Path};

use tauri::{AppHandle, State};
use tauri_plugin_fs::FsExt;

use crate::{
    library::{
        CaptionFile, CourseDetail, CourseInput, CourseOutline, CourseSummary, LessonCue, Library,
        LibraryError,
    },
    transcript::Format,
};

#[tauri::command]
pub async fn list_courses(library: State<'_, Library>) -> Result<Vec<CourseSummary>, String> {
    let library = library.inner().clone();
    on_database(move || library.list_courses()).await
}

#[tauri::command]
pub async fn create_course(
    app: AppHandle,
    library: State<'_, Library>,
    input: CourseInput,
) -> Result<CourseDetail, String> {
    let library = library.inner().clone();
    on_database(move || {
        let captions = input
            .caption_path
            .as_deref()
            .map(|path| open_captions(&app, path))
            .transpose()?;
        library.create_course(input, captions)
    })
    .await
}

#[tauri::command]
pub async fn get_course(library: State<'_, Library>, id: String) -> Result<CourseDetail, String> {
    let library = library.inner().clone();
    on_database(move || library.get_course(&id)).await
}

#[tauri::command]
pub async fn get_course_outline(
    library: State<'_, Library>,
    course_id: String,
) -> Result<CourseOutline, String> {
    let library = library.inner().clone();
    on_database(move || library.course_outline(&course_id)).await
}

#[tauri::command]
pub async fn set_lesson_completed(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    completed: bool,
) -> Result<CourseDetail, String> {
    let library = library.inner().clone();
    on_database(move || library.set_lesson_completed(&course_id, &lesson_id, completed)).await
}

#[tauri::command]
pub async fn update_course(
    library: State<'_, Library>,
    id: String,
    archived: Option<bool>,
    pinned: Option<bool>,
) -> Result<CourseDetail, String> {
    let library = library.inner().clone();
    on_database(move || library.update_course(&id, archived, pinned)).await
}

#[tauri::command]
pub async fn delete_course(library: State<'_, Library>, id: String) -> Result<(), String> {
    let library = library.inner().clone();
    on_database(move || library.delete_course(&id)).await
}

#[tauri::command]
pub async fn list_lesson_cues(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<Vec<LessonCue>, String> {
    let library = library.inner().clone();
    on_database(move || {
        library.list_lesson_cues(
            &course_id,
            &lesson_id,
            offset.unwrap_or(0),
            limit.unwrap_or(50),
        )
    })
    .await
}

fn open_captions(app: &AppHandle, path: &Path) -> Result<CaptionFile, LibraryError> {
    let scope = app.fs_scope();
    if !path.is_absolute() || !scope.is_allowed(path) {
        return Err("Choose the caption file using the file picker.".into());
    }

    let format = Format::for_path(path)?;
    let unreadable = "The selected caption file is unavailable. Choose it again.";
    let path = path.canonicalize().map_err(|_| unreadable)?;
    if !scope.is_allowed(&path) || !path.is_file() {
        return Err(unreadable.into());
    }

    let file = File::open(path).map_err(|_| unreadable)?;
    if !file.metadata().map_err(|_| unreadable)?.is_file() {
        return Err(unreadable.into());
    }
    Ok(CaptionFile { file, format })
}

async fn on_database<T: Send + 'static>(
    command: impl FnOnce() -> Result<T, LibraryError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(command)
        .await
        .map_err(|_| "The local library operation was interrupted.".to_owned())?
        .map_err(|error| error.to_string())
}

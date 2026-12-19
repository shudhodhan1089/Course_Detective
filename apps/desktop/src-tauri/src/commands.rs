use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::FsExt;

use crate::{
    library::{
        sync_layout::MAX_SYNC_LAYOUT_BYTES, CaptionFile, CourseDetail, CourseExportFormat,
        CourseInput, CourseOutline, CourseSummary, Flashcard, FlashcardRating, LessonCue,
        LessonNote, LessonQuiz, Library, LibraryError, PlacementChapter, PlacementQuiz,
        PlacementResult, QuizGrade, StudyActivity,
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
pub async fn attach_course_captions(
    app: AppHandle,
    library: State<'_, Library>,
    course_id: String,
    caption_path: PathBuf,
) -> Result<CourseDetail, String> {
    let library = library.inner().clone();
    on_database(move || {
        let captions = open_captions(&app, &caption_path)?;
        library.attach_course_captions(&course_id, captions)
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
pub async fn get_study_activity(
    library: State<'_, Library>,
    course_id: String,
) -> Result<StudyActivity, String> {
    let library = library.inner().clone();
    on_database(move || library.study_activity(&course_id)).await
}

#[tauri::command]
pub async fn record_study_time(
    library: State<'_, Library>,
    course_id: String,
    session_id: String,
    elapsed_ms: u64,
) -> Result<(), String> {
    let library = library.inner().clone();
    on_database(move || library.record_study_time(&course_id, &session_id, elapsed_ms)).await
}

#[tauri::command]
pub async fn get_course_placement(
    library: State<'_, Library>,
    course_id: String,
) -> Result<Vec<PlacementChapter>, String> {
    let library = library.inner().clone();
    on_database(move || library.course_placement(&course_id)).await
}

#[tauri::command]
pub async fn get_placement_quiz(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Option<PlacementQuiz>, String> {
    let library = library.inner().clone();
    on_database(move || library.placement_quiz(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn grade_placement_quiz(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    quiz_id: String,
    choices: Vec<u8>,
) -> Result<PlacementResult, String> {
    let library = library.inner().clone();
    on_database(move || library.grade_placement_quiz(&course_id, &lesson_id, &quiz_id, &choices))
        .await
}

#[tauri::command]
pub async fn export_course(
    app: AppHandle,
    library: State<'_, Library>,
    course_id: String,
    format: CourseExportFormat,
) -> Result<Option<String>, String> {
    let library = library.inner().clone();
    on_database(move || {
        let (label, extension) = match format {
            CourseExportFormat::Markdown => ("Markdown", "md"),
            CourseExportFormat::Json => ("JSON", "json"),
        };
        save_course_file(
            &app,
            label,
            extension,
            &format!("CousreDetective-course.{extension}"),
            || library.export_course(&course_id, format),
        )
    })
    .await
}

#[tauri::command]
pub async fn export_sync_layout(
    app: AppHandle,
    library: State<'_, Library>,
    course_id: String,
) -> Result<Option<String>, String> {
    let library = library.inner().clone();
    on_database(move || {
        save_course_file(
            &app,
            "Sync layout",
            "json",
            "CousreDetective-layout.json",
            || library.export_sync_layout(&course_id),
        )
    })
    .await
}

#[tauri::command]
pub async fn import_sync_layout(
    app: AppHandle,
    library: State<'_, Library>,
) -> Result<Option<CourseDetail>, String> {
    let library = library.inner().clone();
    on_database(move || {
        let Some(file) = app
            .dialog()
            .file()
            .set_title("Import sync layout")
            .add_filter("Sync layout", &["json"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = file
            .into_path()
            .map_err(|_| "Choose a local sync layout file.")?;
        let mut data = Vec::new();
        File::open(path)
            .map_err(|_| "Could not open the sync layout.")?
            .take(MAX_SYNC_LAYOUT_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Could not read the sync layout.")?;
        library.import_sync_layout(&data).map(Some)
    })
    .await
}

fn save_course_file(
    app: &AppHandle,
    label: &str,
    extension: &str,
    suggested_name: &str,
    data: impl FnOnce() -> Result<String, LibraryError>,
) -> Result<Option<String>, LibraryError> {
    let Some(destination) = app
        .dialog()
        .file()
        .set_title("Export course")
        .set_file_name(suggested_name)
        .add_filter(label, &[extension])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let destination = destination
        .into_path()
        .map_err(|_| "Choose a local export file.")?;
    if !destination.is_absolute()
        || !destination
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
    {
        return Err(format!("Choose a local .{extension} file.").into());
    }
    let data = data()?;
    write_course_export(&destination, data.as_bytes())?;
    Ok(Some(
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    ))
}

fn write_course_export(destination: &Path, bytes: &[u8]) -> Result<(), LibraryError> {
    let directory = destination.parent().ok_or("Choose a local export file.")?;
    let write_error = "Could not write the course export to the selected folder.";
    let mut pending = tempfile::NamedTempFile::new_in(directory).map_err(|_| write_error)?;
    pending.write_all(bytes).map_err(|_| write_error)?;
    pending.as_file().sync_all().map_err(|_| write_error)?;
    pending.persist_noclobber(destination).map_err(|issue| {
        if issue.error.kind() == std::io::ErrorKind::AlreadyExists {
            "That export filename already exists. Choose a new filename."
        } else {
            write_error
        }
    })?;
    Ok(())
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

#[tauri::command]
pub async fn list_lesson_notes(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Vec<LessonNote>, String> {
    let library = library.inner().clone();
    on_database(move || library.list_lesson_notes(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn create_lesson_note(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<LessonNote, String> {
    let library = library.inner().clone();
    on_database(move || library.create_lesson_note(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn save_lesson_note(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    note_id: String,
    markdown: String,
    timestamp_seconds: Option<f64>,
) -> Result<LessonNote, String> {
    let library = library.inner().clone();
    on_database(move || {
        library.save_lesson_note(
            &course_id,
            &lesson_id,
            &note_id,
            &markdown,
            timestamp_seconds,
        )
    })
    .await
}

#[tauri::command]
pub async fn delete_lesson_note(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    note_id: String,
) -> Result<(), String> {
    let library = library.inner().clone();
    on_database(move || library.delete_lesson_note(&course_id, &lesson_id, &note_id)).await
}

#[tauri::command]
pub async fn list_lesson_flashcards(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Vec<Flashcard>, String> {
    let library = library.inner().clone();
    on_database(move || library.list_lesson_flashcards(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn create_flashcard(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    front: String,
    back: String,
) -> Result<Flashcard, String> {
    let library = library.inner().clone();
    on_database(move || library.create_flashcard(&course_id, &lesson_id, &front, &back)).await
}

#[tauri::command]
pub async fn update_flashcard(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    card_id: String,
    expected_revision: u32,
    front: String,
    back: String,
) -> Result<Flashcard, String> {
    let library = library.inner().clone();
    on_database(move || {
        library.update_flashcard(
            &course_id,
            &lesson_id,
            &card_id,
            expected_revision,
            &front,
            &back,
        )
    })
    .await
}

#[tauri::command]
pub async fn review_flashcard(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    card_id: String,
    expected_revision: u32,
    rating: FlashcardRating,
) -> Result<Flashcard, String> {
    let library = library.inner().clone();
    on_database(move || {
        library.review_flashcard(&course_id, &lesson_id, &card_id, expected_revision, rating)
    })
    .await
}

#[tauri::command]
pub async fn delete_flashcard(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    card_id: String,
) -> Result<(), String> {
    let library = library.inner().clone();
    on_database(move || library.delete_flashcard(&course_id, &lesson_id, &card_id)).await
}

#[tauri::command]
pub async fn get_lesson_quiz(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Option<LessonQuiz>, String> {
    let library = library.inner().clone();
    on_database(move || library.lesson_quiz(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn grade_lesson_quiz(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    quiz_id: String,
    attempt_id: String,
    choices: Vec<u8>,
) -> Result<QuizGrade, String> {
    let library = library.inner().clone();
    on_database(move || {
        library.grade_lesson_quiz(&course_id, &lesson_id, &quiz_id, &attempt_id, &choices)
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

pub(crate) async fn on_database<T: Send + 'static>(
    command: impl FnOnce() -> Result<T, LibraryError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(command)
        .await
        .map_err(|_| "The local library operation was interrupted.".to_owned())?
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn course_export_preserves_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("course.md");
        super::write_course_export(&path, b"# Saved course").unwrap();
        assert!(super::write_course_export(&path, b"replacement").is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"# Saved course");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

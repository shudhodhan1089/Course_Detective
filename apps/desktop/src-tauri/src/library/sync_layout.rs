use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    course_detail, label, youtube_video_id, CourseDetail, Library, Result, MAX_TIMESTAMP_MS, NOW,
};

pub(crate) const MAX_SYNC_LAYOUT_BYTES: usize = 1024 * 1024;
const FORMAT_VERSION: u32 = 1;
const TOO_LARGE: &str = "This course layout exceeds the 1 MiB transfer limit.";
const INVALID_LAYOUT: &str = "This file is not a supported CourseDetective course layout.";
const COLLISION: &str =
    "This layout conflicts with a course or chapter already in the local library.";

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SyncLayout {
    schema_version: u32,
    course_id: String,
    youtube_url: String,
    title: String,
    creator: String,
    chapters: Vec<SyncChapter>,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SyncChapter {
    id: String,
    title: String,
    start_ms: i64,
    end_ms: i64,
}

impl Library {
    pub fn export_sync_layout(&self, course_id: &str) -> Result<String> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let layout = read_layout(&transaction, course_id)?
            .ok_or("That course is no longer in the local library.")?;
        transaction.commit()?;
        let bytes = serde_json::to_string_pretty(&layout).map_err(|_| INVALID_LAYOUT)?;
        if bytes.len() > MAX_SYNC_LAYOUT_BYTES {
            return Err(TOO_LARGE.into());
        }
        Ok(bytes)
    }

    pub fn import_sync_layout(&self, bytes: &[u8]) -> Result<CourseDetail> {
        if bytes.len() > MAX_SYNC_LAYOUT_BYTES {
            return Err(TOO_LARGE.into());
        }
        let layout: SyncLayout = serde_json::from_slice(bytes).map_err(|_| INVALID_LAYOUT)?;
        let video_id = layout.validate()?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

        if let Some(existing) = read_layout(&transaction, &layout.course_id)? {
            if existing != layout {
                return Err(COLLISION.into());
            }
            let detail = course_detail(&transaction, &layout.course_id)?;
            transaction.commit()?;
            return Ok(detail);
        }

        {
            let mut taken = transaction.prepare("SELECT 1 FROM lessons WHERE id = ?1")?;
            for chapter in &layout.chapters {
                if taken
                    .query_row([&chapter.id], |_| Ok(()))
                    .optional()?
                    .is_some()
                {
                    return Err(COLLISION.into());
                }
            }
        }
        transaction.execute(
            &format!("INSERT INTO courses (id, title, created_at, updated_at) VALUES (?1, ?2, {NOW}, {NOW})"),
            params![layout.course_id, layout.title],
        )?;
        transaction.execute(
            "INSERT INTO source_videos (id, course_id, video_id, youtube_url, creator)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                layout.course_id,
                video_id,
                layout.youtube_url,
                layout.creator
            ],
        )?;
        {
            let mut insert = transaction.prepare(
                "INSERT INTO lessons (id, course_id, position, title, start_ms, end_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (position, chapter) in layout.chapters.iter().enumerate() {
                insert.execute(params![
                    chapter.id,
                    layout.course_id,
                    position,
                    chapter.title,
                    chapter.start_ms,
                    chapter.end_ms
                ])?;
            }
        }
        let detail = course_detail(&transaction, &layout.course_id)?;
        transaction.commit()?;
        Ok(detail)
    }
}

impl SyncLayout {
    fn validate(&self) -> Result<String> {
        if self.schema_version != FORMAT_VERSION
            || self.chapters.is_empty()
            || !canonical_uuid(&self.course_id)
        {
            return Err(INVALID_LAYOUT.into());
        }
        let video_id = youtube_video_id(&self.youtube_url)?;
        if self.youtube_url != format!("https://www.youtube.com/watch?v={video_id}") {
            return Err(INVALID_LAYOUT.into());
        }
        if label(&self.title, "a course title")? != self.title
            || label(&self.creator, "the creator's name")? != self.creator
        {
            return Err(INVALID_LAYOUT.into());
        }
        let mut ids = HashSet::new();
        let mut previous_end = 0;
        for chapter in &self.chapters {
            if !canonical_uuid(&chapter.id)
                || chapter.id == self.course_id
                || !ids.insert(&chapter.id)
                || label(&chapter.title, "a chapter title")? != chapter.title
                || chapter.start_ms < previous_end
                || chapter.end_ms <= chapter.start_ms
                || chapter.end_ms > MAX_TIMESTAMP_MS
            {
                return Err(INVALID_LAYOUT.into());
            }
            previous_end = chapter.end_ms;
        }
        Ok(video_id)
    }
}

fn canonical_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

fn read_layout(connection: &Connection, course_id: &str) -> Result<Option<SyncLayout>> {
    let Some((title, creator, youtube_url)) = connection
        .query_row(
            "SELECT c.title, s.creator, s.youtube_url FROM courses c
             JOIN source_videos s ON s.course_id = c.id WHERE c.id = ?1",
            [course_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut select = connection.prepare(
        "SELECT id, title, start_ms, end_ms FROM lessons WHERE course_id = ?1 ORDER BY position",
    )?;
    let chapters = select
        .query_map([course_id], |row| {
            Ok(SyncChapter {
                id: row.get(0)?,
                title: row.get(1)?,
                start_ms: row.get(2)?,
                end_ms: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(SyncLayout {
        schema_version: FORMAT_VERSION,
        course_id: course_id.to_string(),
        title,
        creator,
        youtube_url,
        chapters,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn course(library: &Library) -> CourseDetail {
        let input = serde_json::from_value(serde_json::json!({
            "title": "Sample course", "creator": "Sample creator", "youtubeUrl": "https://youtu.be/M7lc1UVf-VE",
            "chapters": [
                {"title": "First chapter", "startSeconds": 0.123, "endSeconds": 10.321},
                {"title": "Second chapter", "startSeconds": 12, "endSeconds": 24}
            ]
        })).unwrap();
        library.create_course(input, None).unwrap()
    }

    #[test]
    fn transfer_preserves_identity_and_times_without_content_or_completion() {
        let dir = tempfile::tempdir().unwrap();
        let source = Library::initialize(dir.path().join("source.sqlite3")).unwrap();
        let target = Library::initialize(dir.path().join("target.sqlite3")).unwrap();
        let original = course(&source);
        let id = &original.summary.id;
        let first = &original.lessons[0].id;
        source.set_lesson_completed(id, first, true).unwrap();
        let private = serde_json::to_value(source.create_lesson_note(id, first).unwrap()).unwrap();
        source
            .save_lesson_note(
                id,
                first,
                private["id"].as_str().unwrap(),
                "Keep private",
                None,
            )
            .unwrap();

        let file = source.export_sync_layout(id).unwrap();
        assert!(!file.contains("Keep private"));
        assert!(!file.contains("completed"));
        let imported = target.import_sync_layout(file.as_bytes()).unwrap();
        assert_eq!(&imported.summary.id, id);
        assert_eq!(&imported.lessons[0].id, first);
        assert!(!imported.lessons[0].completed);
        assert_eq!(imported.lessons[0].start_seconds, 0.123);
        assert_eq!(imported.lessons[0].end_seconds, 10.321);
        assert_eq!(target.export_sync_layout(id).unwrap(), file);
        target.set_lesson_completed(id, first, true).unwrap();
        assert!(target.import_sync_layout(file.as_bytes()).unwrap().lessons[0].completed);
        assert_eq!(target.list_courses().unwrap().len(), 1);
    }

    #[test]
    fn rejects_conflicting_identity_boundary_and_unknown_fields_without_partial_import() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let original = course(&library);
        let id = &original.summary.id;
        let file = library.export_sync_layout(id).unwrap();
        let mut layout: serde_json::Value = serde_json::from_str(&file).unwrap();
        layout["title"] = "Replacement".into();
        assert!(library
            .import_sync_layout(&serde_json::to_vec(&layout).unwrap())
            .is_err());
        assert_eq!(
            library.get_course(id).unwrap().summary.title,
            "Sample course"
        );
        layout["courseId"] = Uuid::new_v4().to_string().into();
        // Matching an existing chapter on a different course is also refused.
        assert!(library
            .import_sync_layout(&serde_json::to_vec(&layout).unwrap())
            .is_err());
        let new_id = Uuid::new_v4().to_string();
        for chapter in layout["chapters"].as_array_mut().unwrap() {
            chapter["id"] = Uuid::new_v4().to_string().into();
        }
        layout["courseId"] = new_id.clone().into();
        layout["chapters"][1]["startMs"] = 1000.into();
        assert!(library
            .import_sync_layout(&serde_json::to_vec(&layout).unwrap())
            .is_err());
        layout["chapters"][1]["startMs"] = 12000.into();
        layout["notes"] = "unexpected content".into();
        assert!(library
            .import_sync_layout(&serde_json::to_vec(&layout).unwrap())
            .is_err());
        assert!(library.get_course(&new_id).is_err());
        assert_eq!(library.list_courses().unwrap().len(), 1);
    }

    #[test]
    fn importing_the_layout_unlocks_an_already_downloaded_record() {
        let dir = tempfile::tempdir().unwrap();
        let source = Library::initialize(dir.path().join("source.sqlite3")).unwrap();
        let target = Library::initialize(dir.path().join("target.sqlite3")).unwrap();
        let original = course(&source);
        let course_id = &original.summary.id;
        let lesson = &original.lessons[0].id;
        let user = Uuid::new_v4().to_string();
        let project = "https://example.supabase.co";
        target.sync_enable(project, &user, 1).unwrap();
        let result = serde_json::json!({
            "epoch":1, "nextCursor":1, "hasMore":false, "records":[{
                "recordId":lesson, "courseId":course_id, "lessonId":lesson,
                "kind":"progress", "version":1, "cursor":1, "deleted":false,
                "value":{"completed":true}
            }]
        });
        target.sync_pull(project, &user, 1, 0, &result).unwrap();
        assert_eq!(
            target
                .sync_state(project, &user)
                .unwrap()
                .unwrap()
                .unmatched,
            1
        );

        let file = source.export_sync_layout(course_id).unwrap();
        target.import_sync_layout(file.as_bytes()).unwrap();
        let empty_page =
            serde_json::json!({"epoch":1, "nextCursor":1, "hasMore":false, "records":[]});
        target.sync_pull(project, &user, 1, 1, &empty_page).unwrap();
        assert!(target.get_course(course_id).unwrap().lessons[0].completed);
        let state = target.sync_state(project, &user).unwrap().unwrap();
        assert_eq!((state.unmatched, state.pending), (0, 0));
    }
}

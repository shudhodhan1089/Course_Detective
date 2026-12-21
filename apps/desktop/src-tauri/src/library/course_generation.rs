use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::{generation::generation_scope, Library, Result};

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseGenerationProgress {
    pub total: u32,
    pub ready: u32,
    pub next: Option<CourseGenerationChapter>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseGenerationChapter {
    pub lesson_id: String,
    pub title: String,
    pub status: Option<String>,
    pub retry_at: Option<String>,
    pub waiting: bool,
    pub has_job: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_progress: Option<CourseChunkProgress>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseChunkProgress {
    completed: usize,
    total: usize,
}

impl Library {
    pub fn course_generation_progress(
        &self,
        course_id: &str,
        project: &str,
        user: &str,
    ) -> Result<CourseGenerationProgress> {
        let (project, user) = generation_scope(project, user)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let has_captions: bool = transaction
            .query_row(
                "SELECT s.caption_format IS NOT NULL FROM courses c
                 LEFT JOIN source_videos s ON s.course_id = c.id
                 WHERE c.id = ?1",
                [course_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or("That course is no longer in the local library.")?;
        if !has_captions {
            return Err("Course generation needs an authorized caption file.".into());
        }

        let scope = params![course_id, project, user];
        let (total, ready) = transaction.query_row(
            "SELECT count(*), count(CASE WHEN g.status = 'ready' THEN 1 END)
             FROM lessons l LEFT JOIN generation_checkpoints g
             ON g.lesson_id = l.id AND g.project = ?2 AND g.user_id = ?3
             WHERE l.course_id = ?1",
            scope,
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut next = transaction
            .query_row(
                "SELECT l.id, l.title, g.status, g.retry_at,
                        coalesce(julianday(g.retry_at) > julianday('now'), 0),
                        g.job_id IS NOT NULL
                 FROM lessons l LEFT JOIN generation_checkpoints g
                 ON g.lesson_id = l.id AND g.project = ?2 AND g.user_id = ?3
                 WHERE l.course_id = ?1 AND g.status IS NOT 'ready'
                 ORDER BY (g.job_id IS NOT NULL
                           AND g.status IN ('queued', 'generating', 'paused_quota')) DESC,
                          l.position LIMIT 1",
                scope,
                |row| {
                    Ok(CourseGenerationChapter {
                        lesson_id: row.get(0)?,
                        title: row.get(1)?,
                        status: row.get(2)?,
                        retry_at: row.get(3)?,
                        waiting: row.get(4)?,
                        has_job: row.get(5)?,
                        chunk_progress: None,
                    })
                },
            )
            .optional()?;
        transaction.commit()?;
        if let Some(chapter) = &mut next {
            if let Some(progress) =
                self.chunk_status(course_id, &chapter.lesson_id, &project, &user)?
            {
                chapter.waiting = progress.status == "paused";
                chapter.retry_at = progress.retry_at;
                chapter.chunk_progress = Some(CourseChunkProgress {
                    completed: progress.completed,
                    total: progress.total,
                });
            }
        }
        Ok(CourseGenerationProgress { total, ready, next })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use serde_json::{json, Value};
    use uuid::Uuid;

    use super::*;
    use crate::library::{CaptionFile, CourseInput};
    use crate::transcript::Format;

    const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
    const OTHER_PROJECT: &str = "https://bcdefghijklmnopqrstu.supabase.co";
    const USER: &str = "00000000-0000-4000-8000-000000000001";
    const OTHER_USER: &str = "00000000-0000-4000-8000-000000000002";

    fn course_input() -> CourseInput {
        serde_json::from_value(json!({
            "title": "Captioned course",
            "creator": "The creator",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                {"title": "First", "startSeconds": 0, "endSeconds": 1},
                {"title": "Second", "startSeconds": 1, "endSeconds": 2},
                {"title": "Third", "startSeconds": 2, "endSeconds": 3}
            ],
        }))
        .unwrap()
    }

    fn caption_file() -> CaptionFile {
        let mut file = tempfile::tempfile().unwrap();
        write!(
            file,
            "WEBVTT\n\n00:00.000 --> 00:01.000\nOpening\n\n\
             00:01.000 --> 00:02.000\nMiddle\n\n\
             00:02.000 --> 00:03.000\nClosing\n"
        )
        .unwrap();
        file.rewind().unwrap();
        CaptionFile {
            file,
            format: Format::Vtt,
        }
    }

    fn snapshot(
        job_id: &str,
        status: &str,
        attempts: u8,
        retry_at: Option<&str>,
        result: Value,
    ) -> Value {
        json!({
            "id": job_id, "status": status, "attempts": attempts,
            "retryAt": retry_at, "result": result,
        })
    }

    fn draft(library: &Library, course: &str, lesson: &str) -> Value {
        let evidence = library.generation_input(course, lesson).unwrap()["cues"][0]["id"].clone();
        json!({
            "title": "Generated title",
            "summary": "Generated summary",
            "objectives": ["An objective"],
            "sections": [{"heading": "A heading", "body": "A body", "evidenceIds": [evidence]}],
        })
    }

    #[test]
    fn course_progress_resumes_the_active_chapter_and_counts_only_its_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let detail = library
            .create_course(course_input(), Some(caption_file()))
            .unwrap();
        let course = &detail.summary.id;
        let first = &detail.lessons[0].id;
        let second = &detail.lessons[1].id;
        let third = &detail.lessons[2].id;

        let initial = library
            .course_generation_progress(course, PROJECT, USER)
            .unwrap();
        assert_eq!((initial.total, initial.ready), (3, 0));
        assert_eq!(
            initial.next.unwrap(),
            CourseGenerationChapter {
                lesson_id: first.clone(),
                title: "First".to_owned(),
                status: None,
                retry_at: None,
                waiting: false,
                has_job: false,
                chunk_progress: None,
            }
        );
        let checkpoint = library
            .prepare_generation_checkpoint(course, first, PROJECT, USER)
            .unwrap();
        let progress = library
            .course_generation_progress(course, PROJECT, USER)
            .unwrap();
        assert_eq!(progress.next.unwrap().status.as_deref(), Some("queued"));
        library
            .save_generation_checkpoint(
                course,
                first,
                PROJECT,
                USER,
                &checkpoint.idempotency_key,
                &snapshot(
                    &Uuid::new_v4().to_string(),
                    "ready",
                    1,
                    None,
                    draft(&library, course, first),
                ),
            )
            .unwrap();

        // A manual job on the third chapter must finish before a new job can
        // start on the second chapter in the same cloud account.
        let third_checkpoint = library
            .prepare_generation_checkpoint(course, third, PROJECT, USER)
            .unwrap();
        let third_job = Uuid::new_v4().to_string();
        let future_retry = "9999-01-01T00:00:00.000Z";
        library
            .save_generation_checkpoint(
                course,
                third,
                PROJECT,
                USER,
                &third_checkpoint.idempotency_key,
                &snapshot(
                    &third_job,
                    "paused_quota",
                    1,
                    Some(future_retry),
                    Value::Null,
                ),
            )
            .unwrap();
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let after_reopen = reopened
            .course_generation_progress(course, &format!("{PROJECT}/"), USER)
            .unwrap();
        assert_eq!((after_reopen.total, after_reopen.ready), (3, 1));
        assert_eq!(
            after_reopen.next.unwrap(),
            CourseGenerationChapter {
                lesson_id: third.clone(),
                title: "Third".to_owned(),
                status: Some("paused_quota".to_owned()),
                retry_at: Some(future_retry.to_owned()),
                waiting: true,
                has_job: true,
                chunk_progress: None,
            }
        );
        let persisted = reopened
            .prepare_generation_checkpoint(course, third, PROJECT, USER)
            .unwrap();
        assert_eq!(persisted.idempotency_key, third_checkpoint.idempotency_key);
        assert_eq!(persisted.job_id.as_deref(), Some(third_job.as_str()));
        // Simulate capacity returning while keeping the same queued job.
        reopened.connect().unwrap().execute(
            "UPDATE generation_checkpoints SET retry_at='2000-01-01T00:00:00.000Z' WHERE job_id = ?1",
            [&third_job],
        ).unwrap();
        let active = reopened
            .course_generation_progress(course, PROJECT, USER)
            .unwrap()
            .next
            .unwrap();
        assert_eq!(&active.lesson_id, third);
        assert!(active.has_job && !active.waiting);
        reopened
            .save_generation_checkpoint(
                course,
                third,
                PROJECT,
                USER,
                &persisted.idempotency_key,
                &snapshot(
                    &third_job,
                    "ready",
                    2,
                    None,
                    draft(&reopened, course, third),
                ),
            )
            .unwrap();
        let progressed = reopened
            .course_generation_progress(course, PROJECT, USER)
            .unwrap();
        assert_eq!(progressed.ready, 2);
        assert_eq!(&progressed.next.unwrap().lesson_id, second);

        let second_checkpoint = reopened
            .prepare_generation_checkpoint(course, second, PROJECT, USER)
            .unwrap();
        reopened
            .save_generation_checkpoint(
                course,
                second,
                PROJECT,
                USER,
                &second_checkpoint.idempotency_key,
                &snapshot(
                    &Uuid::new_v4().to_string(),
                    "ready",
                    1,
                    None,
                    draft(&reopened, course, second),
                ),
            )
            .unwrap();
        let finished = reopened
            .course_generation_progress(course, PROJECT, USER)
            .unwrap();
        assert_eq!(
            serde_json::to_value(finished).unwrap(),
            json!({"ready": 3, "total": 3, "next": null})
        );

        for (project, user) in [(PROJECT, OTHER_USER), (OTHER_PROJECT, USER)] {
            let isolated = reopened
                .course_generation_progress(course, project, user)
                .unwrap();
            assert_eq!(isolated.ready, 0);
            let next = isolated.next.unwrap();
            assert_eq!(&next.lesson_id, first);
            assert!(next.status.is_none() && !next.has_job);
        }
    }

    #[test]
    fn course_progress_checks_scope_and_requires_captioned_courses() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let without_captions = library.create_course(course_input(), None).unwrap();
        assert!(library
            .course_generation_progress(&without_captions.summary.id, PROJECT, USER)
            .is_err());
        assert!(library
            .course_generation_progress("missing", PROJECT, USER)
            .is_err());
        assert!(library
            .course_generation_progress("missing", "https://example.com", USER)
            .is_err());
    }
}

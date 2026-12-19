use std::io::BufReader;

use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};

use super::{
    chapters::ChapterPlanner, course_detail, CaptionFile, CourseDetail, Library, LibraryError,
    Result, NOW,
};
use crate::transcript;

impl Library {
    pub fn attach_course_captions(
        &self,
        course_id: &str,
        captions: CaptionFile,
    ) -> Result<CourseDetail> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (source_id, has_captions): (String, bool) = transaction
            .query_row(
                "SELECT id, caption_format IS NOT NULL FROM source_videos WHERE course_id = ?1",
                [course_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or("That course is no longer in the library.")?;

        if has_captions {
            return Err("This course already has captions.".into());
        }

        let format = captions.format.as_str();
        insert_captions(&transaction, &source_id, captions, None)?;
        transaction.execute(
            "UPDATE source_videos SET caption_format = ?2 WHERE id = ?1",
            params![source_id, format],
        )?;
        transaction.execute(
            &format!("UPDATE courses SET updated_at = {NOW} WHERE id = ?1"),
            [course_id],
        )?;
        let detail = course_detail(&transaction, course_id)?;
        transaction.commit()?;
        Ok(detail)
    }
}

pub(super) fn insert_captions(
    transaction: &Transaction<'_>,
    source_id: &str,
    track: CaptionFile,
    mut planner: Option<&mut ChapterPlanner>,
) -> Result<()> {
    let mut insert = transaction.prepare(
        "INSERT INTO evidence_cues (source_id, position, original_cue_id, start_ms, end_ms, text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    let mut position = 0_i64;
    transcript::parse::<LibraryError>(BufReader::new(track.file), track.format, |cue| {
        if let Some(planner) = &mut planner {
            planner.push(&cue)?;
        }
        position += 1;
        insert.execute(params![
            source_id,
            position,
            cue.original_id,
            cue.start_ms,
            cue.end_ms,
            cue.text
        ])?;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use super::*;
    use crate::{
        library::{ChapterInput, CourseInput},
        transcript::Format,
    };

    fn captions(contents: &str) -> CaptionFile {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(contents.as_bytes()).unwrap();
        file.rewind().unwrap();
        CaptionFile {
            file,
            format: Format::Srt,
        }
    }

    #[test]
    fn attaching_captions_preserves_chapters_and_rolls_back_malformed_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let course = library
            .create_course(
                CourseInput {
                    title: "Course from a link".into(),
                    creator: "Video creator".into(),
                    youtube_url: "https://youtu.be/M7lc1UVf-VE".into(),
                    chapters: vec![ChapterInput {
                        title: "A saved chapter".into(),
                        start_seconds: 0.0,
                        end_seconds: 12.0,
                    }],
                    plan_from_captions: false,
                    caption_path: None,
                },
                None,
            )
            .unwrap();
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        library
            .set_lesson_completed(course_id, lesson_id, true)
            .unwrap();
        let note = library.create_lesson_note(course_id, lesson_id).unwrap();

        let valid = "1\n00:00:00,000 --> 00:00:01,000\nHello there.\n";
        let malformed = format!("{valid}\n2\n00:00:02,000 --> bad\nThis cue must fail.\n");
        assert!(library
            .attach_course_captions(course_id, captions(&malformed))
            .is_err());
        assert!(!library.get_course(course_id).unwrap().has_captions);
        assert!(library
            .list_lesson_cues(course_id, lesson_id, 0, 25)
            .unwrap()
            .is_empty());

        let attached = library
            .attach_course_captions(course_id, captions(valid))
            .unwrap();
        assert!(attached.has_captions);
        assert_eq!(attached.lessons[0].id, *lesson_id);
        assert_eq!(attached.lessons[0].title, "A saved chapter");
        assert_eq!(attached.lessons[0].end_seconds, 12.0);
        assert!(attached.lessons[0].completed);

        let reopened = Library::initialize(path).unwrap();
        assert!(reopened.get_course(course_id).unwrap().has_captions);
        assert_eq!(
            reopened.list_lesson_notes(course_id, lesson_id).unwrap(),
            [note]
        );
        assert_eq!(
            reopened
                .attach_course_captions(course_id, captions(valid))
                .unwrap_err()
                .to_string(),
            "This course already has captions."
        );
        let cues = reopened
            .list_lesson_cues(course_id, lesson_id, 0, 25)
            .unwrap();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Hello there.");
    }
}

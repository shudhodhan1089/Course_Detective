use serde::Serialize;

use super::{seconds, Library, Result};

#[derive(Debug, Serialize)]
pub struct CourseOutline {
    entries: Vec<OutlineEntry>,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum OutlineEntry {
    Topic {
        title: String,
        chapters: Vec<OutlineChapter>,
    },
    Gap {
        start_seconds: f64,
        end_seconds: f64,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutlineChapter {
    lesson_id: String,
    title: String,
    start_seconds: f64,
    end_seconds: f64,
    summary: Option<String>,
    section_headings: Vec<String>,
}

impl Library {
    pub fn course_outline(&self, course_id: &str) -> Result<CourseOutline> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM courses WHERE id = ?1)",
            [course_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err("That course is no longer in the local library.".into());
        }

        // Match the draft panel's ready-draft selection. Project only the fields
        // used by the outline so lesson text and transcripts never cross IPC.
        let mut statement = transaction.prepare(
            "SELECT l.id, coalesce(json_extract(d.result, '$.title'), l.title),
                    l.start_ms, l.end_ms, json_extract(d.result, '$.summary'),
                    (
                        SELECT json_group_array(json_extract(value, '$.heading') ORDER BY key)
                        FROM json_each(d.result, '$.sections')
                    )
             FROM lessons l
             LEFT JOIN generation_checkpoints d ON d.rowid = (
                 SELECT c.rowid FROM generation_checkpoints c
                 WHERE c.lesson_id = l.id AND c.status = 'ready'
                 ORDER BY c.updated_at DESC, c.rowid DESC LIMIT 1
             )
             WHERE l.course_id = ?1 ORDER BY l.position",
        )?;
        let mut rows = statement.query([course_id])?;
        let mut entries = Vec::new();
        let mut previous_end = None::<i64>;
        while let Some(row) = rows.next()? {
            let start_ms: i64 = row.get(2)?;
            let end_ms: i64 = row.get(3)?;
            if let Some(end) = previous_end.filter(|end| *end < start_ms) {
                entries.push(OutlineEntry::Gap {
                    start_seconds: seconds(end),
                    end_seconds: seconds(start_ms),
                });
            }
            previous_end = Some(previous_end.map_or(end_ms, |end| end.max(end_ms)));

            let headings: String = row.get(5)?;
            let chapter = OutlineChapter {
                lesson_id: row.get(0)?,
                title: row.get(1)?,
                start_seconds: seconds(start_ms),
                end_seconds: seconds(end_ms),
                summary: row.get(4)?,
                section_headings: serde_json::from_str(&headings)
                    .map_err(|_| "The saved outline headings could not be read.")?,
            };
            push_chapter(&mut entries, chapter);
        }
        Ok(CourseOutline { entries })
    }
}

fn push_chapter(entries: &mut Vec<OutlineEntry>, chapter: OutlineChapter) {
    if let Some(OutlineEntry::Topic { title, chapters }) = entries.last_mut() {
        let topic_pending = chapters[0].summary.is_none();
        let same_topic = if chapter.summary.is_none() {
            topic_pending
        } else {
            !topic_pending && equivalent_titles(title, &chapter.title)
        };
        if same_topic {
            chapters.push(chapter);
            return;
        }
    }
    let title = if chapter.summary.is_some() {
        chapter.title.clone()
    } else {
        "Chapters awaiting drafts".to_owned()
    };
    entries.push(OutlineEntry::Topic {
        title,
        chapters: vec![chapter],
    });
}

fn equivalent_titles(left: &str, right: &str) -> bool {
    fn normalize(title: &str) -> String {
        title
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ")
    }
    let left = normalize(left);
    !left.is_empty() && left == normalize(right)
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use serde_json::{json, Value};
    use uuid::Uuid;

    use super::*;
    use crate::{
        library::{CaptionFile, CourseInput},
        transcript::Format,
    };

    const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
    const USER: &str = "00000000-0000-4000-8000-000000000001";

    fn save_draft(library: &Library, course: &str, lesson: &str, user: &str, title: &str) {
        let checkpoint = library
            .prepare_generation_checkpoint(course, lesson, PROJECT, user)
            .unwrap();
        let input = library.generation_input(course, lesson).unwrap();
        let evidence = input["cues"][0]["id"].clone();
        let result = json!({
            "title": title,
            "summary": format!("Study {title}"),
            "objectives": ["An objective"],
            "sections": [
                {"heading": "Introduction", "body": "Outline must omit this body.", "evidenceIds": [evidence]},
                {"heading": "Details", "body": "More text", "evidenceIds": [evidence]}
            ],
        });
        let snapshot = json!({
            "id": Uuid::new_v4().to_string(), "status": "ready", "attempts": 1,
            "retryAt": null, "result": result,
        });
        library
            .save_generation_checkpoint(
                course,
                lesson,
                PROJECT,
                user,
                &checkpoint.idempotency_key,
                &snapshot,
            )
            .unwrap();
    }

    fn outline(library: &Library, course: &str) -> Value {
        serde_json::to_value(library.course_outline(course).unwrap()).unwrap()
    }

    #[test]
    fn builds_the_outline_from_saved_drafts_in_chapter_order_and_retains_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let spans = [0, 1, 2, 3, 5, 6, 8];
        let chapters: Vec<_> = spans
            .iter()
            .enumerate()
            .map(|(index, start)| {
                json!({
                    "title": format!("Manual {}", index + 1),
                    "startSeconds": start, "endSeconds": start + 1,
                })
            })
            .collect();
        let input: CourseInput = serde_json::from_value(json!({
            "title": "Course", "creator": "Teacher",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": chapters,
        }))
        .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        writeln!(file, "WEBVTT\n").unwrap();
        for start in spans {
            writeln!(
                file,
                "00:{start:02}.000 --> 00:{:02}.000\nCaption\n",
                start + 1
            )
            .unwrap();
        }
        file.rewind().unwrap();
        let course = library
            .create_course(
                input,
                Some(CaptionFile {
                    file,
                    format: Format::Vtt,
                }),
            )
            .unwrap();
        let id = &course.summary.id;
        let lesson = |index: usize| course.lessons[index].id.as_str();

        let initial = outline(&library, id);
        assert_eq!(initial["entries"][0]["title"], "Chapters awaiting drafts");
        assert_eq!(initial["entries"][0]["chapters"][1]["title"], "Manual 2");
        assert!(initial["entries"][0]["chapters"][1]["summary"].is_null());
        assert_eq!(
            initial["entries"][0]["chapters"][1]["sectionHeadings"],
            json!([])
        );
        assert_eq!(
            initial["entries"][1],
            json!({"kind":"gap", "startSeconds":4.0, "endSeconds":5.0})
        );

        save_draft(&library, id, lesson(0), USER, "Cell Structure");
        // An older ready record and a newer rowid for the same chapter have
        // identical timestamps. The outline must choose the same row as the draft panel.
        save_draft(&library, id, lesson(1), USER, "Previous Draft");
        save_draft(
            &library,
            id,
            lesson(1),
            "00000000-0000-4000-8000-000000000002",
            "cell structure!",
        );
        library.connect().unwrap().execute(
            "UPDATE generation_checkpoints SET updated_at = '2026-01-01T00:00:00Z' WHERE lesson_id = ?1",
            [lesson(1)],
        ).unwrap();
        assert_eq!(
            library
                .latest_generation_draft(id, lesson(1))
                .unwrap()
                .unwrap()["title"],
            "cell structure!"
        );
        save_draft(&library, id, lesson(4), USER, "Cell Structure");
        save_draft(&library, id, lesson(5), USER, "Laboratory Safety");
        save_draft(&library, id, lesson(6), USER, "Laboratory Safety");
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let actual = outline(&reopened, id);
        let entries = actual["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 7);
        assert_eq!(
            entries[0],
            json!({
                "kind": "topic", "title": "Cell Structure", "chapters": [
                    {"lessonId":lesson(0), "title":"Cell Structure", "startSeconds":0.0, "endSeconds":1.0,
                     "summary":"Study Cell Structure", "sectionHeadings":["Introduction", "Details"]},
                    {"lessonId":lesson(1), "title":"cell structure!", "startSeconds":1.0, "endSeconds":2.0,
                     "summary":"Study cell structure!", "sectionHeadings":["Introduction", "Details"]}
                ],
            })
        );
        assert_eq!(entries[1]["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(entries[1]["chapters"][0]["lessonId"], lesson(2));
        assert_eq!(entries[2], initial["entries"][1]);
        assert_eq!(entries[3]["chapters"][0]["lessonId"], lesson(4));
        assert_eq!(entries[4]["chapters"][0]["lessonId"], lesson(5));
        assert_eq!(
            entries[5],
            json!({"kind":"gap", "startSeconds":7.0, "endSeconds":8.0})
        );
        assert_eq!(entries[6]["title"], "Laboratory Safety");
        assert_eq!(entries[6]["chapters"][0]["lessonId"], lesson(6));
        assert!(reopened.course_outline("missing course").is_err());
    }
}

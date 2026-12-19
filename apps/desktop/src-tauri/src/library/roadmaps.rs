use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

use crate::commands::on_database;

use super::{label, Library, Result, NOW};

const MAX_COURSES: usize = 60;
const EDIT_CONFLICT: &str = "This roadmap changed. Reopen it before saving.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoadmapInput {
    id: String,
    revision: Option<u32>,
    title: String,
    items: Vec<RoadmapItemInput>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoadmapItemInput {
    course_id: String,
    prerequisites: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Roadmap {
    id: String,
    title: String,
    revision: u32,
    items: Vec<RoadmapItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RoadmapItem {
    course_id: String,
    title: String,
    lesson_count: u32,
    completed_lessons: u32,
    prerequisites: Vec<String>,
}

#[tauri::command]
pub async fn list_roadmaps(
    library: State<'_, Library>,
) -> std::result::Result<Vec<Roadmap>, String> {
    let library = library.inner().clone();
    on_database(move || library.list_roadmaps()).await
}

#[tauri::command]
pub async fn save_roadmap(
    library: State<'_, Library>,
    input: RoadmapInput,
) -> std::result::Result<Roadmap, String> {
    let library = library.inner().clone();
    on_database(move || library.save_roadmap(input)).await
}

#[tauri::command]
pub async fn delete_roadmap(
    library: State<'_, Library>,
    id: String,
    revision: u32,
) -> std::result::Result<(), String> {
    let library = library.inner().clone();
    on_database(move || library.delete_roadmap(&id, revision)).await
}

impl Library {
    fn list_roadmaps(&self) -> Result<Vec<Roadmap>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let mut list = transaction
            .prepare("SELECT id, title, revision FROM roadmaps ORDER BY updated_at DESC, id")?;
        let rows = list.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.map(|row| {
            let (id, title, revision) = row?;
            read_roadmap(&transaction, id, title, revision)
        })
        .collect()
    }

    fn save_roadmap(&self, mut input: RoadmapInput) -> Result<Roadmap> {
        if Uuid::parse_str(&input.id).is_err() {
            return Err("This roadmap has an invalid identifier.".into());
        }
        let title = label(&input.title, "a roadmap title")?;
        canonicalize_items(&mut input.items)?;

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for item in &input.items {
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM courses WHERE id = ?1)",
                [&item.course_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err("A course in this roadmap was removed from the library.".into());
            }
        }

        let existing = transaction
            .query_row(
                "SELECT title, revision FROM roadmaps WHERE id = ?1",
                [&input.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
            )
            .optional()?;
        let revision = match existing {
            Some((stored_title, revision)) => {
                let current = read_roadmap(&transaction, input.id.clone(), stored_title, revision)?;
                if matches_input(&current, title, &input.items) {
                    return Ok(current);
                }
                if input.revision != Some(revision) {
                    return Err(EDIT_CONFLICT.into());
                }
                let revision = revision.checked_add(1).ok_or(EDIT_CONFLICT)?;
                transaction.execute(
                    &format!(
                        "UPDATE roadmaps SET title = ?2, revision = ?3, updated_at = {NOW} WHERE id = ?1"
                    ),
                    params![input.id, title, revision],
                )?;
                transaction.execute(
                    "DELETE FROM roadmap_items WHERE roadmap_id = ?1",
                    [&input.id],
                )?;
                revision
            }
            None => {
                if input.revision.is_some() {
                    return Err("This roadmap was deleted.".into());
                }
                transaction.execute(
                    &format!("INSERT INTO roadmaps (id, title, revision, updated_at) VALUES (?1, ?2, 1, {NOW})"),
                    params![input.id, title],
                )?;
                1
            }
        };
        {
            let mut entries = transaction.prepare(
                "INSERT INTO roadmap_items (roadmap_id, course_id, position) VALUES (?1, ?2, ?3)",
            )?;
            let mut prerequisites = transaction.prepare(
                "INSERT INTO roadmap_prerequisites (roadmap_id, course_id, required_course_id) VALUES (?1, ?2, ?3)",
            )?;
            for (position, item) in input.items.iter().enumerate() {
                entries.execute(params![input.id, item.course_id, position])?;
                for required_course in &item.prerequisites {
                    prerequisites.execute(params![input.id, item.course_id, required_course])?;
                }
            }
        }
        let roadmap = read_roadmap(&transaction, input.id, title.to_owned(), revision)?;
        transaction.commit()?;
        Ok(roadmap)
    }

    fn delete_roadmap(&self, id: &str, revision: u32) -> Result<()> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = transaction.execute(
            "DELETE FROM roadmaps WHERE id = ?1 AND revision = ?2",
            params![id, revision],
        )?;
        if removed == 0
            && transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM roadmaps WHERE id = ?1)",
                [id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(EDIT_CONFLICT.into());
        }
        transaction.commit()?;
        Ok(())
    }
}

fn canonicalize_items(items: &mut [RoadmapItemInput]) -> Result<()> {
    if items.is_empty() || items.len() > MAX_COURSES {
        return Err(format!("Add between 1 and {MAX_COURSES} courses.").into());
    }
    let mut seen = HashSet::new();
    for item in items {
        if seen.contains(item.course_id.as_str()) {
            return Err("Each course can appear once in this roadmap.".into());
        }
        item.prerequisites.sort_unstable();
        if item.prerequisites.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("A prerequisite can appear once per course.".into());
        }
        if item
            .prerequisites
            .iter()
            .any(|required| !seen.contains(required.as_str()))
        {
            return Err("Put the required courses before the course that depends on them.".into());
        }
        seen.insert(item.course_id.as_str());
    }
    Ok(())
}

fn matches_input(roadmap: &Roadmap, title: &str, items: &[RoadmapItemInput]) -> bool {
    roadmap.title == title
        && roadmap.items.len() == items.len()
        && roadmap.items.iter().zip(items).all(|(stored, input)| {
            stored.course_id == input.course_id && stored.prerequisites == input.prerequisites
        })
}

fn read_roadmap(
    connection: &Connection,
    id: String,
    title: String,
    revision: u32,
) -> Result<Roadmap> {
    let mut entries = connection.prepare(
        "SELECT i.course_id, c.title, COUNT(l.id), COALESCE(SUM(p.completed), 0)
         FROM roadmap_items i
         JOIN courses c ON c.id = i.course_id
         LEFT JOIN lessons l ON l.course_id = i.course_id
         LEFT JOIN progress p ON p.lesson_id = l.id
         WHERE i.roadmap_id = ?1
         GROUP BY i.course_id, i.position, c.title
         ORDER BY i.position",
    )?;
    let mut dependencies = connection.prepare(
        "SELECT required_course_id FROM roadmap_prerequisites
         WHERE roadmap_id = ?1 AND course_id = ?2 ORDER BY required_course_id",
    )?;
    let mut items = entries
        .query_map([&id], |row| {
            Ok(RoadmapItem {
                course_id: row.get(0)?,
                title: row.get(1)?,
                lesson_count: row.get(2)?,
                completed_lessons: row.get(3)?,
                prerequisites: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for item in &mut items {
        item.prerequisites = dependencies
            .query_map(params![id, item.course_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(Roadmap {
        id,
        title,
        revision,
        items,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::library::CourseDetail;

    fn course(library: &Library, title: &str) -> CourseDetail {
        library
            .create_course(
                serde_json::from_value(json!({
                    "title": title,
                    "creator": "Example creator",
                    "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
                    "chapters": [{"title": "Study", "startSeconds": 0, "endSeconds": 30}]
                }))
                .unwrap(),
                None,
            )
            .unwrap()
    }

    fn entry(course: &CourseDetail, prerequisites: &[&CourseDetail]) -> Value {
        json!({
            "courseId": course.summary.id,
            "prerequisites": prerequisites.iter().map(|course| &course.summary.id).collect::<Vec<_>>()
        })
    }

    fn input(id: &str, revision: Option<u32>, title: &str, items: &[Value]) -> RoadmapInput {
        serde_json::from_value(
            json!({"id": id, "title": title, "revision": revision, "items": items}),
        )
        .unwrap()
    }

    #[test]
    fn preserves_order_and_reads_real_progress_after_reopen() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let first = course(&library, "Foundations");
        let second = course(&library, "Intermediate");
        let third = course(&library, "Advanced");
        let id = Uuid::new_v4().to_string();
        let items = [
            entry(&first, &[]),
            entry(&second, &[]),
            entry(&third, &[&first, &second]),
        ];
        let saved = library
            .save_roadmap(input(&id, None, "My roadmap", &items))
            .unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(saved.items[2].prerequisites.len(), 2);
        assert_eq!(saved.items[0].completed_lessons, 0);

        library
            .set_lesson_completed(&first.summary.id, &first.lessons[0].id, true)
            .unwrap();
        let reopened = Library::initialize(path).unwrap();
        let roadmaps = reopened.list_roadmaps().unwrap();
        assert_eq!(roadmaps.len(), 1);
        assert_eq!(roadmaps[0].items[0].completed_lessons, 1);
        assert_eq!(roadmaps[0].items[1].title, "Intermediate");
        assert_eq!(roadmaps[0].items[2].title, "Advanced");

        reopened.delete_course(&first.summary.id).unwrap();
        let after_delete = reopened.list_roadmaps().unwrap();
        assert_eq!(after_delete[0].items.len(), 2);
        assert_eq!(
            after_delete[0].items[1].prerequisites,
            vec![second.summary.id.clone()]
        );
        reopened.delete_roadmap(&id, saved.revision).unwrap();
        assert!(reopened.list_roadmaps().unwrap().is_empty());
        assert!(reopened.get_course(&third.summary.id).is_ok());
    }

    #[test]
    fn rejects_cycles_and_stale_revisions_without_partial_changes() {
        let temporary = tempfile::tempdir().unwrap();
        let library = Library::initialize(temporary.path().join("library.sqlite3")).unwrap();
        let first = course(&library, "Foundations");
        let second = course(&library, "Intermediate");
        let id = Uuid::new_v4().to_string();
        let items = [entry(&first, &[]), entry(&second, &[&first])];
        let saved = library
            .save_roadmap(input(&id, None, "First title", &items))
            .unwrap();
        let same_create = library
            .save_roadmap(input(&id, None, "First title", &items))
            .unwrap();
        assert_eq!(same_create.revision, saved.revision);
        assert!(library
            .save_roadmap(input(
                &id,
                Some(saved.revision),
                "Cycle",
                &[entry(&first, &[&second]), entry(&second, &[&first])],
            ))
            .is_err());
        assert!(library
            .save_roadmap(input(
                &id,
                Some(saved.revision),
                "Duplicate",
                &[entry(&first, &[]), entry(&first, &[])],
            ))
            .is_err());
        assert_eq!(library.list_roadmaps().unwrap()[0].title, "First title");
        let reordered = [entry(&second, &[]), entry(&first, &[&second])];
        let changed = library
            .save_roadmap(input(&id, Some(saved.revision), "Updated", &reordered))
            .unwrap();
        assert_eq!(changed.items[0].course_id, second.summary.id);
        assert_eq!(changed.revision, saved.revision + 1);
        assert!(library
            .save_roadmap(input(&id, Some(saved.revision), "Stale", &items))
            .is_err());
        assert!(library.delete_roadmap(&id, saved.revision).is_err());
        assert_eq!(library.list_roadmaps().unwrap()[0].title, "Updated");
    }
}

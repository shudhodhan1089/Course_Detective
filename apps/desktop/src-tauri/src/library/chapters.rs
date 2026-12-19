use crate::transcript::Cue;

use super::{
    generation::{evidence_text, MAX_CUE_BYTES, MAX_CUE_COUNT, MAX_EVIDENCE_BYTES, MAX_SEGMENT_MS},
    Result,
};

const CHAPTER_SPAN_MS: i64 = MAX_SEGMENT_MS / 2;
// Leave room for the source envelope. Each cue also needs room for its ID and times.
const CHAPTER_BUDGET: usize = MAX_EVIDENCE_BYTES - 4 * 1024;
const CUE_OVERHEAD: usize = 128;
const MAX_CHAPTERS: usize = 4_096;

struct CueCost {
    end_ms: i64,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct ChapterPlanner {
    spans: Vec<(i64, i64)>,
    start_ms: Option<i64>,
    end_ms: i64,
    cues: Vec<CueCost>,
    bytes: usize,
}

impl ChapterPlanner {
    pub(super) fn push(&mut self, cue: &Cue) -> Result<()> {
        let text = evidence_text(&cue.text, MAX_CUE_BYTES).ok_or(
            "A caption is too large or contains unsupported text. Edit it or add manual chapters.",
        )?;
        let bytes = serde_json::to_string(text)
            .expect("strings serialize to JSON")
            .len()
            + CUE_OVERHEAD;

        while let Some(start_ms) = self.start_ms {
            let boundary = start_ms + CHAPTER_SPAN_MS;
            if cue.start_ms < boundary {
                break;
            }
            self.commit_span(boundary)?;
        }

        if !self.has_room(bytes) && self.start_ms.is_some_and(|start| cue.start_ms > start) {
            self.commit_span(cue.start_ms)?;
        }
        if !self.has_room(bytes) {
            return Err("Too many caption cues overlap at one timestamp. Edit the caption file to plan chapters.".into());
        }

        self.start_ms.get_or_insert(cue.start_ms);
        self.end_ms = self.end_ms.max(cue.end_ms);
        self.bytes += bytes;
        self.cues.push(CueCost {
            end_ms: cue.end_ms,
            bytes,
        });
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Vec<(i64, i64)>> {
        while let Some(start_ms) = self.start_ms {
            self.commit_span(start_ms + CHAPTER_SPAN_MS)?;
        }
        Ok(self.spans)
    }

    fn has_room(&self, bytes: usize) -> bool {
        self.cues.len() < MAX_CUE_COUNT && self.bytes + bytes <= CHAPTER_BUDGET
    }

    fn commit_span(&mut self, boundary: i64) -> Result<()> {
        if self.spans.len() == MAX_CHAPTERS {
            return Err(
                "The caption file needs more than 4,096 chapters. Split it into smaller courses."
                    .into(),
            );
        }
        let start_ms = self.start_ms.expect("chapter has caption cues");
        self.spans.push((start_ms, self.end_ms.min(boundary)));

        // A cue crossing a cut supplies evidence to both adjacent spans. The
        // normal generation query keeps its ID and clips it to each span.
        self.cues.retain(|cue| cue.end_ms > boundary);
        self.bytes = self.cues.iter().map(|cue| cue.bytes).sum();
        if self.cues.is_empty() {
            self.start_ms = None;
            self.end_ms = 0;
        } else {
            self.start_ms = Some(boundary);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_short_and_long_sources_with_bounded_windows() {
        for minutes in [10, 120, 600, 6_000] {
            check_duration(minutes * 60_000);
        }
    }

    fn check_duration(duration_ms: i64) {
        let mut planner = ChapterPlanner::default();
        let mut cue = Cue {
            original_id: None,
            start_ms: 0,
            end_ms: 1_000,
            text: String::from("A short caption."),
        };
        for second in 0..duration_ms / 1_000 {
            cue.start_ms = second * 1_000;
            cue.end_ms = cue.start_ms + 1_000;
            planner.push(&cue).unwrap();
            assert!(planner.bytes <= CHAPTER_BUDGET);
            assert!(planner.cues.len() <= MAX_CUE_COUNT);
        }
        let spans = planner.finish().unwrap();
        assert_eq!(spans.first().unwrap().0, 0);
        assert_eq!(spans.last().unwrap().1, duration_ms);
        assert!(spans.windows(2).all(|pair| pair[0].1 == pair[1].0));
        assert!(spans
            .iter()
            .all(|(start, end)| end - start <= CHAPTER_SPAN_MS));
    }
}

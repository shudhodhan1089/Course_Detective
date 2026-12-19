use std::io::{BufRead, Read};
use std::path::Path;

const MAX_BLOCK_BYTES: usize = 32 * 1024;
pub const MAX_TIMESTAMP_MS: i64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Srt,
    Vtt,
}

impl Format {
    pub fn for_path(path: &Path) -> Result<Self, &'static str> {
        match path.extension().and_then(|part| part.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("srt") => Ok(Self::Srt),
            Some(ext) if ext.eq_ignore_ascii_case("vtt") => Ok(Self::Vtt),
            _ => Err("Choose a caption file with an .srt or .vtt extension."),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cue {
    pub original_id: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

// Keep at most one cue (or metadata block) in memory. The caller stages cues until EOF.
pub fn parse<E>(
    mut reader: impl BufRead,
    format: Format,
    mut save: impl FnMut(Cue) -> Result<(), E>,
) -> Result<(), E>
where
    E: From<String>,
{
    let mut bytes = Vec::new();
    let mut block = Vec::new();
    let mut block_bytes = 0;
    let mut first_line = true;
    let mut first_block = true;
    let mut previous_start = 0;
    let mut count = 0;
    let mut block_number = 0;

    loop {
        bytes.clear();
        let read = (&mut reader)
            .take((MAX_BLOCK_BYTES + 1) as u64)
            .read_until(b'\n', &mut bytes)
            .map_err(|_| String::from("The caption file could not be read."))?;
        let eof = read == 0;
        let line = std::str::from_utf8(&bytes)
            .map_err(|_| String::from("The caption file must be UTF-8 text."))?
            .trim_end_matches(['\r', '\n']);
        let line = if first_line {
            first_line = false;
            line.strip_prefix('\u{feff}').unwrap_or(line)
        } else {
            line
        };
        if read > MAX_BLOCK_BYTES || block_bytes + line.len() > MAX_BLOCK_BYTES {
            return Err(String::from("A caption block exceeds 32 KiB.").into());
        }
        if !line.trim().is_empty() {
            block_bytes += line.len() + 1;
            block.push(line.to_owned());
            continue;
        }

        if let Some(label) = block.first() {
            if first_block && format == Format::Vtt {
                let valid_header = label == "WEBVTT"
                    || label
                        .strip_prefix("WEBVTT")
                        .is_some_and(|rest| rest.starts_with([' ', '\t']));
                if !valid_header || block.iter().any(|line| line.contains("-->")) {
                    return Err(String::from("The WebVTT header is missing or invalid.").into());
                }
            } else if format != Format::Vtt || !is_vtt_metadata(label) {
                block_number += 1;
                let cue = parse_block(&block, format).ok_or_else(|| {
                    format!("Caption cue {block_number} has an invalid header or timestamp.")
                })?;
                if cue.start_ms < previous_start {
                    return Err(format!("Caption cue {block_number} is out of order.").into());
                }
                previous_start = cue.start_ms;
                if !cue.text.is_empty() {
                    save(cue)?;
                    count += 1;
                }
            }
            first_block = false;
        }
        block.clear();
        block_bytes = 0;
        if eof {
            break;
        }
    }

    if count == 0 {
        return Err(String::from("The caption file has no usable cues.").into());
    }
    Ok(())
}

fn is_vtt_metadata(label: &str) -> bool {
    matches!(label, "NOTE" | "STYLE" | "REGION")
        || label
            .strip_prefix("NOTE")
            .is_some_and(|rest| rest.starts_with([' ', '\t']))
}

fn parse_block(lines: &[String], format: Format) -> Option<Cue> {
    let timing_index = usize::from(!lines.first()?.contains("-->"));
    if format == Format::Srt && (timing_index != 1 || !ascii_digits(&lines[0])) {
        return None;
    }

    let mut parts = lines.get(timing_index)?.split_ascii_whitespace();
    let start_ms = timestamp(parts.next()?, format)?;
    if parts.next()? != "-->" {
        return None;
    }
    let end_ms = timestamp(parts.next()?, format)?;
    if end_ms <= start_ms {
        return None;
    }

    Some(Cue {
        original_id: (timing_index == 1).then(|| lines[0].clone()),
        start_ms,
        end_ms,
        text: lines.get(timing_index + 1..)?.join("\n").trim().to_owned(),
    })
}

fn ascii_digits(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
}

fn timestamp(value: &str, format: Format) -> Option<i64> {
    let delimiter = if format == Format::Vtt { '.' } else { ',' };
    let (time, fraction) = value.split_once(delimiter)?;
    if fraction.len() != 3 || !ascii_digits(fraction) {
        return None;
    }
    let mut components = time.rsplit(':');
    let seconds = short_component(components.next()?)?;
    let minutes = short_component(components.next()?)?;
    let hours = match components.next() {
        Some(hours) if hours.len() >= 2 && ascii_digits(hours) => hours.parse::<i64>().ok()?,
        None if format == Format::Vtt => 0,
        _ => return None,
    };
    if components.next().is_some() {
        return None;
    }
    let result = hours
        .checked_mul(3_600_000)?
        .checked_add(minutes * 60_000 + seconds * 1_000 + fraction.parse::<i64>().ok()?)?;
    (result <= MAX_TIMESTAMP_MS).then_some(result)
}

fn short_component(part: &str) -> Option<i64> {
    if part.len() != 2 || !ascii_digits(part) {
        return None;
    }
    let value = part.parse().ok()?;
    (value < 60).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    #[test]
    fn reads_authorized_fixtures_incrementally() {
        let fixtures = [
            (
                include_bytes!("../../../../tests/fixtures/authorized.srt").as_slice(),
                Format::Srt,
            ),
            (
                include_bytes!("../../../../tests/fixtures/authorized.vtt").as_slice(),
                Format::Vtt,
            ),
        ];
        for (fixture, format) in fixtures {
            let mut count = 0;
            parse(BufReader::with_capacity(8, fixture), format, |cue| {
                count += 1;
                assert!(cue.end_ms > cue.start_ms);
                assert!(!cue.text.is_empty());
                Ok::<(), String>(())
            })
            .unwrap();
            assert!(count > 0);
        }
    }

    #[test]
    fn skips_empty_cues_and_preserves_overlap_and_provenance() {
        let input = "\u{feff}WEBVTT\r\n\r\nNOTE attribution\r\n\r\none\r\n00:00.200 --> 00:02.000 align:start\r\nfirst\r\n\r\n00:01.000 --> 00:04.000\r\n\r\n00:01.500 --> 00:03.000\r\noverlap\r\n";
        let mut cues = Vec::new();
        parse(Cursor::new(input), Format::Vtt, |cue| {
            cues.push(cue);
            Ok::<(), String>(())
        })
        .unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].original_id.as_deref(), Some("one"));
        assert_eq!(cues[0].start_ms, 200);
        assert_eq!(cues[1].start_ms, 1_500);
    }

    #[test]
    fn rejects_invalid_utf8_and_unbounded_cues() {
        for input in [vec![0xff], vec![b'a'; MAX_BLOCK_BYTES + 1]] {
            assert!(parse(Cursor::new(input), Format::Srt, |_| Ok::<(), String>(())).is_err());
        }
    }

    #[test]
    fn streams_release_transcript_lengths_and_accepts_cues_beyond_one_hundred_hours() {
        for total_minutes in [10, 120, 600, 6_001] {
            let time = |minutes: i64| format!("{:02}:{:02}:00.000", minutes / 60, minutes % 60);
            let mut contents = String::from("WEBVTT\n\n");
            for minute in 0..total_minutes {
                contents.push_str(&format!(
                    "{} --> {}\nTopic\n\n",
                    time(minute),
                    time(minute + 1)
                ));
            }
            let mut count = 0;
            parse(
                BufReader::with_capacity(8, Cursor::new(contents)),
                Format::Vtt,
                |cue| {
                    assert_eq!(cue.start_ms, count * 60_000);
                    count += 1;
                    assert_eq!(cue.end_ms, count * 60_000);
                    Ok::<(), String>(())
                },
            )
            .unwrap();
            assert_eq!(count, total_minutes);
        }
    }
}

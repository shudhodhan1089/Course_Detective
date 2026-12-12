import { createReadStream } from 'node:fs';
import { createInterface } from 'node:readline';

const vttTimestamp = /^(?:(\d{2,}):)?([0-5]\d):([0-5]\d)\.(\d{3})$/u;
const srtTimestamp = /^(\d{2,}):([0-5]\d):([0-5]\d),(\d{3})$/u;

function milliseconds(value, format) {
  const match = (format === 'vtt' ? vttTimestamp : srtTimestamp).exec(value);
  if (!match) return NaN;
  const [, hours = '0', minutes, seconds, fraction] = match;
  return ((Number(hours) * 60 + Number(minutes)) * 60 + Number(seconds)) * 1000 + Number(fraction);
}

function parseCue(lines, format, sourceId, sequence) {
  const timingIndex = lines[0].includes('-->') ? 0 : 1;
  const timing = /^(\S+)[ \t]+-->[ \t]+(\S+)(?:[ \t]+.+)?$/u.exec(lines[timingIndex] ?? '');
  if (!timing || (format === 'srt' && (timingIndex !== 1 || !/^\d+$/u.test(lines[0])))) {
    throw new Error('Invalid cue header or timing line');
  }
  const startMs = milliseconds(timing[1], format);
  const endMs = milliseconds(timing[2], format);
  const text = lines.slice(timingIndex + 1).join('\n').trim();
  if (!Number.isSafeInteger(startMs) || !Number.isSafeInteger(endMs) || endMs <= startMs) {
    throw new Error('Invalid cue range');
  }
  return {
    id: `${sourceId}:${sequence}`,
    sourceId,
    startMs,
    endMs,
    text,
    originalCueId: timingIndex ? lines[0] : null,
  };
}

async function* blocks(lines) {
  let block = [];
  for await (const line of lines) {
    if (line.trim()) {
      block.push(line);
    } else if (block.length) {
      yield block;
      block = [];
    }
  }
  if (block.length) yield block;
}

// A caller must stage cues and commit only after this iterator finishes successfully.
// Cue text is untrusted plain text. Ownership and permission are confirmed by the caller.
export async function* readTranscript(path, { format, sourceId, durationMs }) {
  if (format !== 'srt' && format !== 'vtt') throw new Error('Expected SRT or WebVTT');
  if (typeof sourceId !== 'string' || !sourceId.trim()) throw new Error('Source ID is required');
  if (durationMs !== undefined && (!Number.isSafeInteger(durationMs) || durationMs <= 0)) {
    throw new Error('Expected a positive source duration in milliseconds');
  }

  const input = createReadStream(path, { encoding: 'utf8' });
  const lines = createInterface({ input, crlfDelay: Infinity });
  let first = true;
  let count = 0;
  let blockNumber = 0;
  let previousStart = 0;
  try {
    for await (const block of blocks(lines)) {
      if (first) {
        first = false;
        block[0] = block[0].replace(/^\uFEFF/u, '');
        if (format === 'vtt') {
          if (!/^WEBVTT(?:[ \t].*)?$/u.test(block[0]) || block.some(line => line.includes('-->'))) {
            throw new Error('Invalid WebVTT header');
          }
          continue;
        }
      }
      if (format === 'vtt' && /^(?:NOTE(?:[ \t]|$)|(?:STYLE|REGION)$)/u.test(block[0])) continue;
      blockNumber++;
      let cue;
      try {
        cue = parseCue(block, format, sourceId, count + 1);
        if (cue.startMs < previousStart || (durationMs !== undefined && cue.endMs > durationMs)) {
          throw new Error('Cue is out of order or outside source duration');
        }
      } catch (error) {
        throw new Error(`Cue ${blockNumber}: ${error.message}`, { cause: error });
      }
      previousStart = cue.startMs;
      if (!cue.text) continue;
      count++;
      yield cue;
    }
    if (!count) throw new Error('No transcript cues found');
  } finally {
    lines.close();
    input.destroy();
  }
}

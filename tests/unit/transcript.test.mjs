import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createWriteStream } from 'node:fs';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { readTranscript } from '../../execution/ingestion/transcript.mjs';

const sourceId = 'phase0-original-fixture';

async function collect(path, format, durationMs) {
  return Array.fromAsync(readTranscript(path, { format, sourceId, durationMs }));
}

for (const format of ['srt', 'vtt']) {
  test(`imports original ${format} evidence, including overlap and source IDs`, async () => {
    const fixture = new URL(`../fixtures/authorized.${format}`, import.meta.url);
    const cues = await collect(fixture, format, 7000);
    assert.deepEqual(cues, [{
      id: `${sourceId}:1`,
      sourceId,
      startMs: 2000,
      endMs: 4500,
      text: 'Keep a field notebook.',
      originalCueId: format === 'srt' ? '1' : 'route-start',
    }, {
      id: `${sourceId}:2`,
      sourceId,
      startMs: 4000,
      endMs: 7000,
      text: 'Date each observation.\nRecord the route.',
      originalCueId: format === 'srt' ? '2' : 'observation',
    }]);
    await assert.rejects(collect(fixture, format, 6999), /outside source duration/);
  });
}

test('rejects invalid timestamps, reversed ranges, descending order, missing cues, and missing files', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'cousredetective-ingest-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const path = join(dir, 'invalid.vtt');
  const inputs = [
    ['WEBVTT\n\n00:60.000 --> 01:01.000\nInvalid', /cue range/i],
    ['WEBVTT\n\n00:03.000 --> 00:02.000\nInvalid', /cue range/i],
    ['WEBVTT\n\n00:03.000 --> 00:04.000\nFirst\n\n00:02.000 --> 00:03.000\nSecond', /out of order/],
    ['WEBVTT\n\nNOTE Comment only', /No transcript cues/],
  ];
  for (const [content, expected] of inputs) {
    await writeFile(path, content);
    await assert.rejects(collect(path, 'vtt'), expected);
  }
  await assert.rejects(collect(join(dir, 'missing.vtt'), 'vtt'), { code: 'ENOENT' });
});

test('skips empty caption blocks after validating their timestamps', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'cousredetective-empty-cues-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const path = join(dir, 'export.srt');
  await writeFile(path, [
    '1\n00:00:00,000 --> 00:00:01,000',
    '2\n00:00:02,000 --> 00:00:03,000\nSpoken information.',
    '3\n00:00:04,000 --> 00:00:05,000',
  ].join('\n\n'));
  const cues = await collect(path, 'srt', 5000);
  assert.equal(cues.length, 1);
  assert.equal(cues[0].originalCueId, '2');
  assert.equal(cues[0].startMs, 2000);
  await assert.rejects(collect(path, 'srt', 4999), /Cue 3: .*outside source duration/);
  await writeFile(path, '1\n00:00:00,000 --> 00:00:01,000');
  await assert.rejects(collect(path, 'srt', 1000), /No transcript cues/);
});

test('streams a synthetic 100-hour transcript in one-second cues', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'cousredetective-long-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const path = join(dir, '100-hours.vtt');
  const file = createWriteStream(path);
  file.write('WEBVTT\n\n');
  const time = second => {
    const fields = [Math.floor(second / 3600), Math.floor(second / 60) % 60, second % 60];
    return fields.map(value => String(value).padStart(2, '0')).join(':') + '.000';
  };
  const seconds = 100 * 3600;
  for (let index = 0; index < seconds; index++) {
    if (!file.write(`${time(index)} --> ${time(index + 1)}\nOriginal synthetic cue.\n\n`)) {
      await once(file, 'drain');
    }
  }
  file.end();
  await once(file, 'finish');

  let position = 0;
  for await (const cue of readTranscript(path, { format: 'vtt', sourceId, durationMs: seconds * 1000 })) {
    assert.equal(cue.startMs, position++ * 1000);
  }
  assert.equal(position, seconds);
});

import assert from 'node:assert/strict';
import test from 'node:test';
import { probeYouTube } from '../../execution/phase0/check-gemini-youtube.mjs';

const input = {
  url: 'https://www.youtube.com/watch?v=abcdefghijk',
  duration: 45,
  questions: ['What is the first keyword?', 'What number is spoken next?', 'What color is mentioned?'],
  apiKey: 'test-placeholder',
  billingUnlinked: true,
};

const answers = [
  { answer: 'Cedar', seconds: 4 },
  { answer: 'Sixteen', seconds: 22.5 },
  { answer: '', seconds: null },
];

function responseFor(answers) {
  return Response.json({ steps: [{ type: 'model_output', content: [
    { type: 'text', text: JSON.stringify({ answers }) },
  ] }] });
}

test('the probe submits a video attachment and leaves accuracy for playback review', async () => {
  const result = await probeYouTube(input, async (url, request) => {
    assert.equal(url, 'https://generativelanguage.googleapis.com/v1beta/interactions');
    assert.equal(request.redirect, 'error');
    const body = JSON.parse(request.body);
    assert.equal(body.model, 'gemini-3.5-flash-lite');
    assert.equal(body.store, false);
    assert.deepEqual(body.input[0], { type: 'video', uri: input.url });
    assert.doesNotMatch(body.input[1].text, /Cedar|Sixteen|https:/);
    return responseFor(answers);
  });
  assert.equal(result.state, 'review-playback');
  assert.deepEqual(result.answers, answers);
});

test('the probe requires an unlinked Free key and a canonical short clip', async () => {
  const send = () => assert.fail('No request should be made');
  assert.equal((await probeYouTube({ ...input, billingUnlinked: false }, send)).state, 'blocked');
  assert.equal((await probeYouTube({ ...input, apiKey: '' }, send)).state, 'blocked');
  assert.equal((await probeYouTube({ ...input, url: `${input.url}&list=playlist` }, send)).state, 'invalid');
  assert.equal((await probeYouTube({ ...input, duration: 121 }, send)).state, 'invalid');
});

test('the probe stops on quota and rejects a citation beyond playback', async () => {
  let calls = 0;
  const quota = await probeYouTube(input, async () => {
    calls += 1;
    return new Response(null, { status: 429 });
  });
  assert.deepEqual(quota, { state: 'quota', status: 429 });
  assert.equal(calls, 1);
  const invalid = await probeYouTube(input, async () => responseFor([
    { answer: 'Cedar', seconds: 45 }, ...answers.slice(1),
  ]));
  assert.equal(invalid.state, 'invalid-response');
});

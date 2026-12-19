import { pathToFileURL } from 'node:url';

const model = 'gemini-3.5-flash-lite';
const watchUrl = /^https:\/\/www\.youtube\.com\/watch\?v=[A-Za-z0-9_-]{11}$/;

export async function probeYouTube({ url, duration, questions, apiKey, billingUnlinked }, send = fetch) {
  if (!billingUnlinked || !apiKey?.trim()) {
    return { state: 'blocked', reason: 'Verify that billing is unlinked and supply a Free project key.' };
  }
  if (!watchUrl.test(url) || !Number.isInteger(duration) || duration < 1 || duration > 120 ||
      questions.length !== 3 || questions.some(question => !question.trim() || question.length > 200)) {
    return { state: 'invalid', reason: 'Supply a canonical watch URL, verified duration (1–120 seconds), and three short questions.' };
  }

  const response = await send('https://generativelanguage.googleapis.com/v1beta/interactions', {
    method: 'POST',
    redirect: 'error',
    signal: AbortSignal.timeout(45_000),
    headers: { 'content-type': 'application/json', 'x-goog-api-key': apiKey, 'Api-Revision': '2026-05-20' },
    body: JSON.stringify({
      model,
      store: false,
      generation_config: { max_output_tokens: 1024 },
      input: [
        { type: 'video', uri: url },
        { type: 'text', text: [
          'Answer the three questions in order using only audible speech in the attached video.',
          'Keep each answer short and provide the absolute playback time in seconds when the supporting speech begins.',
          'If the speech does not substantiate the answer, return an empty answer and null seconds. Never guess.',
          ...questions.map((question, index) => `${index + 1}. ${question}`),
        ].join('\n') },
      ],
      response_format: {
        type: 'text',
        mime_type: 'application/json',
        schema: {
          type: 'object',
          required: ['answers'],
          properties: {
            answers: {
              type: 'array', minItems: 3, maxItems: 3,
              items: {
                type: 'object', required: ['answer', 'seconds'],
                properties: { answer: { type: 'string' }, seconds: { type: ['number', 'null'] } },
              },
            },
          },
        },
      },
    }),
  });
  if (!response.ok) {
    return { state: response.status === 429 ? 'quota' : 'http-error', status: response.status };
  }

  const interaction = await response.json();
  const output = interaction.steps?.findLast(step => step.type === 'model_output');
  const content = output?.content?.filter(part => part.type === 'text').map(part => part.text).join('');
  const { answers } = JSON.parse(content || '{}');
  if (!Array.isArray(answers) || answers.length !== questions.length || answers.some(result => {
    if (typeof result?.answer !== 'string' || result.answer.length > 320) return true;
    if (!result.answer.trim()) return result.seconds !== null;
    return !Number.isFinite(result.seconds) || result.seconds < 0 || result.seconds >= duration;
  })) {
    return { state: 'invalid-response' };
  }
  return { state: 'review-playback', model, answers };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [flag, url, duration, ...questions] = process.argv.slice(2);
  try {
    const result = await probeYouTube({
      url, duration: Number(duration), questions,
      apiKey: process.env.COUSREDETECTIVE_GEMINI_SMOKE_KEY,
      billingUnlinked: flag === '--billing-unlinked',
    });
    console.log(JSON.stringify(result, null, 2));
    process.exitCode = result.state === 'review-playback' ? 0 : 1;
  } catch {
    console.error('The Gemini request or structured response failed. Check connectivity and provider access.');
    process.exitCode = 1;
  }
}

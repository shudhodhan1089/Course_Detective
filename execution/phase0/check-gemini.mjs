const model = 'gemini-3.5-flash-lite';

async function check() {
  const apiKey = process.env.COUSREDETECTIVE_GEMINI_SMOKE_KEY;
  // const apiKey = "AQ.Ab8RN6LtsO5BC-5hn83GSKyljQnLPo91mp5I3IoJ9PlReMPFfg";
  if (process.argv[2] !== '--billing-unlinked' || !apiKey) {
    console.error('Verify the project is on Free with billing unlinked, then supply a temporary process key and --billing-unlinked.');
    return 2;
  }

  const response = await fetch(
    `https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent`,
    {
      method: 'POST',
      redirect: 'error',
      signal: AbortSignal.timeout(20000),
      headers: {
        'content-type': 'application/json',
        'x-goog-api-key': apiKey,
      },
      body: JSON.stringify({
        contents: [{ parts: [{ text: 'Return one word that names the color of a clear daytime sky.' }] }],
        generationConfig: {
          maxOutputTokens: 128,
          responseMimeType: 'application/json',
          responseJsonSchema: {
            type: 'object',
            required: ['color'],
            properties: { color: { type: 'string', enum: ['blue'] } },
          },
        },
      }),
    },
  );
  if (!response.ok) {
    const retry = response.headers.get('retry-after');
    console.error(`Gemini ${response.status}${retry ? `; Retry-After: ${retry}` : ''}`);
    return 1;
  }

  const data = await response.json();
  const output = data.candidates?.[0]?.content?.parts?.find(part => !part.thought)?.text;
  const result = JSON.parse(output ?? 'null');
  if (result?.color !== 'blue' || Object.keys(result).length !== 1) {
    throw new Error('Unexpected structured output');
  }
  console.log(`PASS ${model} returned the requested structured result`);
  return 0;
}

try {
  process.exitCode = await check();
} catch {
  console.error('Gemini request or structured-output validation failed. Check project access and connectivity.');
  process.exitCode = 1;
}

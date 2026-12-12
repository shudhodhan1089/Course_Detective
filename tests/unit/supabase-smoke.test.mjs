import assert from 'node:assert/strict';
import test from 'node:test';
import { verifySupabaseAuth } from '../../execution/phase0/check-supabase.mjs';

const settings = {
  project: 'abcdefghijklmnopqrst',
  key: 'sb_publishable_example',
  email: 'test@example.invalid',
  password: 'example-password',
};

test('the smoke check sends credentials only to the fixed project and closes the test session', async () => {
  const expected = [
    ['/auth/v1/user', 'GET', null, new Response(null, { status: 401 })],
    ['/auth/v1/token?grant_type=password', 'POST', null, Response.json({
      access_token: 'test-access-token', user: { id: 'test-user' },
    })],
    ['/auth/v1/user', 'GET', 'Bearer test-access-token', Response.json({ id: 'test-user' })],
    ['/auth/v1/logout?scope=local', 'POST', 'Bearer test-access-token', new Response(null, { status: 204 })],
  ];
  await verifySupabaseAuth(settings, async (url, options) => {
    const [path, method, token, response] = expected.shift();
    assert.equal(url, `https://${settings.project}.supabase.co${path}`);
    assert.equal(options.method ?? 'GET', method);
    assert.equal(options.headers.apikey, settings.key);
    assert.equal(options.headers.authorization ?? null, token);
    assert.equal(options.redirect, 'error');
    if (path.includes('/token')) {
      assert.deepEqual(JSON.parse(options.body), { email: settings.email, password: settings.password });
    } else {
      assert.equal(options.body, undefined);
    }
    return response;
  });
  assert.equal(expected.length, 0);
});

test('the smoke check rejects a custom origin, secret key, or unexpected anonymous access', async () => {
  const noRequest = () => assert.fail('Invalid configuration must be rejected before contacting the network');
  await assert.rejects(verifySupabaseAuth({ ...settings, project: 'https://example.invalid' }, noRequest), /project reference/);
  await assert.rejects(verifySupabaseAuth({ ...settings, key: 'sb_secret_example' }, noRequest), /publishable key/);
  let calls = 0;
  await assert.rejects(verifySupabaseAuth(settings, async () => {
    calls++;
    return Response.json({ user: 'unexpected' });
  }), /reject a request without a token/);
  assert.equal(calls, 1);
});

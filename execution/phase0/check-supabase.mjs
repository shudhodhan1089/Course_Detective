import { pathToFileURL } from 'node:url';

export async function verifySupabaseAuth({ project, key, email, password }, request = fetch) {
  if (!/^[a-z0-9]{20}$/u.test(project ?? '') || !/^sb_publishable_[A-Za-z0-9_-]+$/u.test(key ?? '')
      || !email || !password) {
    throw new Error('Supply the project reference, publishable key, and dedicated test user credentials.');
  }

  const origin = `https://${project}.supabase.co`;
  const headers = { apikey: key };
  const requestAuth = (path, options = {}) => request(origin + '/auth/v1' + path, {
    ...options,
    redirect: 'error',
    signal: AbortSignal.timeout(15000),
  });
  try {
    const anonymous = await requestAuth('/user', { headers });
    if (anonymous.status !== 401) {
      throw new Error(`Expected Auth to reject a request without a token (HTTP ${anonymous.status}).`);
    }

    const signIn = await requestAuth('/token?grant_type=password', {
      method: 'POST',
      headers: { ...headers, 'content-type': 'application/json' },
      body: JSON.stringify({ email, password }),
    });
    if (!signIn.ok) throw new Error(`Supabase test sign-in failed (HTTP ${signIn.status}).`);
    const session = await signIn.json();
    if (!session.access_token || !session.user?.id) throw new Error('Supabase returned an incomplete session.');

    const authenticatedHeaders = { ...headers, authorization: `Bearer ${session.access_token}` };
    try {
      const currentUser = await requestAuth('/user', { headers: authenticatedHeaders });
      if (!currentUser.ok) throw new Error(`Supabase verification failed (HTTP ${currentUser.status}).`);
      if ((await currentUser.json()).id !== session.user.id) {
        throw new Error('Supabase returned a different user from the authenticated session.');
      }
    } finally {
      const signOut = await requestAuth('/logout?scope=local', {
        method: 'POST',
        headers: authenticatedHeaders,
      });
      if (!signOut.ok) throw new Error(`Could not close the test session (HTTP ${signOut.status}).`);
    }
  } catch (error) {
    if (error instanceof TypeError || error.name === 'TimeoutError' || error instanceof SyntaxError) {
      throw new Error('Supabase connectivity or response validation failed.');
    }
    throw error;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (process.argv[2] !== '--free-project') {
      throw new Error('Verify the project organization is on Supabase Free, then rerun with --free-project.');
    }
    await verifySupabaseAuth({
      project: process.env.COUSREDETECTIVE_SUPABASE_REF,
      key: process.env.COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY,
      email: process.env.COUSREDETECTIVE_SUPABASE_TEST_EMAIL,
      password: process.env.COUSREDETECTIVE_SUPABASE_TEST_PASSWORD,
    });
    console.log('PASS Supabase accepted the test sign-in, identified the user, rejected anonymous access, and closed the test session.');
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

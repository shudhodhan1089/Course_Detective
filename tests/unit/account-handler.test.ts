import assert from "node:assert/strict";
import test from "node:test";
import { accountHandler } from "../../supabase/functions/account/handler.ts";

const user = "52ea4602-586e-4224-b3fe-b35561b1b58b";
const base = "https://example.invalid/functions/v1/account";

test("activity is read-only on GET and deletion uses only the authenticated account", async () => {
  const calls: unknown[] = [];
  const handle = accountHandler({
    authenticate: async (token) => token === "valid" ? user : null,
    activity: async (id, touch) => {
      calls.push({ id, touch });
      return { status: touch ? "active" : "expiring" };
    },
    requestDeletion: async (id) => {
      calls.push({ delete: id });
      return { status: "deletion_pending" };
    },
  });
  const headers = { authorization: "Bearer valid" };
  assert.equal(
    (await handle(new Request(`${base}/activity`, { headers }))).status,
    200,
  );
  assert.equal(
    (await handle(new Request(`${base}/activity`, { method: "POST", headers })))
      .status,
    200,
  );
  assert.equal(
    (await handle(
      new Request(`${base}/activity`, {
        method: "POST",
        headers,
        body: new Uint8Array(),
      }),
    )).status,
    200,
  );
  const deletion = await handle(
    new Request(base, { method: "DELETE", headers, body: new Uint8Array() }),
  );
  assert.equal(deletion.status, 202);
  assert.equal(deletion.headers.get("cache-control"), "no-store");
  assert.deepEqual(await deletion.json(), { status: "deletion_pending" });
  assert.deepEqual(calls, [{ id: user, touch: false }, {
    id: user,
    touch: true,
  }, {
    id: user,
    touch: true,
  }, { delete: user }]);
});

test("account routes reject anonymous and caller-supplied identities", async () => {
  const handle = accountHandler({
    authenticate: async () => null,
    activity: async () => assert.fail("anonymous activity"),
    requestDeletion: async () => assert.fail("anonymous deletion"),
  });
  assert.equal((await handle(new Request(`${base}/activity`))).status, 401);
  const headers = { authorization: "Bearer bogus" };
  assert.equal(
    (await handle(new Request(base, { method: "DELETE", headers }))).status,
    401,
  );
  assert.equal(
    (await handle(
      new Request(base, {
        method: "DELETE",
        headers: { ...headers, "content-length": "0" },
        body: JSON.stringify({ user }),
      }),
    )).status,
    400,
  );
  assert.equal(
    (await handle(
      new Request(`${base}/activity`, { method: "DELETE", headers }),
    )).status,
    405,
  );
});

import { generationProjectGateway } from "../generation/gateway.ts";
import { accountHandler } from "./handler.ts";

const project = generationProjectGateway((name) => Deno.env.get(name));
const handler = project
  ? accountHandler({
    authenticate: project.authenticate,
    activity: (user, touch) =>
      project.rpc("account_activity", { p_user_id: user, p_touch: touch }),
    requestDeletion: (user) =>
      project.rpc("request_account_deletion", { p_user_id: user }),
  })
  : () =>
    Response.json({ error: { code: "ACCOUNT_UNAVAILABLE" } }, {
      status: 503,
      headers: { "cache-control": "no-store" },
    });

Deno.serve(handler);

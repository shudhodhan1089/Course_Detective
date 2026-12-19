import { generationProjectGateway } from "../generation/gateway.ts";
import { syncHandler } from "./handler.ts";

const project = generationProjectGateway((name) => Deno.env.get(name));
const handler = project
  ? syncHandler({
    authenticate: project.authenticate,
    enable: (userId, epoch) =>
      project.rpc("enable_sync", { p_user_id: userId, p_epoch: epoch }),
    push: (userId, epoch, mutations) =>
      project.rpc("push_sync", {
        p_user_id: userId,
        p_epoch: epoch,
        p_mutations: mutations,
      }),
    pull: (userId, epoch, cursor, limit) =>
      project.rpc("pull_sync", {
        p_user_id: userId,
        p_epoch: epoch,
        p_cursor: cursor,
        p_limit: limit,
      }),
  })
  : () =>
    Response.json({ error: { code: "SYNC_UNAVAILABLE" } }, {
      status: 503,
      headers: { "cache-control": "no-store" },
    });

Deno.serve(handler);

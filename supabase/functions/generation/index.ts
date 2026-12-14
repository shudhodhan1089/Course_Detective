import { generationGateway } from "./gateway.ts";
import { generationHandler } from "./handler.ts";

const dependencies = generationGateway((name) => Deno.env.get(name));
const handler = dependencies ? generationHandler(dependencies) : null;

Deno.serve((request) =>
  handler ? handler(request) : Response.json(
    { error: { code: "GENERATION_DISABLED" } },
    { status: 503, headers: { "cache-control": "no-store" } },
  )
);

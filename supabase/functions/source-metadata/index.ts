import { sourceMetadataHandler } from "./handler.ts";

Deno.serve(
  sourceMetadataHandler(Deno.env.get("COUSREDETECTIVE_YOUTUBE_API_KEY")),
);

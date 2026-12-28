import { extension, http } from "./weir.mjs";

const WORDS = { waiting: "Waiting for you", failed: "Failed", done: "Done" };

extension({
  async "notify:post"({ config, event, dry_run }) {
    const text = `${WORDS[event.kind] ?? event.kind}: ${event.title} (${event.pipeline})`;
    if (dry_run) return { would_send: text };
    await http(config.url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ [config.field]: text }),
    });
    return {};
  },
});

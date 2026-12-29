// @ts-check
import { http, start } from "./weir.mjs";

const WORDS = { waiting: "Waiting for you", failed: "Failed", done: "Done" };

/** @type {import("./weir.mjs").Notifier} */
const post = {
  async notify({ config, event, dry_run }) {
    const text = `${WORDS[event.kind] ?? event.kind}: ${event.title} (${event.pipeline})`;
    if (dry_run) return { would_send: text };
    await http(config.url, { json: { [config.field]: text } });
  },
};

start({ notifiers: { post } });

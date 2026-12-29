// @ts-check
import { start } from "./weir.mjs";

/** @type {import("./weir.mjs").Trigger} */
const item = {
  // Called every few minutes. Emit everything you see: Weir starts one run for each id, once.
  async poll({ config, settings, secrets, cursor, emit, log }) {
    log(`Looking at ${config.list}`);
    emit({ id: "example-1", data: { title: "Example", text: "What should be done" } });
    return { cursor }; // comes back as `cursor` the next time
  },
};

start({ triggers: { item } });

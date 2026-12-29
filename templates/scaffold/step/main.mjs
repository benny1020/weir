// @ts-check
import { start } from "./weir.mjs";

/** @type {import("./weir.mjs").Step} */
const greet = {
  // Called when it is this step's turn. `dry_run` is true in a test run: change nothing outside then.
  async run({ config, settings, secrets, dry_run, run, context, log }) {
    log(`Run ${context.run_id}, attempt ${context.attempt}`);
    return { output: { text: `Hello, ${config.name}` } };
  },
};

start({ steps: { greet } });

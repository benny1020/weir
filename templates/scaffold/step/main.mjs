import { extension } from "./weir.mjs";

extension({
  // Called when it is this step's turn. `dry_run` is true in a test run: change nothing outside then.
  async "run:greet"({ config, dry_run, context, log }) {
    log(`Run ${context.run_id}, attempt ${context.attempt}`);
    return { output: { text: `Hello, ${config.name}` } };
  },
});

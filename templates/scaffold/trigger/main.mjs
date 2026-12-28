import { extension } from "./weir.mjs";

extension({
  // Called every few minutes. Emit everything you see: Weir starts one run for each id, once.
  async "poll:item"({ config, secrets, cursor, emit, log }) {
    log(`Looking at ${config.list}`);
    emit({ id: "example-1", data: { title: "Example", text: "What should be done" } });
    return { cursor };   // comes back as `cursor` the next time
  },
});

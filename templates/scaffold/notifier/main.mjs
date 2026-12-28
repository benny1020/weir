import { extension } from "./weir.mjs";

extension({
  // `event.kind` is waiting, failed or done.
  async "notify:send"({ config, event, log }) {
    log(`${event.kind} for ${config.to}: ${event.title}`);
    return {};
  },
});

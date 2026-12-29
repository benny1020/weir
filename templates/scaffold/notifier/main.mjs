// @ts-check
import { start } from "./weir.mjs";

/** @type {import("./weir.mjs").Notifier} */
const send = {
  // `event.kind` is waiting, failed or done.
  async notify({ config, settings, secrets, event, log }) {
    log(`${event.kind} for ${config.to}: ${event.title}`);
  },
};

start({ notifiers: { send } });

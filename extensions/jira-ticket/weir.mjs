// The whole Weir extension kit for Node: one file, no packages to install.
//
//   import { extension } from "./weir.mjs";
//   extension({ async "poll:ticket"({ config, secrets, cursor, emit, log }) { … } });
//
// A handler gets the settings a person filled in and returns the result.
// Throw an Error to fail. Add `retry` to it when trying again may help.
import { createInterface } from "node:readline";

const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");

/** The outside is not ready yet. Weir calls again after this many seconds. */
export class Wait {
  constructor(seconds, reason = "") {
    this.seconds = seconds;
    this.reason = reason;
  }
}
/** An error that is worth another try, such as a dropped connection. */
export const retry = (message) =>
  Object.assign(new Error(message), { retry: true });

/** fetch() that turns bad answers into readable errors. */
export async function http(url, options = {}) {
  let response;
  try {
    response = await fetch(url, {
      signal: AbortSignal.timeout(30_000),
      ...options,
    });
  } catch (error) {
    throw retry(
      `${new URL(url).host} did not answer: ${error.cause?.code ?? error.message}`,
    );
  }
  const text = await response.text();
  let body = text;
  try {
    body = JSON.parse(text);
  } catch {
    /* not JSON */
  }
  if (!response.ok)
    throw Object.assign(
      new Error(
        `${new URL(url).host} answered ${response.status}: ${text.slice(0, 300)}`,
      ),
      { retry: response.status === 429 || response.status >= 500 },
    );
  return body;
}

export function extension(handlers) {
  const lines = createInterface({ input: process.stdin });
  // Anything printed by accident must not look like an answer.
  console.log = (...parts) =>
    send({
      log: parts
        .map((p) => (typeof p === "string" ? p : JSON.stringify(p)))
        .join(" "),
    });
  const stop = new AbortController();
  lines.on("line", async (line) => {
    const { id, method, params, cancel } = JSON.parse(line);
    if (cancel) {
      stop.abort();
      process.exit(1);
    }
    try {
      const handler = handlers[method];
      if (!handler) throw new Error(`this extension has no "${method}"`);
      const result = await handler({
        ...params,
        signal: stop.signal,
        emit: (event) => {
          if (!event?.id)
            throw new Error("an event needs an id that is the same every time");
          send({ emit: { id: String(event.id), data: event.data ?? {} } });
        },
        log: (text) => send({ log: String(text) }),
      });
      if (result instanceof Wait)
        send({ id, wait: { seconds: result.seconds, reason: result.reason } });
      else send({ id, result: result ?? {} });
    } catch (error) {
      send({
        id,
        error: { message: error.message, retry: error.retry === true },
      });
    }
    process.stdout.write("", () => process.exit(0));
  });
}

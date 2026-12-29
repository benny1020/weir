import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import test from "node:test";
import { fileURLToPath } from "node:url";

/** Asks the extension the way Weir does: one line in, lines out. */
const ask = (site) =>
  new Promise((resolve) => {
    const main = fileURLToPath(new URL("../jira-ticket/main.mjs", import.meta.url));
    const p = spawn(process.execPath, [main], { stdio: ["pipe", "pipe", "ignore"] });
    let out = "";
    p.stdout.on("data", (d) => (out += d));
    p.on("close", () =>
      resolve(
        out
          .trim()
          .split("\n")
          .map((l) => JSON.parse(l)),
      ),
    );
    const config = { site, project: "ORDER", status: "Ready" };
    const params = { config, secrets: { JIRA_TOKEN: "a-token" }, cursor: null, dry_run: false };
    p.stdin.end(`${JSON.stringify({ id: 1, method: "poll:ticket", params })}\n`);
  });

test("the token only goes where nobody can read along", async () => {
  const heard = [];
  const server = createServer((req, res) => {
    heard.push(req.headers.authorization);
    const status = { name: "Ready" };
    res.end(JSON.stringify({ issues: [{ key: "ORDER-1", fields: { status, summary: "Refund", description: "" } }] }));
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  try {
    const good = await ask(`http://127.0.0.1:${port}/`);
    assert.ok(JSON.stringify(good).includes("ORDER-1:Ready"), JSON.stringify(good));
    assert.deepEqual(heard, ["Bearer a-token"]);
    for (const bad of [
      "http://jira.example.com",
      `http://localhost.evil.example:${port}`,
      `http://jira.example.com@127.0.0.1:${port}`,
      "ftp://jira.example.com",
    ])
      assert.match(JSON.stringify(await ask(bad)), /has to start with https|no name and no password/, bad);
    assert.equal(heard.length, 1, "the token went somewhere else");
  } finally {
    server.close();
  }
});

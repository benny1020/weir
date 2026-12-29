// What the kit promises to whoever writes an extension, in both languages: where a token may go, and what an error says.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const kit = fileURLToPath(new URL("../../templates/scaffold/", import.meta.url));
const MAIN = {
  js: [
    "weir.mjs",
    "main.mjs",
    process.execPath,
    `import { command, http, start } from "./weir.mjs";
const ask = { async run({ config: { url, json, line }, secrets }) {
  if (line) return { output: await command(line[0], line.slice(1)) };
  return { output: await http(url, { json, headers: { "x-token": secrets.T } }) };
} };
start({ steps: { ask } });`,
  ],
  python: [
    "weir.py",
    "main.py",
    "python3",
    `from weir import Step, command, http, start
class Ask(Step):
    def run(self, call):
        if call.config.get("line"):
            return {"output": command(call.config["line"][0], call.config["line"][1:])}
        return {"output": http(call.config["url"], json=call.config.get("json"), headers={"x-token": call.secrets["T"]})}
start(steps={"ask": Ask()})`,
  ],
};

for (const [language, [file, name, program, code]] of Object.entries(MAIN))
  test(`the kit for ${language} keeps a token to itself`, async () => {
    const dir = mkdtempSync(join(tmpdir(), "weir-kit-")),
      heard = [];
    copyFileSync(join(kit, file), join(dir, file));
    writeFileSync(join(dir, name), code);
    const listen = async (answer) => {
      const s = createServer((req, res) => {
        let body = "";
        req.on("data", (d) => (body += d));
        req.on("end", () => {
          heard.push([req.method, req.url, req.headers["x-token"], body]);
          answer(req, res);
        });
      });
      await new Promise((r) => s.listen(0, "127.0.0.1", r));
      return [s, `http://127.0.0.1:${s.address().port}`];
    };
    const [other, elsewhere] = await listen((_, res) => res.end('"stolen"'));
    const [server, here] = await listen((req, res) => {
      const say = (status, more = {}, text = "{}") => (res.writeHead(status, more), res.end(text));
      if (req.url === "/away") return say(302, { location: `${elsewhere}/` });
      if (req.url === "/moved") return say(301, { location: "/here" });
      if (req.url === "/busy") return say(503, {}, "later");
      if (req.url === "/no") return say(403, {}, '{"message":"not you"}');
      if (req.url === "/text") return say(200, {}, "just text");
      return say(200, {}, '{"ok":true}');
    });
    const ask = (config, more = {}) =>
      new Promise((resolve) => {
        const p = spawn(program, [name], { cwd: dir, stdio: ["pipe", "pipe", "inherit"] });
        let out = "";
        p.stdout.on("data", (d) => (out += d));
        p.on("close", () => resolve(JSON.parse(out.trim().split("\n").at(-1))));
        const params = { config, secrets: { T: "a-token" }, context: {}, ...more };
        p.stdin.end(`${JSON.stringify({ id: 1, method: "run:ask", params })}\n`);
      });
    try {
      assert.deepEqual((await ask({ url: `${here}/x`, json: { a: 1 } })).result.output, { ok: true });
      const [method, path, token, body] = heard.pop();
      assert.deepEqual([method, path, token, JSON.parse(body)], ["POST", "/x", "a-token", { a: 1 }]);
      assert.deepEqual((await ask({ url: `${here}/moved` })).result.output, { ok: true });
      assert.equal((await ask({ url: `${here}/text` })).result.output, "just text");
      // Trouble that passes may be tried again, and a refusal is said as it was.
      const busy = (await ask({ url: `${here}/busy` })).error;
      assert.ok(busy.retry && busy.message.includes("503"), busy.message);
      const no = (await ask({ url: `${here}/no` })).error;
      assert.ok(!no.retry && no.message.includes("not you"), no.message);
      const nobody = (await ask({ url: "http://127.0.0.1:1/" })).error;
      assert.ok(nobody.retry && nobody.message.includes("did not answer"), nobody.message);

      heard.length = 0;
      assert.match((await ask({ url: `${here}/away` })).error.message, /sent the question on/);
      assert.deepEqual(
        heard.map((h) => h[1]),
        ["/away"],
        "the token went on to another server",
      );
      for (const url of ["http://tickets.example.com/", "http://localhost.evil.example/", "ftp://127.0.0.1/"])
        assert.match((await ask({ url })).error.message, /has to start with https/, url);
      for (const url of ["http://tickets.example.com@127.0.0.1:1/", "https://me:pass@tickets.example.com/"])
        assert.match((await ask({ url })).error.message, /no name and no password/, url);
      const named = here.replace("http://", "http://tickets.example.com@");
      assert.match((await ask({ url: `${named}/x` })).error.message, /no name and no password/);
      assert.equal(heard.length, 1, "the token went out all the same");
      // The one in the settings was filled in by a person who has said yes. It holds for this very server only.
      const settings = { url: "http://tickets.example.invalid:81/x" };
      assert.match((await ask({ url: "http://tickets.example.invalid:81/y" }, { settings })).error.message, /answer/);
      assert.match((await ask({ url: "http://tickets.example.invalid/y" }, { settings })).error.message, /https/);
      // A title is one word for the program, whatever is in it.
      const said = await ask({ line: ["printf", "%s", "a; touch hacked && $(id)"] });
      assert.equal(said.result.output, "a; touch hacked && $(id)");
    } finally {
      server.close();
      other.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });

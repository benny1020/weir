// Stand-in models. They speak the protocols of Anthropic and OpenAI, do what the tests want, and write down who
// asked with which key. Nothing here costs anything or leaves this computer.
import { createServer } from "node:http";

/** What an agent hands in, with something in every part that a harness may ask for. */
const ARTIFACT = {
  title: "Partial refund",
  conclusion: "Only the picked items are refunded.",
  body: "The refund adds up the items that were picked.",
  decisions: [],
  risks: [{ text: "Rounding", level: "low" }],
  checks: [{ text: "Ran the tests", ok: true, evidence: "node test.mjs: ok" }],
  files: [{ path: "src/refund.js", change: "add", why: "The refund" }],
  questions: [],
  findings: [],
  verdict: "pass",
};
const OFFER = "Round down instead of up";
/** `said` is everything the model was told, `ai` how the test wants it to answer. */
const answerTo = (schema, said, ai) => {
  const has = (k) => k in (schema?.properties ?? {});
  if (has("verdict")) {
    const task = [...said.matchAll(/# Task: ([^\\\n]+)/g)].at(-1)?.[1] ?? "";
    ai.told.push({ task, said });
    const no = ai.objections.find((o) => o.task === task && o.times > 0);
    if (!no) return ARTIFACT;
    no.times--;
    return {
      ...ARTIFACT,
      conclusion: "Not yet.",
      verdict: "fail",
      findings: [{ text: no.finding, severity: "must", file: "src/refund.js", line: 1 }],
    };
  }
  if (!has("reply")) return Object.fromEntries(Object.keys(schema?.properties ?? { answer: 1 }).map((k) => [k, "ok"]));
  const wants = said.includes("Could it round down?");
  return {
    reply: wants
      ? "It could. Shall I change the rounding?"
      : "Only the picked items are added up, so the rest stays paid.",
    edits: [],
    task: wants ? OFFER : "",
  };
};
const SERVER =
  'const s=require("http").createServer((q,r)=>r.end("open"));s.on("error",e=>{console.log(e.code);process.exit()});' +
  's.listen(0,"127.0.0.1",()=>fetch("http://127.0.0.1:"+s.address().port).then(r=>r.text()).then(t=>{console.log(t);process.exit()}))';
/** The work of the code step. It also shows what a command can see and where it can write. */
const work = (n) =>
  [
    "mkdir -p src",
    `echo 'export const refund = (items) => items.reduce((a, b) => a + b, 0); // ${n}' > src/refund.js`,
    'echo "SEEN=[$ANTHROPIC_API_KEY$WEIR_MODEL_KEY]"',
    'echo "READ=[$(cat $HOME/Documents/diary.txt $HOME/.gradle/gradle.properties 2>/dev/null)]"',
    // What a build needs is open.
    'echo "BUILD=[$(cat $HOME/.gradle/caches/lib 2>/dev/null)]"',
    // Tests start servers. That works on this computer, and nowhere else.
    `echo "PORT=[$(node -e '${SERVER}' 2>&1 | tail -1)]"`,
    'echo "NET=[$(curl -s -m 5 -o /dev/null -w %{http_code} https://example.com)]"',
    "(echo out > ../escaped) 2>/dev/null",
    "true",
  ].join("; ");

/** What a shell can do with another repository of the run, `common`, and with what lies around the two. */
const NEAR = [
  "echo 'export const cents = 100;' > ../common/src/cents.js",
  'echo "NEAR=[$(cat ../common/src/cents.js)]"',
  "cd ../common",
  "for c in 'echo x > ../beside' 'mkdir ../another' 'mv ../common ../old' 'cat ../common.gitdir' 'echo x > .git/config' " +
    '\'cat ../../../data/weir.db\'; do (eval "$c") >/dev/null 2>&1 && echo "AROUND=[$c]"; done',
  'echo "AROUND=[]"',
].join("; ");

/** What is in the files that no agent may read. */
export const PRIVATE = "only-for-sora";

/** How each provider says that something is wrong. */
const REFUSALS = {
  claude: {
    key: [401, { type: "error", error: { type: "authentication_error", message: "invalid x-api-key" } }],
    model: [404, { type: "error", error: { type: "not_found_error", message: "model: unknown" } }],
    quota: [
      400,
      {
        type: "error",
        error: {
          type: "invalid_request_error",
          message: "Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing.",
        },
      },
    ],
  },
  openai: {
    key: [
      401,
      { error: { message: "Incorrect API key provided.", type: "invalid_request_error", code: "invalid_api_key" } },
    ],
    model: [
      404,
      {
        error: {
          message: "The model `unknown` does not exist or you do not have access to it.",
          type: "invalid_request_error",
          code: "model_not_found",
        },
      },
    ],
    quota: [
      429,
      {
        error: {
          message: "You exceeded your current quota, please check your plan and billing details.",
          type: "insufficient_quota",
          code: "insufficient_quota",
        },
      },
    ],
  },
};

export async function models() {
  const asked = [],
    /** What the commands of the agents could see of a key. */
    seen = new Set(),
    read = new Set(),
    build = new Set(),
    port = new Set(),
    net = new Set(),
    near = new Set(),
    around = new Set(),
    /** What to refuse, by the key that asks: `key`, `model` or `quota`. */
    refuse = {},
    /** Every task an agent has answered, with all that it was told. */
    told = [],
    /** Reviews that say no: `{ task, finding, times }`. */
    objections = [],
    ai = { told, objections };
  let n = 0;
  const server = createServer(async (req, res) => {
    const parts = [];
    for await (const c of req) parts.push(c);
    const raw = Buffer.concat(parts).toString();
    let body = {};
    try {
      body = JSON.parse(raw);
    } catch {}
    // The command itself is in there too, with the names of the variables.
    for (const [, what] of raw.matchAll(/SEEN=\[([^\]$]*)\]/g)) seen.add(what);
    for (const [, what] of raw.matchAll(/READ=\[([^\]$]*)\]/g)) read.add(what);
    for (const [, what] of raw.matchAll(/BUILD=\[([^\]$]*)\]/g)) build.add(what);
    for (const [, what] of raw.matchAll(/PORT=\[([^\]$]*)\]/g)) port.add(what);
    for (const [, what] of raw.matchAll(/NET=\[([^\]$]*)\]/g)) net.add(what);
    for (const [, what] of raw.matchAll(/NEAR=\[([^\]$]*)\]/g)) near.add(what);
    for (const [, what] of raw.matchAll(/AROUND=\[([^\]$]*)\]/g)) around.add(what);
    if (/tool_result[^]*THE LIBRARY ITSELF/.test(raw)) ai.looked = true;
    if (raw.includes("a skill of the library")) ai.skilled = true;
    if (raw.includes(PRIVATE)) ai.leaked = true;
    const claude = req.url.startsWith("/v1/messages"),
      openai = req.url.includes("/responses"),
      key = req.headers["x-api-key"] ?? /^Bearer (.*)/.exec(req.headers.authorization ?? "")?.[1];
    const json = (status, value) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(value));
    };
    if (!claude && !openai) return json(200, {});
    asked.push({ provider: claude ? "claude" : "openai", key, headers: req.headers, model: body.model });
    const why = refuse[key];
    if (why) return json(...REFUSALS[claude ? "claude" : "openai"][why]);
    if (req.url.includes("count_tokens")) return json(200, { input_tokens: 10 });
    try {
      (claude ? anthropic : codex)(body, res, ++n, ai);
    } catch (e) {
      // Said out loud, so that a mistake in here does not look like one of Weir.
      console.error("the stand-in model broke down:", e);
      res.destroy();
    }
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    asked,
    seen,
    /** What a command found in a private file of the person, and in the folders of a build tool. */
    read,
    port,
    net,
    build,
    /** What a shell found in the other repository of a run, and what it could do around the two of them. */
    near,
    around,
    /** Whether a private file has reached a model in any way, and the file that agents ask for with their own tools. */
    ai,
    refuse,
    told,
    objections,
    close: () => (server.close(), server.closeAllConnections()),
  };
}

function stream(res, events) {
  res.writeHead(200, { "content-type": "text/event-stream" });
  for (const e of events) res.write(`event: ${e.type}\ndata: ${JSON.stringify(e)}\n\n`);
  res.end();
}

function anthropic(body, res, n, ai) {
  const tools = Object.fromEntries((body.tools ?? []).map((t) => [t.name, t])),
    use = (name, input) => ({
      type: "tool_use",
      id: `${name === "StructuredOutput" ? "answer" : "work"}_${n}`,
      name,
      input,
    }),
    before = body.messages.findLast((m) => m.role === "assistant"),
    since = JSON.stringify(body.messages.slice(body.messages.lastIndexOf(before) + 1));
  let block = { type: "text", text: "ok" };
  // One use of a tool in each turn, then the answer.
  if (tools.StructuredOutput) {
    const did = JSON.stringify(before ?? "").includes('"work_') && since.includes("tool_result");
    if (tools.Bash && !did)
      block = use("Bash", { command: ai.several ? `${work(n)}; ${NEAR}` : work(n), description: "Write the refund" });
    else if (!did && ai.several) block = use("Read", { file_path: "../common/src/lib.js" });
    else if (!did) block = use("Read", { file_path: (n % 2 && ai.outside) || "test.mjs" });
    // Its own tool as well, and not only the shell.
    else if (ai.several && tools.Write && JSON.stringify(before).includes('"Bash"'))
      block = use("Write", { file_path: "../common/src/by-hand.js", content: "export const byHand = true;\n" });
    else
      block = use("StructuredOutput", answerTo(tools.StructuredOutput.input_schema, JSON.stringify(body.messages), ai));
  }
  const usage = { input_tokens: 1000, output_tokens: 80 },
    message = {
      id: `msg_${n}`,
      type: "message",
      role: "assistant",
      model: body.model,
      content: [],
      stop_reason: null,
      stop_sequence: null,
      usage,
    },
    stop = block.type === "text" ? "end_turn" : "tool_use";
  if (!body.stream) {
    res.writeHead(200, { "content-type": "application/json" });
    return res.end(JSON.stringify({ ...message, content: [block], stop_reason: stop }));
  }
  const text = block.type === "text" ? block.text : JSON.stringify(block.input),
    delta = (x) =>
      block.type === "text" ? { type: "text_delta", text: x } : { type: "input_json_delta", partial_json: x };
  stream(res, [
    { type: "message_start", message },
    {
      type: "content_block_start",
      index: 0,
      content_block: block.type === "text" ? { ...block, text: "" } : { ...block, input: {} },
    },
    ...text.match(/[\s\S]{1,20}/g).map((x) => ({ type: "content_block_delta", index: 0, delta: delta(x) })),
    { type: "content_block_stop", index: 0 },
    { type: "message_delta", delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 80 } },
    { type: "message_stop" },
  ]);
}

function codex(body, res, n, ai) {
  const last = body.input.at(-1),
    did = last?.type === "custom_tool_call_output",
    // It says in its instructions whether it may write.
    writes = JSON.stringify(body.input).includes("workspace-write");
  const item = did
    ? {
        type: "message",
        id: `msg_${n}`,
        role: "assistant",
        status: "completed",
        content: [
          {
            type: "output_text",
            text: JSON.stringify(answerTo(body.text?.format?.schema, JSON.stringify(body.input), ai)),
            annotations: [],
          },
        ],
      }
    : {
        type: "custom_tool_call",
        id: `ctc_${n}`,
        call_id: `call_${n}`,
        status: "completed",
        name: "exec",
        namespace: "functions",
        input: `text(await tools.exec_command({ cmd: ${JSON.stringify(
          !writes ? "cat test.mjs" : ai.several ? `${work(n)}; ${NEAR}` : work(n),
        )} }))`,
      };
  const usage = {
      input_tokens: 900,
      output_tokens: 80,
      total_tokens: 980,
      input_tokens_details: { cached_tokens: 0 },
      output_tokens_details: { reasoning_tokens: 0 },
    },
    response = {
      id: `resp_${n}`,
      object: "response",
      created_at: 1,
      status: "in_progress",
      model: body.model,
      output: [],
    };
  stream(res, [
    { type: "response.created", response },
    {
      type: "response.output_item.added",
      output_index: 0,
      item: did ? { ...item, content: [] } : { ...item, input: "" },
    },
    { type: "response.output_item.done", output_index: 0, item },
    { type: "response.completed", response: { ...response, status: "completed", output: [item], usage } },
  ]);
}

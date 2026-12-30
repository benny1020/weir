// Draws the pictures in the README from the real window and the demo.
//   npm run build && node e2e/pictures.mjs [name …] [--en]
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import gifenc from "gifenc";
import { PNG } from "pngjs";
import { open, until } from "./lib.mjs";
import { fileURLToPath } from "node:url";

const { GIFEncoder, quantize, nearestColorIndex } = gifenc;
const english = process.argv.includes("--en");
const wanted = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const out = join(fileURLToPath(new URL("../../..", import.meta.url)), "docs/images", english ? "en" : "ko");
mkdirSync(out, { recursive: true });
const say = (ko, en) => (english ? en : ko);

const SIZE = { width: 1280, height: 800 };
const start = async (more = {}) => {
  // Somebody else's name and home folder, so that nobody's own ends up in a picture.
  const env = (dir) => ({ HOME: dir, USER: "sora" });
  const w = await open({ ...SIZE, fast: false, language: english ? "en" : "ko", env, ...more });
  // A pointer, because a headless browser has none.
  await w.page.evaluate(() => {
    const dot = document.createElement("div");
    dot.style.cssText =
      "position:fixed;left:0;top:0;z-index:99999;pointer-events:none;width:20px;height:20px;transform:translate(600px,420px)";
    dot.innerHTML =
      '<svg width="20" height="24" viewBox="0 0 20 24"><path d="M2 2l0 17 4.6-4.2 3 6.8 3.2-1.4-3-6.6 6.2-.4z" fill="#fff" stroke="#111" stroke-width="1.4"/></svg>';
    document.documentElement.append(dot);
    addEventListener("mousemove", (e) => (dot.style.transform = `translate(${e.clientX}px,${e.clientY}px)`), true);
  });
  const p = w.page;
  const point = async (locator) => {
    await locator.scrollIntoViewIfNeeded();
    const b = await locator.boundingBox();
    await p.mouse.move(b.x + Math.min(b.width / 2, 120), b.y + b.height / 2, { steps: 9 });
    await p.waitForTimeout(160);
  };
  const press = async (locator) => {
    await point(locator);
    await p.mouse.down();
    await p.mouse.up();
  };
  return { ...w, point, press, write: (text) => p.keyboard.type(text, { delay: 42 }) };
};

/** Takes pictures until `act` is done, then writes them as one file. */
async function film(name, w, act, { every = 110, still = 1600 } = {}) {
  const frames = [];
  let on = true;
  const camera = (async () => {
    while (on) {
      const at = Date.now();
      frames.push({ at, png: await w.page.screenshot() });
      await new Promise((r) => setTimeout(r, Math.max(0, every - (Date.now() - at))));
    }
  })();
  await act();
  on = false;
  await camera;
  const shots = frames.map((f) => ({ at: f.at, img: PNG.sync.read(f.png).data }));
  const { width, height } = PNG.sync.read(frames[0].png);
  const palette = colours(shots.map((s) => s.img));
  const nearest = new Map();
  const index = (c) => {
    let i = nearest.get(c);
    if (i === undefined) nearest.set(c, (i = nearestColorIndex(palette, [c & 255, (c >> 8) & 255, (c >> 16) & 255])));
    return i;
  };
  // One place in the palette means "as before", so that only what moved is written.
  const same = palette.length;
  const gif = GIFEncoder();
  let last;
  for (let i = 0; i < shots.length;) {
    const { at, img } = shots[i];
    let k = i + 1;
    while (k < shots.length && shots[k].img.equals(img)) k++;
    const pixels = new Uint8Array(width * height);
    for (let p = 0, q = 0; p < pixels.length; p++, q += 4) {
      const c = img.readUInt32LE(q);
      pixels[p] = last && last.readUInt32LE(q) === c ? same : index(c);
    }
    const delay = Math.min((shots[k]?.at ?? at + still) - at, 2400);
    const how = last ? { transparent: true, transparentIndex: same } : { palette: [...palette, [0, 0, 0]], repeat: 0 };
    gif.writeFrame(pixels, width, height, { ...how, delay, dispose: 1 });
    last = img;
    i = k;
  }
  gif.finish();
  writeFileSync(join(out, `${name}.gif`), gif.bytes());
  console.log(name, `${(gif.bytes().length / 1e6).toFixed(1)} MB`);
}
/** The window is mostly flat colour: keep the common ones exactly, and share the rest among the others. */
function colours(images) {
  const seen = new Map();
  for (let k = 0; k < 6; k++) {
    const img = images[Math.floor((k / 5.01) * images.length)];
    for (let q = 0; q < img.length; q += 4) {
      const c = img.readUInt32LE(q);
      seen.set(c, (seen.get(c) ?? 0) + 1);
    }
  }
  const all = [...seen].sort((a, b) => b[1] - a[1]).map(([c]) => c);
  const rgb = (c) => [c & 255, (c >> 8) & 255, (c >> 16) & 255];
  const rest = Buffer.alloc(Math.max(1, all.length - 140) * 4, 255);
  all.slice(140).forEach((c, i) => rest.writeUInt32LE(c, i * 4));
  return [...all.slice(0, 140).map(rgb), ...quantize(rest, 115)].slice(0, 255);
}
const wait = (w, ms) => w.page.waitForTimeout(ms);
const waiting = (w, run = 1) =>
  until("it waits for a person", async () => (await w.call("runs.get", { id: run })).wait, 60);

const films = {
  /** The whole idea in one look: agents work along the map, then it stops for a person. */
  async run() {
    const w = await start();
    const { run } = await w.call("demo");
    await w.go(`/runs/${run}`);
    await wait(w, 400);
    await film("run", w, async () => {
      await waiting(w);
      await wait(w, 900);
      await w.point(w.button(say("결정하기", "Decide")));
      await wait(w, 500);
    });
    await w.close();
  },
  /** Choosing, talking, approving. */
  async approve() {
    const w = await start();
    await w.call("demo");
    const wait1 = await waiting(w);
    await w.go(`/inbox/${wait1.id}`);
    await wait(w, 600);
    await film("approve", w, async () => {
      const { page: p } = w;
      await w.press(p.locator(".pick").nth(1));
      await wait(w, 350);
      await w.press(p.getByLabel(say("에이전트에게 말하기", "Message to the agent")));
      await w.write(say("통계는 이번에 빼 주세요", "Leave the statistics out this time"));
      await p.keyboard.press("Enter");
      const fix = w.button(say("이대로 고치기", "Make this change"));
      await fix.waitFor();
      await wait(w, 900);
      await w.press(fix);
      await until("it is checked again", async () => {
        const v = await w.call("runs.get", { id: 1 });
        return v.wait && v.artifacts.filter((a) => a.step === "design").length === 2;
      });
      await wait(w, 900);
      for (const n of [1, 3]) await w.press(p.locator(".pick").nth(n)).catch(() => {});
      await wait(w, 500);
      await w.press(w.button(say("승인", "Approve"), { exact: true }));
      await wait(w, 1200);
    });
    await w.close();
  },
  /** From the history of a pipeline to an agent on the map, and back to work with what it offers. */
  async talk() {
    const w = await start();
    await w.call("demo");
    const get = () => w.call("runs.get", { id: 1 });
    const first = await waiting(w);
    const choices = Object.fromEntries(first.payload.decisions.map((d) => [d.key, d.options[1].id]));
    await w.call("waits.decide", { id: first.id, decision: { action: "approve", choices } });
    const last = await until(
      "the end",
      async () => (await get()).wait?.step === "final-approval" && (await get()).wait,
      90,
    );
    const viewed = last.payload.must_view.map((m) => m.path);
    await w.call("waits.decide", { id: last.id, decision: { action: "approve", viewed } });
    await until("it is done", async () => (await get()).run.status === "done");
    await w.go("/history/demo");
    await wait(w, 500);
    await film("talk", w, async () => {
      const { page: p } = w;
      await wait(w, 500);
      await w.press(p.locator("tbody tr").first());
      await wait(w, 1100);
      const further = p.locator(".beyond .down");
      if (await further.count()) {
        await w.press(further);
        await wait(w, 800);
      }
      await w.press(p.getByRole("button", { name: say("개발자와 대화", "Talk with Developer") }));
      await wait(w, 700);
      await w.press(p.locator(".idea").first());
      await p.locator(".you footer .sub").first().waitFor();
      await wait(w, 1100);
      await w.press(p.getByLabel(say("에이전트에게 말하기", "Message to the agent")));
      await w.write(say("고객센터가 사유로 주문을 찾을 수 있나요?", "Can support find orders by reason?"));
      await p.keyboard.press("Enter");
      const offer = p.getByRole("group", { name: say("제안하는 변경", "A change it offers") });
      await offer.waitFor();
      await wait(w, 1300);
      await w.press(offer.getByRole("button", { name: say("이 스텝에서 고치기", "Change it in this step") }));
      await wait(w, 1500);
      await w.press(p.getByRole("dialog").getByRole("button", { name: say("다시 실행", "Run again") }));
      await wait(w, 2600);
    });
    await w.close();
  },
  /** The map, a new step, the flow, the file. */
  async edit() {
    const w = await start();
    await w.call("demo");
    await w.call("pipelines.create", { id: "shop-development", template: "development", repository: "demo-shop" });
    await w.go("/pipelines/shop-development");
    await wait(w, 900);
    await film("edit", w, async () => {
      const { page: p } = w;
      await wait(w, 500);
      await w.press(p.getByRole("button", { name: say(/영향도 분석 다음에 넣기/, /Add after Impact/) }));
      await wait(w, 500);
      await w.press(p.getByText(say("에이전트", "Agent"), { exact: true }).last());
      await wait(w, 900);
      await w.press(w.button(say("흐름 재생", "Play it")));
      await wait(w, 5200);
      await w.press(w.button("YAML"));
      await wait(w, 1400);
    });
    await w.close();
  },
  /** What an agent may do, and what happened when it did not hold. */
  async harness() {
    const w = await start({ fast: true });
    await w.call("demo");
    const first = await waiting(w);
    const choices = Object.fromEntries(first.payload.decisions.map((d) => [d.key, d.options[0].id]));
    await w.call("waits.decide", { id: first.id, decision: { action: "approve", choices, viewed: [] } });
    await until("the code is ready", async () => (await w.call("runs.get", { id: 1 })).wait?.id > first.id);
    await w.go("/agents/developer");
    await wait(w, 700);
    await film("harness", w, async () => {
      const { page: p } = w;
      const box = p.getByRole("region", { name: say("하네스", "Harness") });
      await wait(w, 700);
      await w.press(box.getByRole("button", { name: say("빌드", "Build") }));
      await wait(w, 500);
      await w.press(box.getByLabel(say("건드리면 안 되는 경로", "Paths it may not touch")));
      await p.keyboard.press("Meta+ArrowDown");
      await w.write("\nmigrations/**");
      await w.press(p.getByText(say("세부 설정", "More settings")));
      await wait(w, 400);
      const files = p.getByLabel(say("바꿀 수 있는 파일 수", "Files it may change"));
      await files.evaluate((e) => e.scrollIntoView({ behavior: "smooth", block: "center" }));
      await wait(w, 700);
      await w.press(files);
      await w.write("12");
      await wait(w, 900);
      await w.go("/runs/1/build");
      await wait(w, 700);
      await w.press(p.getByRole("tab", { name: say("하네스", "Harness") }));
      await wait(w, 1500);
    });
    await w.close();
  },
  /** Your own trigger in a minute. */
  async extend() {
    const w = await start({ fast: true });
    await w.go("/extensions");
    await wait(w, 500);
    await film("extend", w, async () => {
      const { page: p } = w;
      await w.press(w.button(say("직접 만들기", "Make your own")));
      await wait(w, 300);
      const box = p.getByRole("dialog");
      await w.press(box.getByLabel(say("이름", "Name")));
      await w.write("deploy-event");
      await w.press(box.getByRole("button", { name: say("만들기", "Create") }));
      await wait(w, 1000);
      await w.press(box.getByRole("button", { name: say("확장 보기", "Show it") }));
      await p.getByText(say("모두 통과", "All passed")).waitFor();
      await wait(w, 700);
      await w.press(w.button(say("시험", "Try it"), { exact: true }));
      await wait(w, 1500);
    });
    await w.close();
  },
  /** The pipelines that are there from the first day. */
  async ready() {
    const w = await start({ fast: true });
    for (const name of ["order-service", "payments"]) {
      const path = join(w.dir, name);
      mkdirSync(path);
      writeFileSync(join(path, "README.md"), `# ${name}\n`);
      const git = (...args) =>
        execFileSync("git", ["-C", path, "-c", "user.name=sora", "-c", "user.email=sora@example.com", ...args]);
      git("init", "-q", "-b", "main");
      git("add", "-A");
      git("commit", "-q", "-m", "first");
      await w.call("repositories.save", {
        id: name,
        repository: { name, path, base: "main", commands: { test: "npm test" } },
      });
    }
    await w.page.reload();
    await w.go("/start");
    await wait(w, 900);
    await film("ready", w, async () => {
      const { page: p } = w;
      const pick = async (label, id) => {
        const box = p.getByLabel(label);
        await w.point(box);
        await box.selectOption(id);
      };
      await wait(w, 900);
      for (const id of ["claude-code-team", "openai-harness", "development", "anthropic-process"]) {
        const { name } = (await w.call("pipelines.list")).find((x) => x.id === id);
        await w.press(p.getByRole("radio", { name: new RegExp(`^${name}`) }));
        await wait(w, 1000);
      }
      await pick(say("어느 레포지토리에서 할까요?", "In which repository?"), "payments");
      await wait(w, 500);
      await w.press(p.getByLabel(say("무엇이 바뀌면 좋겠나요?", "What should change?")));
      await w.write(say("상품 일부만 환불할 수 있게 해 주세요", "Let people refund part of an order"));
      await w.point(w.button(say("시작", "Start"), { exact: true }));
      await wait(w, 700);
    });
    await w.close();
  },
  /** An app and the library that it uses, from the start to the merge of both. */
  async several() {
    const w = await start({ fast: true });
    const file = (name, text) => {
      mkdirSync(join(w.dir, name, ".."), { recursive: true });
      writeFileSync(join(w.dir, name), text);
    };
    // Agents and a code host that have their answers ready, so that nothing is asked for and nothing is sent.
    const steps = readFileSync(new URL("../../../crates/weir-core/src/host.yml", import.meta.url), "utf8");
    const x = (kind) => `home/extensions/${kind}/9.0.0/`;
    file(
      `${x("github")}extension.yml`,
      `api: 1\nname: github\nversion: 9.0.0\nrun: [node, main.mjs]\nprovides: [host]\n\nsteps:${steps.split("\nsteps:")[1]}`,
    );
    file(
      `${x("studio")}extension.yml`,
      "api: 1\nname: studio\nversion: 9.0.0\nrun: [node, main.mjs]\nrunners:\n  - { id: run }\n",
    );
    const answer = (body) => `import { appendFileSync, existsSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
const line = await new Promise((r) => createInterface({ input: process.stdin }).once("line", r));
const { id, method, params } = JSON.parse(line);
const say = (result) => (console.log(JSON.stringify({ id, result })), process.exit(0));
${body}`;
    file(
      `${x("github")}main.mjs`,
      answer(`const app = !params.run.dir.endsWith("/common"),
  about = { number: app ? 48 : 12, url: "https://github.com/acme/" + (app ? "shop/pull/48" : "common/pull/12") };
await new Promise((r) => setTimeout(r, 500));
const merged = ${JSON.stringify(join(w.dir, "merged"))};
if (method === "run:checks" && app && !existsSync(merged)) {
  console.log(JSON.stringify({ id, error: { message: "These checks failed:\\n- build: common has no GiftWrap yet" } }));
  process.exit(0);
}
if (method === "run:merge") appendFileSync(merged, "1");
say({ output: method === "run:checks" ? { passed: 3 } : method === "run:merge" ? { ...about, merged: true } : about });`),
    );
    const change = {
      title: say("선물 포장", "Gift wrapping"),
      conclusion: say(
        "공통 모듈에 포장 종류를 더하고, 주문에서 고를 수 있게 했습니다.",
        "The library knows the kinds of wrapping, and an order can have one.",
      ),
      body: say(
        "`common`에 `GiftWrap`을 더하고 `shop`의 주문이 그것을 받습니다. 포장을 고르지 않은 주문은 전과 같습니다.",
        "`common` has a new `GiftWrap`, and an order in `shop` takes it. Orders without one stay as they were.",
      ),
      verdict: "pass",
    };
    file(
      `${x("studio")}main.mjs`,
      answer(`await new Promise((r) => setTimeout(r, 1300));
if (params.write) {
  writeFileSync(params.dir + "/src/order.ts", 'import { GiftWrap } from "../../common/src/wrap";\\n\\nexport interface Order {\\n  items: Item[];\\n  wrap?: GiftWrap;\\n}\\n');
  writeFileSync(params.along[0] + "/src/wrap.ts", 'export type GiftWrap = "paper" | "box";\\n\\nexport const price = (w?: GiftWrap) => (w === "box" ? 3000 : w ? 1000 : 0);\\n');
}
say({ result: ${JSON.stringify(change)} });`),
    );
    for (const [id, name, color] of [
      ["builder", say("개발자", "Developer"), "#B54708"],
      ["critic", say("리뷰어", "Reviewer"), "#6938EF"],
    ])
      file(`home/agents/${id}/1.yml`, `name: ${name}\nrunner: studio/run\nmodel: claude-opus-5-6\ncolor: "${color}"\n`);
    for (const [name, code] of [
      ["shop", "export interface Order {\n  items: Item[];\n}\n"],
      ["common", "export const money = (n: number) => n.toLocaleString();\n"],
    ]) {
      file(`${name}/src/${name === "shop" ? "order" : "money"}.ts`, code);
      const git = (...args) =>
        execFileSync("git", [
          "-C",
          join(w.dir, name),
          "-c",
          "user.name=sora",
          "-c",
          "user.email=sora@example.com",
          ...args,
        ]);
      git("init", "-q", "-b", "main");
      git("add", "-A");
      git("commit", "-q", "-m", "first");
      const repository = {
        name,
        path: join(w.dir, name),
        base: "main",
        commands: { test: "sleep 0.6" },
        host: "github",
      };
      await w.call("repositories.save", { id: name, repository });
    }
    const when = 'when: "${{ repository.host }}"';
    const text = `version: 1
name: ${say("개발", "Development")}
repository: any
triggers: [{ use: core/manual }]
steps:
  - { id: build, name: ${say("개발", "Build")}, use: core/agent, writes: code, agents: [{ use: builder@1 }] }
  - { id: test, name: ${say("테스트", "Tests")}, use: core/command, with: { run: "\${{ repository.commands.test }}" } }
  - { id: review, name: ${say("리뷰", "Review")}, use: core/agent, agents: [{ use: critic@1 }] }
  - { id: pr, name: PR, use: host/pr@1, ${when} }
  - { id: checks, name: ${say("CI 검사", "CI")}, use: host/checks@1, ${when} }
  - { id: ok, name: ${say("최종 승인", "Final approval")}, use: core/approval, undo_window: 0, show: [build] }
  - { id: merge, name: ${say("병합", "Merge")}, use: host/merge@1, ${when} }
`;
    await w.call("pipelines.create", { id: "both", text });
    await w.call("pipelines.deploy", { id: "both" });
    await w.page.reload();
    await w.go("/start/both");
    await wait(w, 900);
    await film("several", w, async () => {
      const { page: p } = w;
      const pick = async (box, id) => {
        await w.point(box);
        await box.selectOption(id);
      };
      await w.press(p.getByLabel(say("무엇이 바뀌면 좋겠나요?", "What should change?")));
      await w.write(say("주문에 선물 포장을 더해 주세요", "Add gift wrapping to orders"));
      await pick(p.getByLabel(say("어느 레포지토리에서 할까요?", "In which repository?")), "shop");
      await wait(w, 300);
      await w.press(w.button(say("같이 고칠 레포지토리", "Another repository to change with it")));
      await pick(p.locator(".along select"), "common");
      await wait(w, 1500);
      await w.press(w.button(say("시작", "Start"), { exact: true }));
      const asked = await waiting(w);
      await wait(w, 1300);
      await w.press(w.button(say("결정하기", "Decide")));
      await p.locator(".not-yet").waitFor();
      await wait(w, 1500);
      await w.press(
        p
          .getByRole("tab", { name: say(/^바뀐 코드/, /^Code/) })
          .or(p.getByText(say(/^바뀐 코드 \d/, /^Code \d/)))
          .first(),
      );
      await wait(w, 1700);
      await w.press(w.button(say("승인하고 common부터 병합", "Approve and merge common first")));
      await w.go(`/runs/${asked.run_id}`);
      await until(
        "both are merged",
        async () => (await w.call("runs.get", { id: asked.run_id })).run.status === "done",
      );
      await wait(w, 1200);
    });
    await w.close();
  },
};
await Promise.all(
  Object.entries(films)
    .filter(([name]) => !wanted.length || wanted.includes(name))
    .map(([, make]) => make()),
);

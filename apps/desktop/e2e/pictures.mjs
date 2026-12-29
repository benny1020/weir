// Draws the pictures in the README from the real window and the demo.
//   npm run build && node e2e/pictures.mjs [name …] [--en]
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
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
};
await Promise.all(
  Object.entries(films)
    .filter(([name]) => !wanted.length || wanted.includes(name))
    .map(([, make]) => make()),
);

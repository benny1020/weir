// Draws the picture of the whole in the README, for each language and for light and dark pages:
// `node scripts/overview.mjs`. It is one drawing, so that no two of them tell different things.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const WORDS = {
  ko: {
    about:
      "위: 요청이 설계, 계획 승인, 개발, 테스트, 리뷰, PR과 CI, 최종 승인을 거쳐 병합됩니다. 아래: 에이전트는 내 맥에 따로 만든 작업 폴더에서 돕니다.",
    way: "일이 진행되는 순서",
    // Who does it by colour, what it is, who that is, and how wide it has to be.
    steps: [
      ["start", "요청", "나, 티켓, 예약", 126],
      ["agent", "설계", "에이전트", 102],
      ["person", "계획 승인", "사람", 112],
      ["agent", "개발", "에이전트", 102],
      ["weir", "테스트", "Weir", 100],
      ["agent", "리뷰", "다른 에이전트", 126],
      ["weir", "PR과 CI", "Weir", 110],
      ["person", "최종 승인", "사람", 112],
      ["weir", "병합", "Weir", 102],
    ],
    back: "안 되면 이유를 들고 개발부터 다시",
    where: "에이전트는 내 맥에서 돕니다",
    mac: "내 맥",
    app: [
      "Weir 앱",
      "정한 순서대로 진행합니다",
      "에이전트를 시작하고 멈춥니다",
      "테스트와 커밋을 직접 합니다",
      "승인은 버튼으로만 받습니다",
      "모든 것을 기록합니다",
    ],
    ask: "일을 맡김",
    give: "결과",
    tree: ["작업 폴더", "실행마다 새로 만든 코드 복사본"],
    tool: ["Claude Code 또는 Codex", "에이전트마다 프로세스 하나"],
    walls: ["홈 폴더는 빌드 도구만 열려 있습니다", "에이전트 명령은 기본으로 오프라인입니다"],
    own: "내가 쓰던 폴더는 그대로입니다",
    model: ["모델", "Anthropic, OpenAI", "또는 내가 정한 주소"],
    talk: ["에이전트가 읽은", "내용과 질문, 답"],
    host: ["GitHub, GitLab", "PR, CI, 병합"],
    push: ["바뀐 코드", "(확장이 보냄)"],
    out: "파란 선은 맥 밖으로 나갑니다",
  },
  en: {
    about:
      "Above: a request goes through design, approval of the plan, build, tests, review, pull request and CI, and final approval to the merge. Below: agents run on your Mac, in a checkout made for the run.",
    way: "What happens to a request",
    steps: [
      ["start", "Request", "you, ticket, schedule", 166],
      ["agent", "Design", "agent", 88],
      ["person", "Approve plan", "you", 136],
      ["agent", "Build", "agent", 84],
      ["weir", "Test", "Weir", 80],
      ["agent", "Review", "another agent", 122],
      ["weir", "PR and CI", "Weir", 108],
      ["person", "Final approval", "you", 138],
      ["weir", "Merge", "Weir", 86],
    ],
    back: "If not, back to the build with the reasons",
    where: "Agents run on your Mac",
    mac: "Your Mac",
    app: [
      "The Weir app",
      "Keeps to the order you set",
      "Starts and stops the agents",
      "Runs the tests, commits",
      "Approval by button only",
      "Records everything",
    ],
    ask: "task",
    give: "result",
    tree: ["A checkout", "A new copy of the code for every run"],
    tool: ["Claude Code or Codex", "One process for each agent"],
    walls: ["Home folder: only build tools are open", "Agents' commands: offline by default"],
    own: "Your own folder stays as it is",
    model: ["Model", "Anthropic, OpenAI,", "or an address of yours"],
    talk: ["what agents read,", "questions, answers"],
    host: ["GitHub, GitLab", "PR, CI, merge"],
    push: ["the change", "(by an extension)"],
    out: "Blue lines leave your Mac",
  },
};

// The colours of the map in the app say who does it: a fill and a line for each.
const LOOKS = {
  dark: {
    start: ["#1d2430", "#7d8798"],
    agent: ["#1f1a3d", "#8b7cff"],
    person: ["#33240f", "#f0a030"],
    weir: ["#0f2a26", "#2bbfa4"],
    plain: ["#1a1e27", "#3d4554"],
    tool: ["#2d2659", "#8b7cff"],
    mac: ["#14171e", "#4a5364"],
    page: "#0e1015",
    ink: "#edf0f5",
    soft: "#aab3c2",
    line: "#7d8798",
    back: "#f3b65c",
    out: "#5b93ff",
  },
  light: {
    start: ["#ffffff", "#6b7687"],
    agent: ["#f1eeff", "#7a6bef"],
    person: ["#fff3df", "#cf7f12"],
    weir: ["#e4f6f1", "#1b9179"],
    plain: ["#ffffff", "#bcc4d0"],
    tool: ["#ddd6ff", "#7a6bef"],
    mac: ["#ffffff", "#8a94a5"],
    page: "#f4f6f9",
    ink: "#171c26",
    soft: "#4f5a6b",
    line: "#6b7687",
    back: "#a8620a",
    out: "#2e69f5",
  },
};
const FONT =
  "-apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Pretendard', 'Noto Sans KR', 'Segoe UI', sans-serif";

function draw(w, c) {
  const out = [],
    add = (...parts) => out.push(...parts);
  const text = (x, y, words, { size = 17, fill = c.ink, weight = 400, at = "start", mono = false } = {}) =>
    `<text x="${x}" y="${y}" font-size="${size}" font-weight="${weight}" fill="${fill}" text-anchor="${at}"${mono ? ' font-family="ui-monospace, SFMono-Regular, Menlo, monospace"' : ""}>${words}</text>`;
  const box = (x, y, wide, high, [fill, stroke], { dashed = false, r = 14 } = {}) =>
    `<rect x="${x}" y="${y}" width="${wide}" height="${high}" rx="${r}" fill="${fill}" stroke="${stroke}" stroke-width="1.6"${dashed ? ' stroke-dasharray="7 6"' : ""}/>`;
  const line = (d, kind = "line", { dashed = false, both = false } = {}) =>
    `<path d="${d}" fill="none" stroke="${c[kind]}" stroke-width="${kind === "out" ? 3 : 2}"${dashed ? ' stroke-dasharray="7 6"' : ""}${both ? ` marker-start="url(#${kind})"` : ""} marker-end="url(#${kind})"/>`;
  const middle = { at: "middle" },
    soft = { fill: c.soft };

  // Above: the steps, each in the colour of who does it.
  add(text(40, 52, w.way, { size: 22, weight: 700 }));
  const room = w.steps.reduce((n, s) => n + s[3], 0),
    gap = (1120 - room) / (w.steps.length - 1);
  let x = 40;
  const at = w.steps.map(([kind, name, who, wide], i) => {
    const mid = x + wide / 2;
    add(box(x, 74, wide, 86, c[kind]));
    add(text(mid, 111, name, { size: 18.5, weight: 700, ...middle }));
    add(text(mid, 140, who, { size: 16, ...soft, ...middle }));
    if (i) add(line(`M${x - gap + 1} 117H${x - 3}`));
    x += wide + gap;
    return mid;
  });
  // What does not pass goes back to the step that writes the code.
  for (const i of [4, 5])
    add(`<path d="M${at[i]} 160V190" stroke="${c.back}" stroke-width="2" stroke-dasharray="7 6"/>`);
  add(line(`M${at[6]} 160V190H${at[3]}V164`, "back", { dashed: true }));
  add(text((at[3] + at[6]) / 2, 218, w.back, { size: 17, fill: c.back, weight: 600, ...middle }));

  // Below: what is on this computer, and what is not.
  add(text(40, 284, w.where, { size: 22, weight: 700 }));
  add(box(40, 304, 762, 396, c.mac, { r: 20 }));
  add(text(64, 341, w.mac, { size: 19, weight: 700 }));

  add(box(64, 360, 276, 316, c.weir));
  add(text(88, 402, w.app[0], { size: 20, weight: 700 }));
  w.app.slice(1).forEach((t, i) => {
    add(`<circle cx="93" cy="${444 + i * 45}" r="3.5" fill="${c.weir[1]}"/>`);
    add(text(108, 450 + i * 45, t));
  });

  add(box(442, 360, 336, 226, c.agent, { dashed: true }));
  add(text(464, 396, w.tree[0], { size: 20, weight: 700 }));
  add(text(756, 396, "~/.weir/trees/12", { size: 15, at: "end", mono: true, ...soft }));
  add(text(464, 422, w.tree[1], { size: 16, ...soft }));
  add(box(464, 438, 292, 70, c.tool, { r: 11 }));
  add(text(610, 468, w.tool[0], { size: 18.5, weight: 700, ...middle }));
  add(text(610, 493, w.tool[1], { size: 16, ...soft, ...middle }));
  // A lock: this is closed on purpose, and nothing has failed.
  w.walls.forEach((t, i) => {
    const y = 526 + i * 27;
    add(
      `<g stroke="${c.soft}" stroke-width="1.8"><rect x="465" y="${y + 5}" width="12" height="9" rx="2" fill="${c.soft}"/><path d="M467.5 ${y + 5}v-2.5a3.5 3.5 0 0 1 7 0v2.5" fill="none"/></g>`,
    );
    add(text(486, y + 14, t, { size: 15.5 }));
  });

  add(box(442, 604, 336, 42, c.plain, { r: 11 }));
  add(text(610, 631, w.own, { size: 16, ...soft, ...middle }));

  add(line("M342 440H438"), text(390, 429, w.ask, { size: 15.5, ...soft, ...middle }));
  add(line("M440 494H344"), text(390, 518, w.give, { size: 15.5, ...soft, ...middle }));

  // Outside. What leaves this computer looks different from all other lines.
  add(text(1000, 352, w.out, { size: 16, weight: 600, fill: c.out, ...middle }));
  add(line("M766 474H946", "out", { both: true }));
  w.talk.forEach((t, i) => add(text(879, 435 + i * 22, t, { size: 15, ...soft, ...middle })));
  add(box(956, 414, 204, 118, c.plain));
  add(text(1058, 451, w.model[0], { size: 20, weight: 700, ...middle }));
  add(text(1058, 480, w.model[1], { size: 16, ...soft, ...middle }));
  add(text(1058, 503, w.model[2], { size: 16, ...soft, ...middle }));

  add(line("M342 662H946", "out"));
  w.push.forEach((t, i) => add(text(879, 623 + i * 22, t, { size: 15, ...soft, ...middle })));
  add(box(956, 604, 204, 92, c.plain));
  add(text(1058, 643, w.host[0], { size: 20, weight: 700, ...middle }));
  add(text(1058, 672, w.host[1], { size: 16, ...soft, ...middle }));

  const heads = ["line", "back", "out"].map(
    (id) =>
      `<marker id="${id}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="${id === "out" ? 5.5 : 7}" markerHeight="${id === "out" ? 5.5 : 7}" orient="auto-start-reverse"><path d="M1 1L9 5L1 9z" fill="${c[id]}"/></marker>`,
  );
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 732" role="img" aria-label="${w.about}" font-family="${FONT}">
<title>${w.about}</title>
<defs>${heads.join("")}</defs>
<rect width="1200" height="732" rx="24" fill="${c.page}"/>
${out.join("\n")}
</svg>
`;
}

for (const [language, words] of Object.entries(WORDS))
  for (const [look, colours] of Object.entries(LOOKS))
    writeFileSync(
      fileURLToPath(new URL(`../docs/images/${language}/overview-${look}.svg`, import.meta.url)),
      draw(words, colours),
    );

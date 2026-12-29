// Draws the picture of the whole in the README, once for each language: `node scripts/overview.mjs`.
// One drawing with two sets of words, so that the two never tell different things.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const WORDS = {
  ko: {
    about:
      "위: 요청이 설계, 승인, 개발, 테스트, 리뷰, PR, 최종 승인을 거쳐 병합됩니다. 아래: 에이전트는 이 맥의 작업 폴더에서 돕니다.",
    way: "일이 진행되는 순서",
    steps: [
      ["start", "요청", "나, 티켓, 예약"],
      ["agent", "설계", "에이전트"],
      ["person", "계획 승인", "사람"],
      ["agent", "개발", "에이전트"],
      ["weir", "테스트", "Weir"],
      ["agent", "리뷰", "다른 에이전트"],
      ["weir", "PR과 CI", "Weir"],
      ["person", "최종 승인", "사람"],
      ["weir", "병합", "Weir"],
    ],
    back: "안 되면 이유를 들고 개발부터 다시",
    where: "어디서 실행되나",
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
    walls: ["홈 폴더의 다른 파일은 못 봅니다", "명령은 허락 없이 인터넷을 못 씁니다"],
    own: "내가 쓰던 폴더는 그대로입니다",
    model: ["모델", "Anthropic, OpenAI", "또는 내가 정한 주소"],
    talk: "질문과 답",
    host: ["GitHub, GitLab", "PR, CI, 병합"],
    push: "확장이 맡음",
  },
  en: {
    about:
      "Above: a request goes through design, approval, build, tests, review, pull request and final approval to the merge. Below: agents run in a checkout on this Mac.",
    way: "What happens to a request",
    steps: [
      ["start", "Request", "you, a ticket"],
      ["agent", "Design", "agent"],
      ["person", "Plan", "you approve"],
      ["agent", "Build", "agent"],
      ["weir", "Test", "Weir"],
      ["agent", "Review", "another agent"],
      ["weir", "PR and CI", "Weir"],
      ["person", "Result", "you approve"],
      ["weir", "Merge", "Weir"],
    ],
    back: "If not, back to the build with the reasons",
    where: "Where it runs",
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
    walls: ["Your home folder is closed to it", "Commands have no internet by default"],
    own: "Your own folder stays as it is",
    model: ["Model", "Anthropic, OpenAI,", "or an address of yours"],
    talk: "question, answer",
    host: ["GitHub, GitLab", "PR, CI, merge"],
    push: "by an extension",
  },
};

// The colours of the map in the app: who does it.
const OF = {
  start: ["#16233f", "#4d86ff"],
  agent: ["#1f1a3d", "#8b7cff"],
  person: ["#33240f", "#f0a030"],
  weir: ["#0f2a26", "#2bbfa4"],
  plain: ["#1a1e27", "#363d4b"],
};
const INK = "#edf0f5",
  SOFT = "#aab3c2";

const text = (x, y, words, { size = 17, fill = INK, weight = 400, at = "start", mono = false } = {}) =>
  `<text x="${x}" y="${y}" font-size="${size}" font-weight="${weight}" fill="${fill}" text-anchor="${at}"${mono ? ' font-family="ui-monospace, SFMono-Regular, Menlo, monospace"' : ""}>${words}</text>`;
const box = (x, y, w, h, kind, { dashed = false, r = 14 } = {}) =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${OF[kind][0]}" stroke="${OF[kind][1]}" stroke-width="1.6"${dashed ? ' stroke-dasharray="7 6"' : ""}/>`;
const line = (d, colour = "#7d8798", { dashed = false } = {}) =>
  `<path d="${d}" fill="none" stroke="${colour}" stroke-width="2"${dashed ? ' stroke-dasharray="6 6"' : ""} marker-end="url(#${colour === "#7d8798" ? "head" : "back"})"/>`;

function draw(w) {
  const out = [];
  // Above: the steps, each in the colour of who does it.
  out.push(text(40, 52, w.way, { size: 21, weight: 650 }));
  const [wide, gap] = [110, 16],
    x = (i) => 40 + i * (wide + gap);
  w.steps.forEach(([kind, name, who], i) => {
    out.push(box(x(i), 76, wide, 82, kind));
    out.push(text(x(i) + wide / 2, 111, name, { size: 18, weight: 650, at: "middle" }));
    out.push(text(x(i) + wide / 2, 138, who, { size: 14.5, fill: SOFT, at: "middle" }));
    if (i) out.push(line(`M${x(i) - gap + 1} 117H${x(i) - 3}`));
  });
  const [from, to] = [x(6) + wide / 2, x(3) + wide / 2];
  for (const i of [4, 5])
    out.push(`<path d="M${x(i) + wide / 2} 158V186" stroke="#f0a030" stroke-width="2" stroke-dasharray="6 6"/>`);
  out.push(line(`M${from} 158V186H${to}V162`, "#f0a030", { dashed: true }));
  out.push(text((from + to) / 2, 213, w.back, { size: 16, fill: "#f3b65c", at: "middle" }));

  // Below: what is on this computer, and what is not.
  out.push(text(40, 276, w.where, { size: 21, weight: 650 }));
  out.push(
    `<rect x="40" y="298" width="762" height="392" rx="20" fill="#14171e" stroke="#363d4b" stroke-width="1.6"/>`,
  );
  out.push(text(64, 332, w.mac, { size: 17, weight: 650, fill: SOFT }));

  out.push(box(64, 352, 276, 314, "weir"));
  out.push(text(88, 394, w.app[0], { size: 20, weight: 650 }));
  w.app.slice(1).forEach((t, i) => {
    out.push(`<circle cx="93" cy="${436 + i * 45}" r="3.5" fill="#2bbfa4"/>`);
    out.push(text(108, 442 + i * 45, t, { size: 17 }));
  });

  out.push(box(442, 352, 336, 222, "agent", { dashed: true }));
  out.push(text(464, 388, w.tree[0], { size: 20, weight: 650 }));
  out.push(text(756, 388, "~/.weir/trees/12", { size: 14.5, fill: SOFT, at: "end", mono: true }));
  out.push(text(464, 414, w.tree[1], { size: 15.5, fill: SOFT }));
  out.push(
    `<rect x="464" y="430" width="292" height="68" rx="11" fill="#2d2659" stroke="#8b7cff" stroke-width="1.6"/>`,
  );
  out.push(text(610, 459, w.tool[0], { size: 18, weight: 650, at: "middle" }));
  out.push(text(610, 483, w.tool[1], { size: 14.5, fill: "#c4bcf5", at: "middle" }));
  w.walls.forEach((t, i) => {
    out.push(
      `<path d="M466 ${523 + i * 26}l7 7m0-7l-7 7" stroke="#f08a80" stroke-width="2.2" stroke-linecap="round"/>`,
    );
    out.push(text(484, 532 + i * 26, t, { size: 15.5 }));
  });

  out.push(box(442, 594, 336, 42, "plain", { r: 11 }));
  out.push(text(610, 621, w.own, { size: 15.5, fill: SOFT, at: "middle" }));

  out.push(line("M342 432H438"), text(391, 422, w.ask, { size: 15, fill: SOFT, at: "middle" }));
  out.push(line("M440 484H344"), text(391, 507, w.give, { size: 15, fill: SOFT, at: "middle" }));

  // Outside.
  out.push(box(950, 408, 210, 112, "plain"));
  out.push(text(1055, 443, w.model[0], { size: 19, weight: 650, at: "middle" }));
  out.push(text(1055, 471, w.model[1], { size: 15.5, fill: SOFT, at: "middle" }));
  out.push(text(1055, 494, w.model[2], { size: 15.5, fill: SOFT, at: "middle" }));
  out.push(
    `<path d="M764 464H942" stroke="#7d8798" stroke-width="2" marker-start="url(#head)" marker-end="url(#head)"/>`,
  );
  out.push(text(876, 452, w.talk, { size: 15, fill: SOFT, at: "middle" }));
  out.push(box(950, 594, 210, 84, "plain"));
  out.push(text(1055, 630, w.host[0], { size: 19, weight: 650, at: "middle" }));
  out.push(text(1055, 657, w.host[1], { size: 15.5, fill: SOFT, at: "middle" }));
  out.push(line("M342 652H946"));
  out.push(text(876, 641, w.push, { size: 15, fill: SOFT, at: "middle" }));

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 722" role="img" aria-label="${w.about}" font-family="-apple-system, BlinkMacSystemFont, 'Apple SD Gothic Neo', 'Pretendard', 'Noto Sans KR', 'Segoe UI', sans-serif">
<title>${w.about}</title>
<defs>
${[
  ["head", "#7d8798"],
  ["back", "#f0a030"],
]
  .map(
    ([id, c]) =>
      `<marker id="${id}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M1 1L9 5L1 9z" fill="${c}"/></marker>`,
  )
  .join("\n")}
</defs>
<rect width="1200" height="722" rx="24" fill="#0e1015"/>
${out.join("\n")}
</svg>
`;
}

for (const [language, words] of Object.entries(WORDS))
  writeFileSync(fileURLToPath(new URL(`../docs/images/${language}/overview.svg`, import.meta.url)), draw(words));

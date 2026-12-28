// Where everything on the pipeline map goes. A pure function: the same steps
// always give the same picture, in the editor, in a run and in an exported file.
import type { Step, Trigger } from "./types";

export type Lane = "human" | "agent" | "auto";
export type Kind = "agent" | "code" | "gate" | "ask" | "wait";
export interface Crew {
  /** `architect@5`, as the step names it. */
  use?: string;
  name: string;
  model: string;
  provider: "claude" | "openai" | "other";
}
export interface Node {
  id: string;
  name: string;
  kind: Kind;
  lane: Lane;
  x: number;
  y: number;
  w: number;
  h: number;
  crew: Crew[];
  note: string;
  away: string;
  lock: boolean;
  index: number;
}
export interface Edge {
  from: string;
  to: string;
  d: string;
  back?: boolean;
  label?: string;
  lx?: number;
  ly?: number;
  px: number;
  py: number;
}
export interface Band {
  name: string;
  y: number;
  lanes: { lane: Lane; y: number; h: number }[];
}
export interface Layout {
  nodes: Node[];
  edges: Edge[];
  bands: Band[];
  starts: { id: string; name: string; x: number; y: number; w: number; h: number }[];
  width: number;
  height: number;
}

const GAP = 32,
  HOP = 118,
  LEFT = 24,
  NAME = 104,
  HEAD = 26,
  START = 120;
/** About how wide a text is, in pixels at 13.5px. */
const wide = (s: string) => [...s].reduce((n, c) => n + (c.charCodeAt(0) > 0x2e80 ? 13.5 : 7.6), 0);
export const LANES: Lane[] = ["human", "agent", "auto"];
export const kindOf = (s: Step): Kind =>
  (
    ({ "core/agent": "agent", "core/approval": "gate", "core/ask": "ask", "core/wait": "wait" }) as Record<string, Kind>
  )[s.use] ?? "code";
export const laneOf = (k: Kind): Lane => (k === "gate" || k === "ask" ? "human" : k === "agent" ? "agent" : "auto");
const tall = (kind: Kind, crew: number, note: boolean, away: boolean) =>
  44 + (kind === "agent" ? Math.max(1, crew) * 40 + (note ? 22 : 4) : 24) + (away ? 22 : 0);
/** Where this step sends the work back to. */
const backs = (s: Step) =>
  [s.on_fail?.back_to, kindOf(s) === "gate" ? s.chat_with : undefined].filter((x): x is string => !!x && x !== s.id);

/** Cuts a long row into lines of about the same length, and not between a step and the one it goes back to if that can be helped. */
export function lines(steps: Step[], most: number): Step[][] {
  const n = Math.ceil(steps.length / most),
    ideal = steps.length / n,
    best: { cost: number; from: number }[][] = [[{ cost: 0, from: 0 }]];
  for (let line = 1; line <= n; line++) {
    best[line] = [];
    for (let end = line; end <= steps.length; end++)
      for (let from = Math.max(line - 1, end - most); from < end; from++) {
        const before = best[line - 1][from];
        if (!before) continue;
        const cut = steps
            .slice(from, end)
            .reduce((k, s) => k + backs(s).filter((id) => steps.findIndex((x) => x.id === id) < from).length, 0),
          cost = before.cost + (end - from - ideal) ** 2 + cut * 3;
        if (!best[line][end] || cost < best[line][end].cost) best[line][end] = { cost, from };
      }
  }
  const out: Step[][] = [];
  for (let line = n, end = steps.length; line > 0; line--) {
    const { from } = best[line][end];
    out.unshift(steps.slice(from, end));
    end = from;
  }
  return out;
}

type P = [number, number];
/** A line with rounded corners. */
export function path(points: P[]): string {
  let d = `M${points[0][0]} ${points[0][1]}`;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1],
      b = points[i],
      c = points[i + 1];
    if (!c) {
      d += `L${b[0]} ${b[1]}`;
      break;
    }
    const one = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1,
      two = Math.hypot(c[0] - b[0], c[1] - b[1]) || 1,
      r = Math.min(9, one / 2, two / 2);
    d += `L${b[0] - ((b[0] - a[0]) / one) * r} ${b[1] - ((b[1] - a[1]) / one) * r}Q${b[0]} ${b[1]} ${b[0] + ((c[0] - b[0]) / two) * r} ${b[1] + ((c[1] - b[1]) / two) * r}`;
  }
  return d;
}

export function layout(
  steps: Step[],
  triggers: Trigger[],
  crewOf: (use: string) => Crew,
  words: {
    note: (s: Step) => string;
    start: (t: Trigger) => string;
    back: (s: Step, to: Step) => string;
    review: (s: Step) => string;
    away: (to: Step) => string;
  },
  fold = 7,
  /** In a run it matters how far the work is: no ways back, closer rows, and room for how long a step took. */
  run = false,
): Layout {
  // Steps that follow each other and share a group make one band.
  const groups: { name: string; steps: Step[] }[] = [];
  for (const s of steps) {
    const last = groups[groups.length - 1];
    if (last && last.name === (s.group ?? "")) last.steps.push(s);
    else groups.push({ name: s.group ?? "", steps: [s] });
  }
  // A long group is folded like text, into lines of about the same length.
  const bandsOf = groups.flatMap((g) => lines(g.steps, fold).map((l, i) => ({ name: i ? "" : g.name, steps: l })));

  // Wide enough for the names, within reason. The same for every step, so that they line up.
  const more = run ? 42 : 0;
  const names = steps.map((s) => wide(s.name || s.id) + 78 + more);
  const people = steps.flatMap((s) => (s.agents ?? []).map((a) => wide(crewOf(a.use).name) * 0.93 + 56 + more));
  const W = Math.round(Math.min(198 + more, Math.max(170 + more / 2, ...names, ...people)));
  const nodes: Node[] = [],
    edges: Edge[] = [],
    bands: Band[] = [],
    starts: Layout["starts"] = [],
    at = new Map<string, Node>();
  let top = 12;
  bandsOf.forEach((g, b) => {
    const made = g.steps.map((s) => {
      const kind = kindOf(s),
        crew = (s.agents ?? []).map((a) => ({ ...crewOf(a.use), use: a.use })),
        note = words.note(s);
      // A way back into another line is said on the step itself: a wire across the page would only confuse.
      const far = backs(s).find((id) => !g.steps.some((x) => x.id === id)),
        to = far && steps.find((x) => x.id === far),
        away = to && !run ? words.away(to) : "";
      return { s, kind, lane: laneOf(kind), crew, note, away, h: tall(kind, crew.length, !!note, !!away) };
    });
    const used = LANES.filter((l) => made.some((m) => m.lane === l));
    const turns = (lane: Lane) =>
      !run && made.some((m) => m.lane === lane && backs(m.s).some((id) => g.steps.some((x) => x.id === id)));
    let y = top + (g.name ? HEAD : 0);
    const lanes = used.map((lane) => {
      const above = lane === "human" && turns(lane) ? 36 : 30,
        below = lane !== "human" && turns(lane) ? 34 : run ? 10 : 14;
      const h = Math.max(...made.filter((m) => m.lane === lane).map((m) => m.h)) + above + below;
      const out = { lane, y, h, inner: y + above };
      y += h + 6;
      return out;
    });
    let x = b === 0 ? LEFT + START + 28 : NAME,
      prev: (typeof made)[number] | null = null;
    const last: Partial<Record<Lane, number>> = {};
    for (const m of made) {
      if (prev) x += prev.lane === m.lane ? W + GAP : HOP;
      if (last[m.lane] !== undefined) x = Math.max(x, last[m.lane]! + W + GAP);
      last[m.lane] = x;
      const n: Node = {
        id: m.s.id,
        name: m.s.name || m.s.id,
        kind: m.kind,
        lane: m.lane,
        x,
        y: lanes.find((l) => l.lane === m.lane)!.inner,
        w: W,
        h: m.h,
        crew: m.crew,
        note: m.note,
        away: m.away,
        lock: !!m.s.lock,
        index: nodes.length,
      };
      nodes.push(n);
      at.set(n.id, n);
      prev = m;
    }
    bands.push({ name: g.name, y: top, lanes: lanes.map(({ lane, y, h }) => ({ lane, y, h })) });
    top = y + (run ? 28 : 34);
  });
  const width = Math.max(...nodes.map((n) => n.x + W), LEFT + START) + 48;

  const port = 22;
  // Starts stand left of the first step, where reading begins.
  const first = nodes[0];
  (triggers.length ? triggers : [{ use: "core/manual" }]).forEach((t, i) => {
    const h = 34,
      y = (first ? first.y + port - h / 2 : 40) + i * (h + 8);
    starts.push({ id: `${t.use}#${i}`, name: words.start(t), x: LEFT, y, w: START, h });
    if (first) {
      const sy = y + h / 2,
        ty = first.y + port,
        mid = LEFT + START + 16;
      edges.push({
        from: "",
        to: first.id,
        d: path(
          i
            ? [
                [LEFT + START, sy],
                [mid, sy],
                [mid, ty],
              ]
            : [
                [LEFT + START, sy],
                [first.x, ty],
              ],
        ),
        px: 0,
        py: 0,
      });
    }
  });

  for (let i = 0; i < nodes.length - 1; i++) {
    const a = nodes[i],
      b = nodes[i + 1],
      ay = a.y + port,
      by = b.y + port;
    let p: P[], plus: P;
    if (b.x <= a.x) {
      // To the start of the next band, through the gap between them.
      const gap = bands.find((k) => k.lanes.some((l) => b.y >= l.y && b.y < l.y + l.h))!.y - 14,
        right = a.x + W + 18,
        left = b.x - 18;
      p = [
        [a.x + W, ay],
        [right, ay],
        [right, gap],
        [left, gap],
        [left, by],
        [b.x, by],
      ];
      plus = [right, ay + (gap - ay) / 2];
    } else if (a.lane === b.lane) {
      p = [
        [a.x + W, ay],
        [b.x, by],
      ];
      plus = [(a.x + W + b.x) / 2, ay];
    } else {
      const down = b.y > a.y,
        cx = a.x + W - 34 < b.x - 14 ? Math.min(a.x + W / 2, b.x - 22) : a.x + W / 2,
        from = down ? a.y + a.h : a.y;
      if (b.x > a.x + W + 30) {
        const mid = b.x - 20;
        p = [
          [a.x + W, ay],
          [mid, ay],
          [mid, by],
          [b.x, by],
        ];
        plus = [mid, (ay + by) / 2];
      } else {
        p = [
          [cx, from],
          [cx, by],
          [b.x, by],
        ];
        plus = [cx, (from + by) / 2];
      }
    }
    edges.push({ from: a.id, to: b.id, d: path(p), px: plus[0], py: plus[1] });
  }

  // Ways back run along the edge of the lane, dashed and labelled.
  const bandOf = (n: Node) => bands.findIndex((b) => b.lanes.some((l) => n.y >= l.y && n.y < l.y + l.h));
  const taken: { y: number; a: number; b: number }[] = [];
  const back = (from: Node, to: Node, label: string) => {
    if (from.id === to.id) return;
    const up = from.lane === "human",
      near = bandOf(from) === bandOf(to);
    if (!near) return;
    const x1 = from.x + W / 2 + (up ? 0 : 14),
      x2 = to.x + W / 2 - (up ? 0 : 40),
      edgeY = up ? from.y : from.y + from.h;
    let q = up ? edgeY - 17 : edgeY + 17;
    const lo = Math.min(x1, x2),
      hi = Math.max(x1, x2);
    while (taken.some((t) => Math.abs(t.y - q) < 12 && t.a < hi && t.b > lo)) q += up ? -13 : 13;
    taken.push({ y: q, a: lo, b: hi });
    const land = up ? (to.y < q ? to.y + to.h : to.y) : to.y > q ? to.y : to.y + to.h;
    edges.push({
      from: from.id,
      to: to.id,
      back: true,
      label,
      lx: (x1 + x2) / 2,
      ly: q,
      d: path([
        [x1, edgeY],
        [x1, q],
        [x2, q],
        [x2, land],
      ]),
      px: 0,
      py: 0,
    });
  };
  for (const s of run ? [] : steps) {
    const from = at.get(s.id)!;
    const to = s.on_fail?.back_to && at.get(s.on_fail.back_to);
    if (to)
      back(
        from,
        to,
        words.back(
          s,
          steps.find((x) => x.id === to.id)!,
        ),
      );
    const talk = s.chat_with && at.get(s.chat_with);
    if (talk && from.kind === "gate") back(from, talk, words.review(s));
  }
  return { nodes, edges, bands, starts, width, height: top - (run ? 8 : 14) };
}

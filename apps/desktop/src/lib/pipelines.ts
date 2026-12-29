import type { Json, Pipeline, Step } from "./types";
import { t } from "./words";

/** What was used last comes first, then the team standard. The demos are at the end. */
export const inOrder = (list: Json[]) => {
  const rank = (p: Json) => [p.id.startsWith("demo") ? 1 : 0, -(p.recent[0]?.id ?? 0), p.id === "development" ? 0 : 1];
  return [...list].sort((a, b) => {
    const [x, y] = [rank(a), rank(b)];
    return x[0] - y[0] || x[1] - y[1] || x[2] - y[2] || String(a.name).localeCompare(String(b.name));
  });
};

export interface Change {
  kind: "new" | "gone" | "changed" | "moved" | "other";
  name: string;
}
/** What is different between two versions, by the names people gave the steps. */
export function changesOf(before: Pipeline, after: Pipeline): Change[] {
  const named = (s: Step) => s.name || s.id,
    same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b),
    old = new Map(before.steps.map((s) => [s.id, s])),
    now = new Set(after.steps.map((s) => s.id));
  const both = (list: Step[]) => list.filter((s) => old.has(s.id) && now.has(s.id)).map((s) => s.id),
    [was, is] = [both(before.steps), both(after.steps)];
  const out: Change[] = [];
  for (const s of after.steps) {
    const o = old.get(s.id);
    if (!o) out.push({ kind: "new", name: named(s) });
    else if (!same(o, s)) out.push({ kind: "changed", name: named(s) });
  }
  for (const s of before.steps) if (!now.has(s.id)) out.push({ kind: "gone", name: named(s) });
  if (!same(was, is)) out.push({ kind: "moved", name: t("스텝 순서", "The order of the steps") });
  const parts: [keyof Pipeline, string][] = [
    ["name", t("이름", "The name")],
    ["repository", t("레포지토리", "The repository")],
    ["triggers", t("시작 조건", "When it starts")],
    ["notify", t("알림", "Messages")],
    ["instructions", t("모든 에이전트에게 전할 지침", "What every agent is told")],
    ["limits", t("비용 한도", "The cost limit")],
    ["extends", t("팀 표준", "The team standard")],
  ];
  for (const [k, name] of parts) if (!same(before[k], after[k])) out.push({ kind: "other", name });
  return out;
}

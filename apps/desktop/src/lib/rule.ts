// Turning what a review found, or why work was sent back, into a rule that holds from now on.
import { useSyncExternalStore } from "react";
import { call, keep, recall } from "./core";
import { setPath, withRule } from "./edit";
import type { AgentInfo, Json, RunView } from "./types";

/** What may become a rule, and the run it was said in. */
export interface Said {
  text: string;
  run: RunView;
  /** The repository it is about, when the run changes others as well. */
  repository?: { id: string; name: string };
}
let asked: Said | null = null;
const subs = new Set<() => void>();
/** What has been kept since the window opened, so that nobody has to remember which it was. */
let kept = new Set<string>();
const nameOf = (said: Said) => `${said.run.run.id} ${said.text}`;
export const hasKept = (said: Said) => {
  kept = new Set(kept).add(nameOf(said));
  subs.forEach((f) => f());
};
export const useIsKept = (said: Said) =>
  useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => void subs.delete(f);
    },
    () => kept.has(nameOf(said)),
  );
/** Opens the dialog, from wherever something was said. */
export const askRule = (said: Said | null) => {
  asked = said;
  subs.forEach((f) => f());
};
export const useAsked = () =>
  useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => void subs.delete(f);
    },
    () => asked,
  );

/** For whom a rule is: everybody, who works in one repository, or one agent. */
export type For = { kind: "team" } | { kind: "repository"; id: string } | { kind: "agent"; id: string };

export interface Deployed {
  id: string;
  name: string;
  /** The version that is deployed now. */
  number: number;
}
export interface Saved {
  /** Deployed pipelines that follow the rule once they are deployed again. */
  ready: Deployed[];
  /** Those with other changes that nobody has deployed yet, so a person has to look first. */
  open: Deployed[];
  /** Those that have the agent from their team standard, where this new version is not. */
  fixed: Deployed[];
}

/** Adds a rule. Runs that are going on keep to what they began with. */
export async function saveRule(rule: string, to: For): Promise<Saved> {
  const before: Json[] = (await call<Json[]>("pipelines.list")).filter((p) => p.number && p.active);
  let mine = before;
  let fixed: Json[] = [];
  if (to.kind === "team") {
    const { settings } = await call("settings.get");
    await call("settings.save", { settings: { ...settings, instructions: withRule(settings.instructions, rule) } });
    alsoIn("team rules", rule);
  } else if (to.kind === "repository") {
    const { repository } = await call("repositories.get", { id: to.id });
    const instructions = withRule(repository.instructions, rule);
    await call("repositories.save", { id: to.id, repository: { ...repository, instructions } });
    alsoIn(`repository ${to.id}`, rule);
    // One for any repository reads it when work begins.
    mine = before.filter((p) => p.repository === to.id);
  } else {
    const info = (await call<AgentInfo[]>("agents.list")).find((a) => a.id === to.id)!;
    const { text, agent } = await call("agents.get", { id: to.id, version: info.version });
    const next = setPath(text, ["instructions"], withRule(agent.instructions, rule));
    const { version } = await call("agents.save", { id: to.id, text: next });
    // Those that keep to an older version on purpose stay with it.
    const users = new Set(info.used.filter((u) => u.version === info.version).map((u) => u.pipeline));
    const { changed } = await call("agents.upgrade", { id: to.id, version, pipelines: [...users] });
    mine = before.filter((p) => changed.includes(p.id));
    fixed = before.filter((p) => users.has(p.id) && !changed.includes(p.id));
  }
  const clear = (p: Json) => !p.changed && !p.errors;
  const as = (list: Json[]) => list as Deployed[];
  return { ready: as(mine.filter(clear)), open: as(mine.filter((p) => !clear(p))), fixed: as(fixed) };
}
/** Something half written on the page of these rules would take it away again when that is saved. */
function alsoIn(draft: string, rule: string) {
  const kept = recall(draft);
  if (kept?.instructions !== undefined) keep(draft, { ...kept, instructions: withRule(kept.instructions, rule) });
}

// Runs that change several repositories: which one a file is in, and what came of each.
import type { Json, RunView } from "./types";

/** Repositories that are changed together lie side by side, so a path of another one begins with `../` and its name. */
export function placeOf(path: string): { folder: string; rest: string } {
  const [, folder = "", rest = path] = /^\.\.\/([^/]+)\/(.*)$/.exec(path) ?? [];
  return { folder, rest };
}
/** The repositories of a run, as short as a list needs them. */
export const together = (own?: string | null, along?: string[] | null) =>
  !along?.length ? own : along.length > 1 ? `${own} +${along.length}` : `${own} + ${along[0]}`;

const nameOf = (r: Json, id: string): string => r?.name || id;
/** What the folder of a repository is called in Weir. The one that the work is about has none in its paths. */
export function repositoryAt(v: RunView, folder: string): { id: string; name: string } | undefined {
  const other = v.along?.find((a) => a.folder === folder);
  if (other) return { id: other.id, name: nameOf(other.repository, other.id) };
  return v.repository ? { id: v.run.repository, name: nameOf(v.repository, v.run.repository) } : undefined;
}
export const namesOf = (v: RunView) => (v.along ?? []).map((a) => nameOf(a.repository, a.id));

/** What a run did in one repository. */
export interface Part {
  id: string;
  name: string;
  url?: string;
  number?: number;
  merged?: boolean;
  passed?: number;
  failed?: string;
}
/** Each repository of a run in the order in which they are merged, once there is something to say about them. */
export function partsOf(v: RunView): Part[] {
  if (!v.along?.length) return [];
  const found = new Map<string, Json>(),
    steps = v.pipeline.steps.map((s) => s.id),
    done = v.steps.filter((s) => !s.stale && s.status === "done").map((s) => [s.step, s.output?.all]);
  // What a step has done so far comes after what earlier ones have done.
  for (const [step, all] of [...done, ...Object.entries(v.parts ?? {})].sort(
    (a, b) => steps.indexOf(a[0]) - steps.indexOf(b[0]),
  ))
    if (step)
      for (const one of all ?? [])
        found.set(one.repository, { ...found.get(one.repository), failed: undefined, ...one });
  if (!found.size) return [];
  const own = repositoryAt(v, "")!;
  return [...v.along.map((a) => ({ id: a.id, name: nameOf(a.repository, a.id) })), own].map((r) => ({
    ...found.get(r.id),
    ...r,
  }));
}

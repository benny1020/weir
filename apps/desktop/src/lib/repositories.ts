import type { Json, Pipeline } from "./types";

/** Commands that a pipeline calls and a repository does not have. */
export const lacking = (repositories: Json[] | undefined, id: string, needs: string[]) => {
  const now = repositories?.find((r) => r.id === id);
  return now ? needs.filter((c) => !now.repository?.commands?.[c]?.trim()) : [];
};
/** `repository.commands.test` and the like, as far as the steps call them. */
export const calls = (p?: Pipeline) => [
  ...new Set(
    (p?.steps ?? []).flatMap((s) =>
      s.use === "core/command"
        ? [...String(s.with?.run ?? "").matchAll(/repository\.commands\.(\w+)/g)].map((m) => m[1])
        : [],
    ),
  ),
];

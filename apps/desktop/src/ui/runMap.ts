import { useMemo } from "react";
import { modelWord } from "../lib/crew";
import type { Crew } from "../lib/map";
import { marksOf, stepStatus } from "../lib/standing";
import type { RunView, Step } from "../lib/types";
import { providerOf } from "./parts";

/** What the map needs to show a run. Nothing changes here while only the clock moves. */
export function useRunMap(v?: RunView) {
  const plan = JSON.stringify([v?.pipeline.steps, v?.agents, v?.run.source]);
  const fixed = useMemo(() => {
    const [steps, agents, source]: [Step[] | null, RunView["agents"] | null, string | null] = JSON.parse(plan);
    const crew = (use: string): Crew => {
      const a = agents?.[use];
      return { name: a?.name ?? use, model: modelWord(a?.model), provider: providerOf(a?.runner ?? "", a?.model) };
    };
    return { steps: steps ?? [], crew, triggers: [{ use: source && source !== "manual" ? source : "core/manual" }] };
  }, [plan]);
  const status = useMemo(
    () => (v ? Object.fromEntries(v.pipeline.steps.map((s) => [s.id, stepStatus(v, s)])) : {}),
    [v],
  );
  const marks = useMemo(() => (v ? marksOf(v) : {}), [v]);
  return { ...fixed, status, marks };
}

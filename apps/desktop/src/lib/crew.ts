import { useCallback } from "react";
import { providerOf } from "../ui/parts";
import { useCore } from "./core";
import type { Crew } from "./map";
import type { AgentInfo } from "./types";

export const modelWord = (m = "") =>
  m
    .replace(
      /^claude-(opus|sonnet|haiku|fable)-(\d+)-(\d+).*/,
      (_, n, a, b) => `Claude ${n[0].toUpperCase()}${n.slice(1)} ${a}.${b}`,
    )
    .replace(/^gpt-([\d.]+)-?(.*)/, (_, v, n) => `GPT-${v}${n ? ` ${n[0].toUpperCase()}${n.slice(1)}` : ""}`);
/** Name, model and provider of `architect@5`. */
export function useCrew() {
  const { data } = useCore<AgentInfo[]>("agents.list");
  return useCallback(
    (use: string): Crew => {
      const id = use.replace(/@\d+$/, ""),
        a = data?.find((x) => x.id === id)?.agent;
      return {
        name: a?.name ?? id,
        model: modelWord(a?.model) || (a ? "" : use),
        provider: providerOf(a?.runner ?? "", a?.model),
      };
    },
    [data],
  );
}

import { useCallback } from "react";
import { providerOf } from "../ui/parts";
import { useCore } from "./core";
import type { Crew } from "./map";
import type { AgentInfo, ExtensionList } from "./types";
import { t } from "./words";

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

/** What a trigger is called: by its title, for one of an extension. */
export function useStarts() {
  const { data } = useCore<ExtensionList>("extensions.list");
  return useCallback(
    (use: string): string => {
      if (use === "core/manual") return t("직접 시작", "By hand");
      if (use === "core/schedule") return t("예약", "Schedule");
      const [name] = use.split("@"),
        entries = data?.extensions.flatMap((x) => x.entries) ?? [];
      return entries.find((e) => e.use.split("@")[0] === name)?.title || (name.split("/")[1] ?? use);
    },
    [data],
  );
}

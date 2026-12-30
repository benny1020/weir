import { kindOf } from "../lib/map";
import type { Crew } from "../lib/map";
import type { Step } from "../lib/types";
import { t } from "../lib/words";
import { Icon } from "./icons";
import { KIND_COLOR, KIND_ICON, noteOf } from "./Map";

/** A pipeline to read from top to bottom, for a place where its map would be too small. */
export function StepList({
  steps,
  crew,
  several,
}: {
  steps: Step[];
  crew: (use: string) => Crew;
  /** The work is in more than one repository. */
  several?: boolean;
}) {
  // A command that asks for one of the repository, and what is done at its host.
  const each = (s: Step) =>
    s.use.startsWith("host/") || (s.use === "core/command" && /\brepository\./.test(String(s.with?.run ?? "")));
  return (
    <ol className="flow">
      {steps.map((s, i) => {
        const kind = kindOf(s),
          who = (s.agents ?? []).map((a) => crew(a.use).name).join(", "),
          back = s.on_fail?.back_to && steps.find((x) => x.id === s.on_fail!.back_to);
        return (
          <li key={s.id} className={kind === "gate" || kind === "ask" ? "human" : ""}>
            {s.group && s.group !== steps[i - 1]?.group && <h4>{s.group}</h4>}
            <div>
              <span className="tile" style={{ background: KIND_COLOR[kind] }}>
                <Icon name={KIND_ICON[kind]} size={14} width={2} />
              </span>
              <span className="grow">
                <b>{s.name || s.id}</b>
                <span className="sub">
                  {who || noteOf(s)}
                  {several && each(s) && t(", 레포지토리마다", ", in each repository")}
                  {back &&
                    t(
                      `, 통과하지 못하면 ${back.name || back.id}부터 다시`,
                      `, back to ${back.name || back.id} if it fails`,
                    )}
                </span>
              </span>
            </div>
          </li>
        );
      })}
    </ol>
  );
}

import { useState } from "react";
import { call, go, refresh, toast, useAction, useCore, wrong } from "../lib/core";
import { hasRule, visible } from "../lib/edit";
import { askRule, type For, hasKept, type Said, type Saved, saveRule, useAsked, useIsKept } from "../lib/rule";
import type { AgentInfo, Json, RunView } from "../lib/types";
import { repositoryAt } from "../lib/places";
import { t } from "../lib/words";
import { Icon } from "../ui/icons";
import { Button, Dialog, Labelled } from "../ui/parts";

/** Stands beside something that was said about the work. */
export const AsRule = (said: Said) =>
  useIsKept(said) ? (
    <span className="as-rule row">
      <Icon name="check" size={13} width={2.25} />
      {t("규칙으로 남김", "Kept as a rule")}
    </span>
  ) : (
    <button type="button" className="link as-rule" onClick={() => askRule(said)}>
      {t("규칙으로 남기기", "Make it a rule")}
    </button>
  );

export function RuleDialog() {
  const asked = useAsked(),
    [saved, setSaved] = useState<Saved | null>(null);
  const close = () => {
    askRule(null);
    setSaved(null);
  };
  if (!asked) return null;
  return saved ? <Deploy saved={saved} onClose={close} /> : <Write said={asked} onClose={close} onSaved={setSaved} />;
}

function Write({ said, onClose, onSaved }: { said: Said; onClose: () => void; onSaved: (s: Saved) => void }) {
  const place = said.repository ?? repositoryAt(said.run, ""),
    repository = place?.id ?? "",
    crew = agentsOf(said.run);
  const [text, setText] = useState(visible(said.text)),
    [to, setTo] = useState<For["kind"]>(repository ? "repository" : "team"),
    [agent, setAgent] = useState(crew.find((a) => a.codes)?.id ?? crew[0]?.id ?? ""),
    [busy, run] = useAction();
  const { data: team } = useCore<Json>("settings.get"),
    { data: repo } = useCore<Json>(repository ? "repositories.get" : null, { id: repository }),
    { data: agents } = useCore<AgentInfo[]>("agents.list");
  const now = {
    team: team?.settings.instructions,
    repository: repo?.repository.instructions,
    agent: agents?.find((a) => a.id === agent)?.agent?.instructions,
  }[to];
  const known = hasRule(now, text);
  const ways: [For["kind"], string, string][] = [
    ...(repository
      ? [
          [
            "repository",
            t(`${place!.name} 레포지토리`, `The repository ${place!.name}`),
            t("이 레포지토리에서 일하는 모든 에이전트가 따릅니다.", "Every agent that works in it follows the rule."),
          ] as [For["kind"], string, string],
        ]
      : []),
    ["team", t("팀 전체", "The whole team"), t("모든 레포지토리에서 따릅니다.", "It holds in every repository.")],
    ...(crew.length
      ? [
          [
            "agent",
            t("에이전트 하나", "One agent"),
            t(
              "이 에이전트의 지침에만 더하고, 새 버전으로 저장합니다.",
              "Only its instructions change, as a new version.",
            ),
          ] as [For["kind"], string, string],
        ]
      : []),
  ];
  const save = () =>
    run(async () => {
      const where: For = to === "team" ? { kind: to } : { kind: to, id: to === "agent" ? agent : repository };
      const done = await saveRule(text, where);
      hasKept(said);
      refresh();
      if (done.ready.length || done.open.length || done.fixed.length) return onSaved(done);
      toast(t("규칙으로 남겼습니다. 다음 실행부터 따릅니다.", "Kept as a rule. It holds from the next run on."));
      onClose();
    });
  return (
    <Dialog title={t("규칙으로 남기기", "Make it a rule")} onClose={onClose}>
      <Labelled
        label={t("앞으로 지킬 규칙", "The rule from now on")}
        help={t(
          "'~합니다' 꼴의 규칙으로 고쳐 쓰세요. 이번 일에만 맞는 파일 이름이나 줄 번호는 빼는 편이 좋습니다.",
          "Rewrite it as a rule: what to do, not what went wrong. File names and line numbers of this work are better left out.",
        )}
      >
        <textarea rows={4} autoFocus value={text} onChange={(e) => setText(e.target.value)} />
      </Labelled>
      <div className="col" style={{ gap: 8 }} role="radiogroup" aria-label={t("누가 따를까요?", "Who follows it?")}>
        <span className="field">{t("누가 따를까요?", "Who follows it?")}</span>
        {ways.map(([k, name, help]) => (
          <label key={k} className="pick" style={{ alignItems: "flex-start" }}>
            <input type="radio" name="rule" checked={to === k} onChange={() => setTo(k)} style={{ marginTop: 3 }} />
            <span className="grow">
              {name}
              <span className="sub" style={{ display: "block" }}>
                {help}
              </span>
              {k === "agent" && to === "agent" && (
                <select
                  aria-label={t("에이전트", "Agent")}
                  value={agent}
                  onChange={(e) => setAgent(e.target.value)}
                  style={{ marginTop: 8 }}
                >
                  {crew.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
              )}
            </span>
          </label>
        ))}
      </div>
      {known && <p className="note wait">{t("이미 있는 규칙입니다.", "This rule is there already.")}</p>}
      <div className="row">
        <Button kind="pri" busy={busy} disabled={!text.trim() || known} onClick={save}>
          {t("규칙 저장", "Save the rule")}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("그만두기", "Cancel")}
        </Button>
      </div>
    </Dialog>
  );
}

/** The agents of a run, and who of them writes the code: a finding is mostly about that one's work. */
const agentsOf = (v: RunView) => {
  const all = v.pipeline.steps.flatMap((s) =>
    (s.agents ?? []).map((a) => {
      const use = String(typeof a === "string" ? a : a.use),
        id = use.split("@")[0];
      const name = `${v.agents[use]?.name ?? id} (${s.name || s.id})`;
      return { id, name, codes: s.writes === "code" };
    }),
  );
  return [...new Map(all.map((a) => [a.id, a])).values()];
};

/** A deployed pipeline keeps to what it was deployed with, so the rule holds only after the next deployment. */
function Deploy({ saved, onClose }: { saved: Saved; onClose: () => void }) {
  const [on, setOn] = useState(saved.ready.map((p) => p.id)),
    [busy, run] = useAction();
  const deploy = () =>
    run(async () => {
      let done = 0;
      for (const id of on)
        await call("pipelines.deploy", { id, agreed: [] }).then(
          () => done++,
          (e) => wrong(e),
        );
      refresh();
      if (done)
        toast(
          t(`${done}개를 배포했습니다. 다음 실행부터 따릅니다.`, `Deployed ${done}. It holds from the next run on.`),
        );
      onClose();
    });
  return (
    <Dialog
      title={
        saved.ready.length
          ? t("규칙을 저장했습니다. 지금 적용할까요?", "The rule is saved. Apply it now?")
          : t("규칙을 저장했습니다", "The rule is saved")
      }
      onClose={onClose}
    >
      {saved.ready.length > 0 && (
        <>
          <p>
            {t(
              "배포된 파이프라인은 다시 배포해야 새 규칙을 따릅니다. 진행 중인 실행은 그대로 끝납니다.",
              "Deployed pipelines follow the new rule only after they are deployed again. Runs in progress finish as they are.",
            )}
          </p>
          <div className="col">
            {saved.ready.map((p) => (
              <label key={p.id} className="check">
                <input
                  type="checkbox"
                  checked={on.includes(p.id)}
                  onChange={(e) => setOn(e.target.checked ? [...on, p.id] : on.filter((x) => x !== p.id))}
                />
                <span className="grow">{p.name}</span>
                <span className="sub">
                  v{p.number} → v{p.number + 1}
                </span>
              </label>
            ))}
          </div>
        </>
      )}
      <Rest
        list={saved.open}
        text={t(
          "고치던 내용이 있어 직접 보고 배포해야 합니다: ",
          "These have other changes, so look before you deploy: ",
        )}
        onPick={onClose}
      />
      <Rest
        list={saved.fixed}
        text={t(
          "팀 표준이 정한 에이전트를 써서 그대로입니다. 팀이나 레포지토리 규칙으로 남기면 적용됩니다: ",
          "These have the agent from their team standard and stay as they are. A rule for the team or the repository reaches them: ",
        )}
        onPick={onClose}
      />
      <div className="row">
        {saved.ready.length > 0 && (
          <Button kind="pri" busy={busy} disabled={!on.length} onClick={deploy}>
            {t(`${on.length}개 다시 배포`, `Deploy ${on.length} again`)}
          </Button>
        )}
        <Button kind="ghost" onClick={onClose}>
          {saved.ready.length ? t("나중에", "Later") : t("닫기", "Close")}
        </Button>
      </div>
    </Dialog>
  );
}
const Rest = ({ list, text, onPick }: { list: Saved["open"]; text: string; onPick: () => void }) =>
  list.length > 0 && (
    <p className="sub">
      {text}
      {list.map((p) => (
        <button
          type="button"
          key={p.id}
          className="link"
          style={{ marginRight: 8 }}
          onClick={() => {
            onPick();
            go("pipelines", p.id);
          }}
        >
          {p.name}
        </button>
      ))}
    </p>
  );

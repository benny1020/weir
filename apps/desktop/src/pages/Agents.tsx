// The agents, to be made once and placed into steps.
import { Fragment, useState } from "react";
import { call, go, recall, refresh, toast, useAction, useCore } from "../lib/core";
import { modelWord } from "../lib/crew";
import { freeId, setPath, slug } from "../lib/edit";
import type { Agent, AgentInfo, Json } from "../lib/types";
import { t, with_ } from "../lib/words";
import { Button, Dialog, Empty, Labelled, Loading, ProviderMark, providerOf } from "../ui/parts";
import { ByWords } from "../ui/ByWords";
import { AgentForm, type Saved } from "./AgentForm";

export function AgentsPage({ id }: { id?: string }) {
  const { data } = useCore<AgentInfo[]>("agents.list"),
    [making, setMaking] = useState(false),
    // Outlives the editor, which starts over with the new version.
    [saved, setSaved] = useState<Saved | null>(null);
  // The demo's agents have the same names as the real ones, so they come last and under their own heading.
  const demo = (a: AgentInfo) => a.agent?.runner === "demo",
    list = data && [...data.filter((a) => !demo(a)), ...data.filter(demo)],
    now = list?.find((a) => a.id === id) ?? list?.[0],
    /** Whether something was typed and left behind. */
    left = (a: AgentInfo) => a.id !== now?.id && recall(`agent ${a.id}@${a.version}`) !== undefined;
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1 className="grow">{t("에이전트", "Agents")}</h1>
        <span className="sub">
          {t("미리 만들어 두고 스텝에 골라 넣습니다", "Make them once, then place them into steps")}
        </span>
        <Button kind="pri" icon="plus" onClick={() => setMaking(true)}>
          {t("새 에이전트", "New agent")}
        </Button>
      </div>
      {!list ? (
        <Loading />
      ) : !list.length ? (
        <Empty title={t("아직 에이전트가 없습니다", "No agents yet")} />
      ) : (
        <div className="split">
          <div
            className="scroll list names"
            style={{
              flex: "none",
              borderRight: "1px solid var(--line)",
              padding: 8,
              display: "flex",
              flexDirection: "column",
              gap: 2,
            }}
          >
            {list.map((a, i) => (
              <Fragment key={a.id}>
                {demo(a) && !demo(list[i - 1] ?? a) && (
                  <h3 className="sub" style={{ padding: "14px 12px 4px", fontWeight: 500 }}>
                    {t("시연에 쓰는 에이전트", "Used by the demo")}
                  </h3>
                )}
                <button
                  type="button"
                  className="item"
                  aria-current={a.id === now?.id}
                  onClick={() => go("agents", a.id)}
                >
                  <span
                    className={left(a) ? "tile unsaved" : "tile"}
                    title={left(a) ? t("저장 안 됨", "Not saved") : undefined}
                    style={{ width: 32, height: 32, borderRadius: 9, background: a.agent?.color || "var(--blue)" }}
                  >
                    {(a.agent?.name ?? a.id)[0]}
                  </span>
                  <span className="grow">
                    <b className="cut" style={{ display: "block", fontWeight: 600, fontSize: 13.5 }}>
                      {a.agent?.name ?? a.id}
                    </b>
                    <span className="sub row" style={{ gap: 5 }}>
                      {a.error ? (
                        <span style={{ color: "var(--red-ink)" }}>{t("파일 오류", "File has a mistake")}</span>
                      ) : (
                        <>
                          <Mark a={a.agent!} />
                          <span className="cut">
                            {a.agent!.runner === "demo"
                              ? t("시연", "Demo")
                              : modelWord(a.agent!.model) || a.agent!.runner}
                          </span>
                        </>
                      )}
                    </span>
                  </span>
                </button>
              </Fragment>
            ))}
          </div>
          {now && <AgentEditor key={`${now.id}@${now.version}`} info={now} onSaved={setSaved} />}
        </div>
      )}
      {saved && <Move {...saved} onClose={() => setSaved(null)} />}
      {making && <NewAgent taken={data?.map((a) => a.id) ?? []} onClose={() => setMaking(false)} />}
    </div>
  );
}
const Mark = ({ a }: { a: Agent }) => <ProviderMark provider={providerOf(a.runner, a.model)} />;

function AgentEditor({ info, onSaved }: { info: AgentInfo; onSaved: (s: Saved) => void }) {
  const [version, setVersion] = useState(info.version),
    { data } = useCore<Json>("agents.get", { id: info.id, version });
  if (!data) return <Loading />;
  return (
    <AgentForm key={version} info={info} version={version} text0={data.text} onVersion={setVersion} onSaved={onSaved} />
  );
}

function Move({ info, version, onClose }: { info: AgentInfo; version: number; onClose: () => void }) {
  const all = [...new Map(info.used.map((u) => [u.pipeline, u])).values()],
    [on, setOn] = useState(all.map((u) => u.pipeline)),
    [busy, run] = useAction();
  return (
    <Dialog title={t(`${with_(`v${version}`, "으로", "로")} 저장했습니다`, `Saved as v${version}`)} onClose={onClose}>
      <p>
        {t(
          "이 에이전트를 쓰는 파이프라인도 새 버전으로 올릴까요? 올린 뒤 배포해야 실행에 적용됩니다.",
          "Move the pipelines that use this agent to the new version? It takes effect once they are deployed.",
        )}
      </p>
      <div className="col">
        {all.map((u) => (
          <label key={u.pipeline} className="check">
            <input
              type="checkbox"
              checked={on.includes(u.pipeline)}
              onChange={(e) => setOn(e.target.checked ? [...on, u.pipeline] : on.filter((x) => x !== u.pipeline))}
            />
            {u.name}
            <span className="sub">
              v{u.version} → v{version}
            </span>
          </label>
        ))}
      </div>
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          disabled={!on.length}
          onClick={() =>
            run(async () => {
              await call("agents.upgrade", { id: info.id, version, pipelines: on });
              refresh("agents.", "pipelines.");
              toast(t("올렸습니다. 파이프라인에서 확인하고 배포하세요.", "Moved. Check the pipelines, then deploy."));
              onClose();
            })
          }
        >
          {t("올리기", "Move")}
        </Button>
        <Button kind="ghost" onClick={onClose}>
          {t("나중에", "Later")}
        </Button>
      </div>
    </Dialog>
  );
}

function NewAgent({ taken, onClose }: { taken: string[]; onClose: () => void }) {
  const [name, setName] = useState(""),
    [from, setFrom] = useState(""),
    [busy, run] = useAction(),
    { data } = useCore<AgentInfo[]>("agents.list");
  const make = () =>
    run(async () => {
      const src = data?.find((a) => a.id === from),
        text = src
          ? setPath((await call("agents.get", { id: src.id, version: src.version })).text, ["name"], name)
          : `name: ${JSON.stringify(name)}\nrunner: claude-code\nmodel: claude-sonnet-5-6\ncolor: "#026AA2"\ninstructions: |\n  ${t("무엇을 어떻게 할지 적으세요.", "Say what it should do, and how.")}\n`;
      const id = freeId(taken, slug(name) || "agent");
      await call("agents.save", { id, text });
      // Before going there, or another agent would be on that page for a moment and take what is typed.
      await refresh("agents.");
      onClose();
      go("agents", id);
    });
  return (
    <Dialog title={t("새 에이전트", "New agent")} onClose={onClose}>
      <Labelled label={t("이름", "Name")}>
        <input
          type="text"
          autoFocus
          value={name}
          placeholder={t("예: 접근성 리뷰어", "For example: Accessibility reviewer")}
          onChange={(e) => setName(e.target.value)}
        />
      </Labelled>
      <Labelled label={t("바탕으로 삼을 에이전트", "Start from")}>
        <select value={from} onChange={(e) => setFrom(e.target.value)}>
          <option value="">{t("빈 에이전트", "Blank")}</option>
          {data?.map((a) => (
            <option key={a.id} value={a.id}>
              {a.agent?.name ?? a.id}
            </option>
          ))}
        </select>
      </Labelled>
      <div>
        <Button kind="pri" busy={busy} disabled={!name.trim()} onClick={make}>
          {t("만들기", "Create")}
        </Button>
      </div>
      <ByWords />
    </Dialog>
  );
}

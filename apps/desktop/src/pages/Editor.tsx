import { useCallback, useEffect, useRef, useState } from "react";
import {
  call,
  forget,
  go,
  keep,
  recall,
  refresh,
  saveText,
  toast,
  useAction,
  useCore,
  useKept,
  wrong,
} from "../lib/core";
import { useCrew, useStarts } from "../lib/crew";
import { addStep, freeId, hasStep, moveStep, removeStep, setStep, setTop } from "../lib/edit";
import { kindOf } from "../lib/map";
import { DeployDialog, Leaving } from "./Deploy";
import { PickRepository } from "./Start";
import type { AgentInfo, Entry, Extension, ExtensionList, Issue, Json, Pipeline, Outside, Step } from "../lib/types";
import { said } from "../lib/said";
import { t, with_ } from "../lib/words";
import { Icon } from "../ui/icons";
import { KIND_COLOR, KIND_ICON, makeLayout, PipelineMap, toSvg } from "../ui/Map";
import { Button, Dialog, Form, Labelled, Lines, Loading, Problem, Seg, Switch, Text } from "../ui/parts";
import { saveSecrets } from "./Settings";

/** Builds a pipeline by pointing at the map. Every change is a change to the YAML file. */
/** `name=value` on each line. */
const pairs = (lines: string[]) =>
  lines.length
    ? Object.fromEntries(lines.map((x) => [x.split("=")[0].trim(), x.split("=").slice(1).join("=").trim()]))
    : undefined;

export function EditorPage({ id }: { id: string }) {
  const { data, error } = useCore<Json>("pipelines.get", { id });
  if (error && !data)
    return (
      <div className="sheet">
        <Problem text={error} />
      </div>
    );
  if (!data)
    return (
      <div className="sheet">
        <Loading />
      </div>
    );
  return <Editor key={id} id={id} data={data} />;
}

function Editor({ id, data }: { id: string; data: Json }) {
  // An edit left behind here, as long as the file is still the one it was made on. Otherwise ⌘Z brings it back.
  const [draft] = useState<{ text: string; from: string } | undefined>(() => recall(`pipeline ${id}`)),
    fits = draft?.from === data.text;
  const [text, setText] = useState<string>(draft && fits ? draft.text : data.text),
    [checked, setChecked] = useState<{ pipeline: Pipeline | null; issues: Issue[]; reach?: Outside[] }>({
      pipeline: data.pipeline,
      issues: data.issues,
      reach: data.reach,
    }),
    [past, setPast] = useState<string[]>(draft && !fits ? [draft.text] : []);
  const [view, setView] = useState<"map" | "yaml">("map"),
    [sel, setSel] = useState(""),
    [adding, setAdding] = useState<{ after: string | null; at: { x: number; y: number } } | null>(null),
    [play, setPlay] = useState<number | null>(null),
    [test, setTest] = useState(false),
    [asking, setAsking] = useState(false),
    [busy, run] = useAction();
  const crew = useCrew(),
    starts = useStarts(),
    { data: ext } = useCore<ExtensionList>("extensions.list"),
    { data: agents } = useCore<AgentInfo[]>("agents.list"),
    { data: repos } = useCore<Json[]>("repositories.list"),
    { data: secrets } = useCore<string[]>("secrets.list");
  const good = useRef<Pipeline | null>(data.pipeline);
  if (checked.pipeline) good.current = checked.pipeline;
  const p = good.current,
    steps = p?.steps ?? [],
    triggers = p?.triggers ?? [],
    extended = !!p?.extends;
  // Checked and saved a moment after the last change. A run never reads this file, only what was deployed.
  const last = useRef(data.text),
    ask = useRef(0),
    begun = useRef(false);
  useEffect(() => {
    // As the page opens with it, the file has been looked at. After that every change counts, also one that goes back:
    // what it goes back from may be on its way to the disk.
    const same = !begun.current && text === data.text;
    begun.current = true;
    if (same) return;
    const n = ++ask.current,
      timer = setTimeout(async () => {
        try {
          const r = await call("pipelines.check", { id, text });
          if (n !== ask.current) return;
          setChecked(r);
          if (r.pipeline) {
            await call("pipelines.save", { id, text });
            last.current = text;
            refresh("pipelines.");
          }
        } catch (e) {
          wrong(e as Error);
        }
      }, 220);
    return () => clearTimeout(timer);
  }, [text]);
  // Leaving the page: save what the timer had not come to, and keep what is not a pipeline yet.
  const latest = useRef(text);
  latest.current = text;
  useEffect(() => {
    if (draft && !fits)
      toast(
        t(
          "그 사이 파일이 바뀌어 새 내용을 보여 드립니다. 저장하지 않은 편집은 ⌘Z로 볼 수 있습니다.",
          "The file has changed since, so this is the new one. Press ⌘Z to see the edit you had not saved.",
        ),
      );
    forget(`pipeline ${id}`);
    return () => {
      const left = latest.current;
      if (left === last.current) return;
      const mine = { text: left, from: last.current };
      keep(`pipeline ${id}`, mine);
      call("pipelines.check", { id, text: left })
        .then(async (r) => {
          if (!r.pipeline)
            return toast(
              t(
                "아직 형식이 맞지 않아 저장하지 않았습니다. 돌아오면 그대로 있습니다.",
                "Not saved, because it is not a valid pipeline yet. It is still there when you come back.",
              ),
              "bad",
            );
          await call("pipelines.save", { id, text: left });
          if (recall(`pipeline ${id}`) === mine) forget(`pipeline ${id}`);
          refresh("pipelines.");
        })
        .catch(wrong);
    };
  }, [id]);
  const change = useCallback(
    (fn: (t: string) => string) => {
      try {
        const next = fn(text);
        if (next !== text) {
          setPast((x) => [...x.slice(-60), text]);
          setText(next);
        }
      } catch (e) {
        wrong(e as Error);
      }
    },
    [text],
  );
  const undo = () => {
    const b = past[past.length - 1];
    if (b !== undefined) {
      setPast(past.slice(0, -1));
      setText(b);
    }
  };
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "z" && !(e.target as HTMLElement).matches("input, textarea")) {
        e.preventDefault();
        undo();
      }
      if (e.key === "Escape") setAdding(null);
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  });
  useEffect(() => {
    if (play === null) return;
    if (play > steps.length) {
      setPlay(null);
      return;
    }
    const timer = setTimeout(() => setPlay(play + 1), steps[play]?.use === "core/approval" ? 1700 : 950);
    return () => clearTimeout(timer);
  }, [play, steps.length]);
  const errors = checked.issues.filter((i) => i.error),
    changed = data.deployed !== text,
    step = steps.find((s) => s.id === sel);
  const status =
    play === null
      ? undefined
      : Object.fromEntries(
          steps.map((s, i) => [
            s.id,
            i < play
              ? "done"
              : i === play
                ? s.use === "core/approval" || s.use === "core/ask"
                  ? "waiting"
                  : "running"
                : "later",
          ]),
        );
  const says =
    play === null || !steps[play]
      ? ""
      : `${steps[play].name || steps[play].id}: ${{ agent: t("에이전트가 일합니다", "an agent works"), code: t("자동으로 실행됩니다", "runs on its own"), gate: t("멈추고 사람의 승인을 기다립니다", "stops until a person approves"), ask: t("사람의 답을 기다립니다", "waits for an answer"), wait: t("정한 시간을 기다립니다", "waits for the set time") }[kindOf(steps[play])]}`;
  const add = (s: Partial<Step> & { use: string }, base: string) => {
    const nid = freeId(
        steps.map((x) => x.id),
        base,
      ),
      prev = steps.find((x) => x.id === adding!.after);
    change((x) =>
      addStep(x, adding!.after, { id: nid, ...(prev?.group ? { group: prev.group } : {}), ...s } as Step, extended),
    );
    setSel(nid);
    setAdding(null);
  };
  const leaving = (checked.reach ?? []).filter((r) => r.new && r.kind === "secret");
  const deploy = (what = text, back?: number) =>
    run(async () => {
      const before = data.number ? { number: data.number as number, text: data.deployed as string } : undefined;
      if (back) {
        setPast((x) => [...x.slice(-60), latest.current]);
        setText(what);
      }
      await call("pipelines.save", { id, text: what });
      // It says yes to what is on the screen. When there is more to it by now, that is shown first.
      const r = await call("pipelines.deploy", { id, agreed: back ? [] : leaving }).catch(async (e: Error) => {
        if (!/somewhere new/.test(e.message)) throw e;
        setChecked(await call("pipelines.check", { id, text: what }));
        setAsking(true);
      });
      if (!r) return;
      const v = with_(`v${r.number}`, "으로", "로");
      setAsking(false);
      refresh("pipelines.", "secrets.", "overview");
      if (back) return toast(t(`v${back}의 내용을 ${v} 배포했습니다`, `Deployed v${back} again, as v${r.number}`));
      toast(
        t(`${v} 배포했습니다. 새 실행부터 적용됩니다.`, `Deployed as v${r.number}. New runs use it.`),
        "ok",
        before && {
          name: t(`${with_(`v${before.number}`, "으로", "로")} 되돌리기`, `Back to v${before.number}`),
          run: () => void deploy(before.text, before.number),
        },
      );
    });
  return (
    <div className="grow" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      <div className="sheet" style={{ flex: "none" }}>
        <div data-tauri-drag-region className="bar" style={{ borderBottom: 0 }}>
          <Button kind="ghost" icon="undo" name={t("목록으로", "Back to the list")} onClick={() => go("pipelines")} />
          <div className="grow" style={{ minWidth: 150 }}>
            <h1 className="cut">{p?.name ?? id}</h1>
            <div className="sub cut">
              {[
                p?.repository === "any" ? t("모든 레포지토리", "Any repository") : p?.repository,
                p?.extends && t(`팀 표준 ${p.extends} 기반`, `based on the standard ${p.extends}`),
              ]
                .filter(Boolean)
                .join(", ")}
            </div>
          </div>
          <Seg
            label={t("보기", "View")}
            value={view}
            onChange={setView}
            options={[
              ["map", t("지도", "Map")],
              ["yaml", "YAML"],
            ]}
          />
          <Button kind="ghost" icon="history" onClick={() => go("history", id)}>
            {t("실행 이력", "Past runs")}
          </Button>
          <span className="grow" style={{ minWidth: 0, textAlign: "right" }}>
            {errors.length ? (
              <button
                type="button"
                className="chip bad"
                onClick={() => {
                  if (errors[0].step) setSel(errors[0].step);
                  else setView("yaml");
                }}
              >
                {t(`고칠 곳 ${errors.length}`, `${errors.length} to fix`)}
              </button>
            ) : (
              <span className="sub">
                {!data.number
                  ? t("아직 배포하지 않음", "Not deployed yet")
                  : changed
                    ? t(`${with_(`v${data.number}`, "과", "와")} 다름`, `Differs from v${data.number}`)
                    : t(`배포된 ${with_(`v${data.number}`, "과", "와")} 같음`, `Same as v${data.number}`)}
              </span>
            )}
          </span>
          <Button kind="ghost" icon="redo" name={t("되돌리기 ⌘Z", "Undo ⌘Z")} disabled={!past.length} onClick={undo} />
          <Button icon="play" disabled={!!errors.length || !steps.length} onClick={() => setTest(true)}>
            {t("시험 실행", "Test run")}
          </Button>
          <Button
            kind="pri"
            busy={busy}
            disabled={!!errors.length || (!changed && data.number) || !steps.length}
            // The first version changes nothing for anybody, unless a secret leaves with it.
            onClick={() => (data.number || leaving.length ? setAsking(true) : void deploy())}
          >
            {t("배포", "Deploy")}
          </Button>
        </div>
      </div>
      <div style={{ flex: 1, minHeight: 0, display: "flex", gap: 8 }}>
        <div className="sheet">
          {view === "yaml" ? (
            <Yaml
              text={text}
              issues={checked.issues}
              onChange={(x) => {
                setPast((h) => [...h.slice(-60), text]);
                setText(x);
              }}
              name={`${id}.yml`}
            />
          ) : (
            <PipelineMap
              steps={steps}
              triggers={triggers}
              crew={crew}
              selected={sel}
              status={status}
              onSelect={(s) => {
                setSel(s);
                setAdding(null);
                setPlay(null);
              }}
              adding={adding?.after ?? null}
              onAdd={
                play === null
                  ? (after, at) => setAdding(adding && adding.after === after ? null : { after, at })
                  : undefined
              }
              tools={
                <>
                  {play === null ? (
                    <Counts steps={steps} />
                  ) : (
                    <span role="status" style={{ fontWeight: 500 }}>
                      {says}
                    </span>
                  )}
                  <span className="row" style={{ gap: 2 }}>
                    <Button
                      small
                      kind="ghost"
                      icon={play === null ? "play" : "stop"}
                      onClick={() => {
                        setAdding(null);
                        setPlay(play === null ? 0 : null);
                      }}
                    >
                      {play === null ? t("흐름 재생", "Play it") : t("멈추기", "Stop")}
                    </Button>
                    <Button
                      small
                      kind="ghost"
                      icon="file"
                      name={t("그림으로 저장", "Save as a picture")}
                      onClick={() =>
                        saveText(
                          `${id}.svg`,
                          toSvg(makeLayout(steps, triggers, crew, starts), p?.name ?? id),
                          "image/svg+xml",
                        )
                      }
                    />
                  </span>
                </>
              }
            >
              {(place) =>
                adding && (
                  <AddMenu
                    style={place(adding.at.x, adding.at.y)}
                    ext={ext}
                    agents={agents ?? []}
                    onAdd={add}
                    talk={
                      [...steps]
                        .slice(0, steps.findIndex((s) => s.id === adding.after) + 1)
                        .reverse()
                        .find((s) => s.use === "core/agent")?.id
                    }
                  />
                )
              }
            </PipelineMap>
          )}
        </div>
        <aside className="sheet" style={{ flex: "none", width: 356 }}>
          {step ? (
            <Inspector
              key={step.id}
              step={step}
              steps={steps}
              issues={checked.issues.filter((i) => i.step === step.id)}
              own={hasStep(text, step.id)}
              extended={extended}
              agents={agents ?? []}
              entry={[...(ext?.host.entries ?? []), ...(ext?.extensions ?? []).flatMap((x) => x.entries)].find(
                (e) => e.use.split("@")[0] === step.use.split("@")[0],
              )}
              secrets={secrets ?? []}
              set={(k, v) => change((x) => setStep(x, step.id, k, v))}
              onRemove={() => {
                change((x) => removeStep(x, step.id));
                setSel("");
              }}
              onMove={(by) => change((x) => moveStep(x, step.id, by))}
            />
          ) : (
            <Whole
              p={p}
              issues={checked.issues.filter((i) => !i.step)}
              ext={ext?.extensions ?? []}
              repos={repos ?? []}
              secrets={secrets ?? []}
              states={data.triggers}
              set={(k, v) => change((x) => setTop(x, k, v))}
              onDelete={() =>
                run(async () => {
                  await call("pipelines.delete", { id });
                  refresh("pipelines.");
                  go("pipelines");
                })
              }
            />
          )}
        </aside>
      </div>
      {test && <TestRun id={id} text={text} reach={leaving} onClose={() => setTest(false)} />}
      {asking && p && (
        <DeployDialog
          number={data.number}
          before={data.deployed}
          now={p}
          reach={leaving}
          busy={busy}
          onClose={() => setAsking(false)}
          onDeploy={() => void deploy()}
        />
      )}
    </div>
  );
}
const Counts = ({ steps }: { steps: Step[] }) => {
  const n = { human: 0, agent: 0, auto: 0 };
  steps.forEach((s) => {
    const k = kindOf(s);
    n[k === "gate" || k === "ask" ? "human" : k === "agent" ? "agent" : "auto"]++;
  });
  return (
    <>
      {(
        [
          ["human", t("사람이 결정", "People decide")],
          ["agent", t("에이전트", "Agents")],
          ["auto", t("자동", "Automatic")],
        ] as const
      ).map(([k, w]) => (
        <span className="key" key={k}>
          <i style={{ background: `var(--${k})` }} />
          {w} <b>{n[k]}</b>
        </span>
      ))}
    </>
  );
};

function AddMenu({
  style,
  ext,
  agents,
  onAdd,
  talk,
}: {
  style: { left: number; top: number };
  ext?: ExtensionList;
  agents: AgentInfo[];
  onAdd: (s: Partial<Step> & { use: string }, id: string) => void;
  talk?: string;
}) {
  const items: [string, string, keyof typeof KIND_ICON, () => void][] = [
    [
      t("에이전트", "Agent"),
      t("한 명이나 여러 명이 일합니다", "One or more agents work"),
      "agent",
      () =>
        onAdd(
          {
            name: t("새 스텝", "New step"),
            use: "core/agent",
            agents: agents[0] ? [{ use: `${agents[0].id}@${agents[0].version}` }] : [],
          },
          "step",
        ),
    ],
    [
      t("사람 승인", "Approval"),
      t("산출물을 보고 결정할 때까지 멈춥니다", "Stops until a person decides"),
      "gate",
      () =>
        onAdd(
          { name: t("승인", "Approval"), use: "core/approval", show: talk ? [talk] : [], chat_with: talk },
          "approval",
        ),
    ],
    [
      t("명령 실행", "Command"),
      t("테스트나 빌드 같은 명령", "A command such as a test or a build"),
      "code",
      () => onAdd({ name: t("명령", "Command"), use: "core/command", with: { run: "echo ok" } }, "command"),
    ],
    [
      t("HTTP 호출", "HTTP call"),
      t("주소 하나로 다른 서비스를 부릅니다", "Calls another service"),
      "code",
      () => onAdd({ name: t("호출", "Call"), use: "core/http", with: { url: "https://", method: "POST" } }, "http"),
    ],
    [
      t("사람에게 묻기", "Question"),
      t("답을 받을 때까지 멈춥니다", "Stops until it is answered"),
      "ask",
      () =>
        onAdd(
          {
            name: t("질문", "Question"),
            use: "core/ask",
            with: { question: t("무엇을 확인할까요?", "What should be checked?") },
          },
          "ask",
        ),
    ],
    [
      t("기다리기", "Wait"),
      t("정한 시간 뒤에 이어 갑니다", "Goes on after some time"),
      "wait",
      () => onAdd({ name: t("기다리기", "Wait"), use: "core/wait", with: { for: "30m" } }, "wait"),
    ],
  ];
  // What every host has is offered once. The steps of one of them would only work there.
  const host = ext?.host.entries.map((e) => ({ e, from: ext.host.title })) ?? [],
    shared = new Set(host.map(({ e }) => e.id)),
    offered = (x: Extension) =>
      x.entries.filter((e) => e.kind === "step" && !(x.provides.includes("host") && shared.has(e.id))),
    from = (x: Extension) => `${x.title}${x.dev ? t(", 개발 중", ", in development") : ""}`,
    more = [...host, ...(ext?.extensions ?? []).flatMap((x) => offered(x).map((e) => ({ e, from: from(x) })))];
  return (
    <div className="pop scroll" style={style} role="menu">
      <h4>{t("기본", "Built in")}</h4>
      {items.map(([n, d, k, f]) => (
        <button type="button" role="menuitem" key={n} onClick={f}>
          <i style={{ background: KIND_COLOR[k] }}>
            <Icon name={KIND_ICON[k]} size={14} width={2} />
          </i>
          <span>
            <b style={{ fontWeight: 600 }}>{n}</b>
            <small>{d}</small>
          </span>
        </button>
      ))}
      <h4>{t("설치한 확장", "Extensions")}</h4>
      {more.map(({ e, from }) => (
        <button
          type="button"
          role="menuitem"
          key={e.use}
          onClick={() => onAdd({ name: e.title || e.id, use: e.use }, e.id)}
        >
          <i style={{ background: KIND_COLOR.code }}>
            <Icon name="blocks" size={14} width={2} />
          </i>
          <span>
            <b style={{ fontWeight: 600 }}>{e.title || e.id}</b>
            <small>{from}</small>
          </span>
        </button>
      ))}
      <button type="button" role="menuitem" onClick={() => go("extensions")}>
        <i style={{ background: "var(--hold)" }}>
          <Icon name="plus" size={14} width={2} />
        </i>
        <span>
          <b style={{ fontWeight: 600 }}>{t("직접 만들기", "Make your own")}</b>
        </span>
      </button>
    </div>
  );
}

function Yaml({
  text,
  issues,
  onChange,
  name,
}: {
  text: string;
  issues: Issue[];
  onChange: (t: string) => void;
  name: string;
}) {
  const [draft, setDraft] = useState(text),
    lines = draft.split("\n").length,
    gutter = useRef<HTMLPreElement>(null);
  useEffect(() => setDraft(text), [text]);
  const bad = new Set(issues.filter((i) => i.error && i.line).map((i) => i.line));
  return (
    <div style={{ display: "flex", flexDirection: "column", flex: 1, minHeight: 0 }}>
      <div data-tauri-drag-region className="bar" style={{ minHeight: 46 }}>
        <span className="mono grow">{name}</span>
        <Button
          small
          icon="layers"
          onClick={() => {
            void navigator.clipboard.writeText(draft);
            toast(t("복사했습니다", "Copied"));
          }}
        >
          {t("복사", "Copy")}
        </Button>
        <Button small icon="up" onClick={() => saveText(name, draft, "text/yaml")}>
          {t("파일로 저장", "Save as a file")}
        </Button>
      </div>
      <div style={{ flex: 1, minHeight: 0, display: "flex" }}>
        <pre
          ref={gutter}
          aria-hidden
          className="mono"
          style={{
            margin: 0,
            padding: "14px 10px 40px 16px",
            textAlign: "right",
            color: "var(--faint)",
            overflow: "hidden",
            fontSize: 12.5,
            lineHeight: "21px",
            userSelect: "none",
          }}
        >
          {Array.from({ length: lines }, (_, i) => (
            <span key={i} style={{ display: "block", color: bad.has(i + 1) ? "var(--red-ink)" : undefined }}>
              {bad.has(i + 1) ? "● " : ""}
              {i + 1}
            </span>
          ))}
        </pre>
        <textarea
          aria-label="YAML"
          className="mono scroll"
          wrap="off"
          spellCheck={false}
          value={draft}
          style={{
            flex: 1,
            border: 0,
            outline: 0,
            background: "none",
            resize: "none",
            borderRadius: 0,
            padding: "14px 16px 40px 6px",
            lineHeight: "21px",
            fontSize: 12.5,
          }}
          onScroll={(e) => {
            if (gutter.current) gutter.current.scrollTop = e.currentTarget.scrollTop;
          }}
          onChange={(e) => {
            setDraft(e.target.value);
            onChange(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Tab") {
              e.preventDefault();
              const el = e.currentTarget,
                s = el.selectionStart;
              el.setRangeText("  ", s, el.selectionEnd, "end");
              setDraft(el.value);
              onChange(el.value);
            }
          }}
        />
      </div>
      {issues.length > 0 && (
        <div className="scroll" style={{ maxHeight: 170, borderTop: "1px solid var(--line)", padding: "8px 16px" }}>
          {issues.map((i, k) => (
            <div key={k} className="row" style={{ padding: "4px 0", fontSize: 13 }}>
              <i className={`dot ${i.error ? "bad" : "wait"}`} />
              {i.line && (
                <span className="sub" style={{ width: 52 }}>
                  {t(`${i.line}줄`, `line ${i.line}`)}
                </span>
              )}
              <span>{said(i.message)}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

const Block = ({ title, children }: { title: string; children: React.ReactNode }) => (
  <section className="sect">
    <h3>{title}</h3>
    {children}
  </section>
);

function Inspector({
  step,
  steps,
  issues,
  own,
  extended,
  agents,
  entry,
  secrets,
  set,
  onRemove,
  onMove,
}: {
  step: Step;
  steps: Step[];
  issues: Issue[];
  own: boolean;
  extended: boolean;
  agents: AgentInfo[];
  entry?: Entry;
  secrets: string[];
  set: (k: string, v: Json) => void;
  onRemove: () => void;
  onMove: (by: -1 | 1) => void;
}) {
  const kind = kindOf(step),
    i = steps.indexOf(step),
    before = steps.slice(0, i),
    inherited = extended && (!own || step.lock),
    many = (step.agents?.length ?? 0) > 1;
  const name = (s: Step) => s.name || s.id,
    withs = step.with ?? {},
    put = (k: string, v: Json) => {
      const w = { ...withs };
      if (v === "" || v === undefined) delete w[k];
      else w[k] = v;
      set("with", w);
    };
  const notSaved = [...new Set(Object.values<string>(withs.secrets ?? {}))].filter((n) => n && !secrets.includes(n));
  const what = {
    agent: t("에이전트", "Agent"),
    code:
      step.use === "core/command"
        ? t("명령 실행", "Command")
        : step.use === "core/http"
          ? t("HTTP 호출", "HTTP call")
          : entry?.title || step.use,
    gate: t("사람 승인", "Approval"),
    ask: t("사람에게 묻기", "Question"),
    wait: t("기다리기", "Wait"),
  }[kind];
  return (
    <div className="scroll" style={{ padding: 18, display: "flex", flexDirection: "column", gap: 20 }}>
      <div className="row" style={{ gap: 12 }}>
        <span className="tile" style={{ background: KIND_COLOR[kind] }}>
          <Icon name={KIND_ICON[kind]} size={17} width={2} />
        </span>
        <div className="grow">
          <h2 style={{ fontSize: 16, fontWeight: 600 }} className="cut">
            {name(step)}
          </h2>
          <div className="sub">
            {what}
            {inherited && !step.lock ? t(", 팀 표준에서 옴", ", from the team standard") : ""}
          </div>
        </div>
      </div>
      {step.lock && (
        <div className="note row" style={{ alignItems: "flex-start" }}>
          <Icon name="lock" size={15} />
          <span className="grow">
            {t(
              "팀 표준이 잠근 스텝입니다. 회색 칸은 여기서 바꿀 수 없고, 설정 폴더의 standards에서 표준을 고쳐야 바뀝니다.",
              "The team standard locks this step. What is grey cannot be changed here, only in the standard itself, under standards in the settings folder.",
            )}
          </span>
        </div>
      )}
      {issues.map((x, k) => (
        <div key={k} className={`note ${x.error ? "bad" : "wait"}`}>
          {said(x.message)}
        </div>
      ))}
      <Labelled label={t("이름", "Name")}>
        <Text value={step.name ?? ""} onSave={(v) => set("name", v)} />
      </Labelled>
      {kind === "agent" && (
        <>
          <Block
            title={t(`에이전트 ${step.agents?.length ?? 0}명`, `${step.agents?.length ?? 0} agent${many ? "s" : ""}`)}
          >
            {many && (
              <Seg
                label={t("도는 방식", "How they run")}
                value={step.run ?? "parallel"}
                disabled={step.lock}
                onChange={(v) => set("run", v)}
                options={[
                  ["parallel", t("동시에", "At once")],
                  ["sequence", t("차례로", "One by one")],
                ]}
              />
            )}
            {step.agents?.map((a, k) => (
              <Placed
                key={k}
                a={a}
                info={agents.find((x) => x.id === a.use.split("@")[0])}
                canRemove={!step.lock}
                onChange={(v) =>
                  set(
                    "agents",
                    v ? step.agents!.map((x, j) => (j === k ? v : x)) : step.agents!.filter((_, j) => j !== k),
                  )
                }
              />
            ))}
            <select
              aria-label={t("에이전트 더하기", "Add an agent")}
              value=""
              onChange={(e) => set("agents", [...(step.agents ?? []), { use: e.target.value }])}
            >
              <option value="">{t("+ 에이전트 더하기", "+ Add an agent")}</option>
              {agents
                .filter((a) => !step.agents?.some((x) => x.use.startsWith(`${a.id}@`)))
                .map((a) => (
                  <option key={a.id} value={`${a.id}@${a.version}`}>
                    {a.agent?.name ?? a.id}
                  </option>
                ))}
            </select>
            {many && (
              <Labelled label={t("의견이 갈리면", "When they disagree")}>
                <select value={step.pass ?? "all"} disabled={step.lock} onChange={(e) => set("pass", e.target.value)}>
                  <option value="all">{t("모두 통과해야 다음으로", "All of them have to pass")}</option>
                  <option value="any">{t("한 명이라도 통과하면 다음으로", "One pass is enough")}</option>
                </select>
              </Labelled>
            )}
          </Block>
          <Labelled label={t("이 스텝에서 할 일", "What to do in this step")}>
            <Text
              area
              rows={4}
              value={step.instructions ?? ""}
              placeholder={t("에이전트의 평소 지침에 더해집니다", "Added to the agent's own instructions")}
              onSave={(v) => set("instructions", v)}
            />
          </Labelled>
          <label className="check">
            <Switch
              label={t("코드를 바꾼다", "Changes code")}
              on={step.writes === "code"}
              disabled={step.lock}
              onChange={(on) => set("writes", on ? "code" : "")}
            />
            {t("코드를 바꾼다", "Changes code")}
            <span className="sub">{t("끄면 읽기만", "reads only when off")}</span>
          </label>
          <Labelled label={t("산출물을 레포지토리 파일로 남기기", "Keep the result as a file in the repository")}>
            <Text
              mono
              value={step.save_as ?? ""}
              placeholder="docs/plans/${{ run.id }}.md"
              onSave={(v) => set("save_as", v)}
            />
          </Labelled>
        </>
      )}
      {kind === "gate" && (
        <>
          <Block title={t("보여 줄 산출물", "What to show")}>
            {before
              .filter((s) => s.use === "core/agent")
              .map((s) => {
                const on = !step.show?.length || step.show.includes(s.id);
                return (
                  <label key={s.id} className="check">
                    <input
                      type="checkbox"
                      checked={on}
                      disabled={step.lock}
                      onChange={(e) => {
                        const all = before.filter((x) => x.use === "core/agent").map((x) => x.id),
                          cur = step.show?.length ? step.show : all;
                        set("show", e.target.checked ? [...cur, s.id] : cur.filter((x) => x !== s.id));
                      }}
                    />
                    {name(s)}
                  </label>
                );
              })}
            {!before.some((s) => s.use === "core/agent") && (
              <p className="sub">
                {t("앞에 산출물을 만드는 스텝이 없습니다.", "No step before this one makes a result.")}
              </p>
            )}
          </Block>
          <Labelled
            label={t("의견을 나눌 에이전트", "Who to talk with")}
            help={t(
              "승인 화면 옆 채팅에서 이 스텝의 에이전트와 고칩니다.",
              "The chat beside the approval is with this step's agent.",
            )}
          >
            <select value={step.chat_with ?? ""} onChange={(e) => set("chat_with", e.target.value)}>
              <option value="">{t("없음", "Nobody")}</option>
              {before
                .filter((s) => s.use === "core/agent")
                .map((s) => (
                  <option key={s.id} value={s.id}>
                    {name(s)}
                  </option>
                ))}
            </select>
          </Labelled>
          <Labelled
            label={t("언제 승인을 받을까요", "When to ask")}
            help={
              step.seats === "risk"
                ? t(
                    "작은 변경은 사람 없이 지나갑니다. 보호 경로, 의존성, 빌드 설정을 바꾸거나 있던 테스트에서 줄을 지우면 작아도 사람이 봅니다. Weir가 바뀐 파일로 판단합니다.",
                    "Small changes pass on their own. A person looks at any that touch a protected path, bring in code of others, say how to build, or take lines out of a test. Weir decides from the files.",
                  )
                : undefined
            }
          >
            <select
              value={String(step.seats ?? 1)}
              disabled={step.lock}
              onChange={(e) => set("seats", e.target.value === "risk" ? "risk" : Number(e.target.value))}
            >
              <option value="1">{t("항상", "Always")}</option>
              <option value="risk">{t("위험한 변경만", "Only for risky changes")}</option>
            </select>
          </Labelled>
          <Labelled label={t("기한", "Due")}>
            <select value={step.due ?? ""} onChange={(e) => set("due", e.target.value)}>
              <option value="">{t("없음", "None")}</option>
              {[...new Set(["4h", "1d", "3d", ...(step.due ? [step.due] : [])])].map((d) => (
                <option key={d}>{d}</option>
              ))}
            </select>
          </Labelled>
          <p className="sub">
            {t(
              "앱을 쓰는 사람이 승인합니다. 다른 사람의 확인이 필요하면 GitHub나 GitLab에서 리뷰를 필수로 하세요. 병합 스텝이 그 리뷰를 기다립니다.",
              "The person at this app approves. If someone else has to agree, require a review on GitHub or GitLab: the merge step waits for it.",
            )}
          </p>
        </>
      )}
      {step.use === "core/command" && (
        <>
          <Labelled
            label={t("명령", "Command")}
            help={t(
              "레포지토리마다 다르게 하려면 ${{ repository.commands.test }}처럼 씁니다. 밖에서 온 값은 명령에 넣을 수 없고 환경 변수로만 전달됩니다.",
              "Use ${{ repository.commands.test }} to follow each repository. Values from outside cannot go into a command, only into variables.",
            )}
          >
            <Text mono area rows={2} value={String(withs.run ?? "")} onSave={(v) => put("run", v)} />
          </Labelled>
          <Labelled
            label={t("환경 변수", "Variables")}
            help={t("한 줄에 하나씩, 이름=값", "One on each line, name=value")}
          >
            <Lines
              mono
              value={Object.entries(withs.env ?? {}).map(([k, v]) => `${k}=${v}`)}
              onSave={(l) => put("env", pairs(l))}
            />
          </Labelled>
          <Labelled
            label={t("비밀값", "Secrets")}
            help={t(
              "한 줄에 하나씩: 변수=비밀값 이름. 이 명령만 받고 로그에는 가려집니다. 명령이 돌리는 코드도 읽을 수 있으니 필요한 스텝에만 넣으세요.",
              "One on each line: variable=name of a secret. Only this command gets it, and logs hide it. Code that the command runs can read it too, so add it only where it is needed.",
            )}
          >
            <Lines
              mono
              value={Object.entries(withs.secrets ?? {}).map(([k, v]) => `${k}=${v}`)}
              placeholder="NPM_TOKEN=npm-publish"
              onSave={(v) => put("secrets", pairs(v))}
            />
          </Labelled>
          {notSaved.length > 0 && (
            <div className="note wait row">
              <span className="grow">
                {t(`아직 저장되지 않음: ${notSaved.join(", ")}`, `Not saved yet: ${notSaved.join(", ")}`)}
              </span>
              <Button small onClick={() => saveSecrets(notSaved)}>
                {t("저장하러 가기", "Save them")}
              </Button>
            </div>
          )}
        </>
      )}
      {step.use === "core/http" && (
        <>
          <div className="row">
            <div style={{ width: 105 }}>
              <Labelled label={t("방식", "Method")}>
                <select value={withs.method ?? "GET"} onChange={(e) => put("method", e.target.value)}>
                  {["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => (
                    <option key={m}>{m}</option>
                  ))}
                </select>
              </Labelled>
            </div>
            <div className="grow">
              <Labelled label={t("주소", "Address")}>
                <Text mono value={String(withs.url ?? "")} onSave={(v) => put("url", v)} />
              </Labelled>
            </div>
          </div>
          <Labelled label={t("본문", "Body")}>
            <Text
              mono
              area
              value={
                typeof withs.body === "string" ? withs.body : withs.body ? JSON.stringify(withs.body, null, 2) : ""
              }
              onSave={(v) => put("body", v)}
            />
          </Labelled>
        </>
      )}
      {step.use === "core/ask" && (
        <>
          <Labelled label={t("질문", "Question")}>
            <Text area value={String(withs.question ?? "")} onSave={(v) => put("question", v)} />
          </Labelled>
          <Labelled
            label={t("고를 수 있는 답", "Answers to choose from")}
            help={t("한 줄에 하나씩. 비워 두면 직접 적습니다.", "One on each line. Leave empty for free text.")}
          >
            <Lines value={withs.options ?? []} onSave={(v) => put("options", v.length ? v : undefined)} />
          </Labelled>
        </>
      )}
      {step.use === "core/wait" && (
        <Labelled label={t("얼마나", "How long")} help="45s, 30m, 2h, 1d">
          <Text value={String(withs.for ?? "")} onSave={(v) => put("for", v)} />
        </Labelled>
      )}
      {entry && !step.use.startsWith("core/") && (
        <>
          <p className="sub">{entry.description}</p>
          <Form fields={entry.config} value={withs} secrets={secrets} onChange={(v) => set("with", v)} />
          {entry.changes_outside && (
            <div className="note wait">
              {t(
                "밖을 바꾸는 스텝입니다. 스스로 다시 시도하지 않고, 시험 실행에서는 아무것도 보내지 않습니다.",
                "This changes something outside. It is never retried on its own, and a test run sends nothing.",
              )}
            </div>
          )}
        </>
      )}
      {kind !== "gate" && kind !== "ask" && kind !== "wait" && (
        <Block title={t("실패하면", "If it fails")}>
          <div className="row">
            <select
              aria-label={t("돌아갈 스텝", "Step to go back to")}
              disabled={step.lock}
              value={step.on_fail ? (step.on_fail.back_to ?? step.id) : ""}
              onChange={(e) =>
                set(
                  "on_fail",
                  e.target.value
                    ? { back_to: e.target.value === step.id ? undefined : e.target.value, max: step.on_fail?.max ?? 2 }
                    : "",
                )
              }
            >
              <option value="">{t("사람에게 묻기", "Ask a person")}</option>
              {[...before, step]
                .filter((s) => ["core/agent", "core/command"].includes(s.use) || s === step)
                .map((s) => (
                  <option key={s.id} value={s.id}>
                    {s === step
                      ? t("이 스텝을 다시", "Try this step again")
                      : t(`${with_(name(s), "으로", "로")} 되돌아가기`, `Go back to ${name(s)}`)}
                  </option>
                ))}
            </select>
            {step.on_fail && (
              <select
                aria-label={t("횟수", "Times")}
                style={{ width: 86 }}
                disabled={step.lock}
                value={step.on_fail.max ?? 2}
                onChange={(e) => set("on_fail", { ...step.on_fail, max: Number(e.target.value) })}
              >
                {[1, 2, 3, 4, 5].map((n) => (
                  <option key={n} value={n}>
                    {t(`${n}번`, `${n}×`)}
                  </option>
                ))}
              </select>
            )}
          </div>
          {step.on_fail && (
            <p className="sub">{t("그래도 안 되면 사람에게 묻습니다.", "After that a person is asked.")}</p>
          )}
        </Block>
      )}
      <details className="more">
        <summary>
          <b>{t("세부 설정", "More settings")}</b>
        </summary>
        <div className="col" style={{ gap: 14, paddingTop: 12 }}>
          <Labelled
            label={t("이럴 때만 실행", "Only when")}
            help={t(
              "예: ${{ !change.small }}, ${{ change.risk == 'high' }}",
              "For example ${{ !change.small }} or ${{ change.risk == 'high' }}",
            )}
          >
            <Text mono value={step.when ?? ""} disabled={step.lock} onSave={(v) => set("when", v)} />
          </Labelled>
          <Labelled label={t("묶음 이름", "Group")}>
            <Text value={step.group ?? ""} onSave={(v) => set("group", v)} />
          </Labelled>
          {kind === "agent" && (
            <>
              <div className="row">
                <div className="grow">
                  <Labelled label={t("시간 제한 (분)", "Time limit (min)")}>
                    <Text
                      type="number"
                      value={String(step.limits?.minutes ?? "")}
                      onSave={(v) => set("limits", { ...step.limits, minutes: v ? Number(v) : undefined })}
                    />
                  </Labelled>
                </div>
                <div className="grow">
                  <Labelled label={t("비용 제한 (USD)", "Cost limit (USD)")}>
                    <Text
                      type="number"
                      value={String(step.limits?.cost_usd ?? "")}
                      onSave={(v) => set("limits", { ...step.limits, cost_usd: v ? Number(v) : undefined })}
                    />
                  </Labelled>
                </div>
              </div>
              <label className="check">
                <Switch
                  label={t("관찰만 하기", "Only observe")}
                  on={step.mode === "observe"}
                  disabled={step.lock}
                  onChange={(on) => set("mode", on ? "observe" : "")}
                />
                {t("관찰만 하기", "Only observe")}
                <span className="sub">{t("실패해도 막지 않고 기록", "records failures, blocks nothing")}</span>
              </label>
            </>
          )}
          <p className="sub mono">{step.id}</p>
        </div>
      </details>
      {(!extended || (own && !inherited)) && (
        <div className="row" style={{ marginTop: "auto" }}>
          {!extended && (
            <>
              <Button small icon="up" name={t("앞으로", "Earlier")} disabled={i <= 0} onClick={() => onMove(-1)} />
              <Button
                small
                icon="down"
                name={t("뒤로", "Later")}
                disabled={i >= steps.length - 1}
                onClick={() => onMove(1)}
              />
            </>
          )}
          <span className="grow" />
          <Button small kind="ghost" className="bad" icon="trash" onClick={onRemove}>
            {t("스텝 빼기", "Remove step")}
          </Button>
        </div>
      )}
    </div>
  );
}

function Placed({
  a,
  info,
  canRemove,
  onChange,
}: {
  a: { use: string; add?: Json };
  info?: AgentInfo;
  canRemove: boolean;
  onChange: (v: Json) => void;
}) {
  const [open, setOpen] = useState(false),
    [id, v] = a.use.split("@"),
    add = a.add ?? {},
    x = info?.agent,
    set = (k: string, val: Json) => onChange({ use: a.use, add: { ...add, [k]: val } }),
    extra = Object.keys(add).length;
  const h = add.harness ?? {},
    seth = (k: string, val: Json) => set("harness", { ...h, [k]: val });
  return (
    <div className="card">
      <button
        type="button"
        className="row"
        aria-expanded={open}
        style={{ width: "100%", padding: "10px 12px", gap: 10 }}
        onClick={() => setOpen(!open)}
      >
        <span
          className="tile"
          style={{ width: 28, height: 28, borderRadius: 8, fontSize: 12.5, background: x?.color || "var(--blue)" }}
        >
          {(x?.name ?? id)[0]}
        </span>
        <span className="grow">
          <b className="cut" style={{ display: "block", fontWeight: 600, fontSize: 13.5 }}>
            {x?.name ?? id}
          </b>
          <span className="sub">
            v{v}
            {extra ? t(`, 더한 설정 ${extra}개`, `, ${extra} added`) : ""}
          </span>
        </span>
        {info && Number(v) < info.version && (
          <span className="chip wait">{t(`새 v${info.version}`, `v${info.version} is out`)}</span>
        )}
        <Icon name="down" size={15} />
      </button>
      {open && (
        <div className="col" style={{ padding: "4px 12px 14px", gap: 12 }}>
          {info && Number(v) < info.version && (
            <Button small onClick={() => onChange({ ...a, use: `${id}@${info.version}` })}>
              {t(`${with_(`v${info.version}`, "으로", "로")} 올리기`, `Move to v${info.version}`)}
            </Button>
          )}
          <p className="sub">
            {t(
              "여기서 정한 것은 이 스텝에서만 쓰이고, 에이전트 원본은 그대로입니다.",
              "This applies to this step only. The agent itself stays as it is.",
            )}
          </p>
          <Labelled label={t("더할 지침", "Extra instructions")}>
            <Text area value={add.instructions ?? ""} onSave={(x2) => set("instructions", x2)} />
          </Labelled>
          <Labelled
            label={t("더할 자료", "Extra context")}
            help={t(
              "규칙 문서나 레포지토리 파일. 한 줄에 하나씩",
              "Rule documents or repository files, one on each line",
            )}
          >
            <Lines
              mono
              value={(add.context ?? [])
                .map((c: Json) => (typeof c === "string" ? c : (c.file ?? c.url ?? "")))
                .filter(Boolean)}
              placeholder="rules/privacy.md"
              onSave={(l) =>
                set("context", [
                  ...l.map((f) => (/^https:/.test(f) ? { url: f } : f)),
                  ...(add.context ?? []).filter((c: Json) => c.text),
                ])
              }
            />
          </Labelled>
          <Labelled label={t("추론 강도", "Effort")}>
            <select value={add.effort ?? ""} onChange={(e) => set("effort", e.target.value)}>
              <option value="">
                {t(`에이전트대로 (${x?.effort ?? "medium"})`, `As the agent (${x?.effort ?? "medium"})`)}
              </option>
              {["low", "medium", "high", "xhigh", "max"].map((o) => (
                <option key={o}>{o}</option>
              ))}
            </select>
          </Labelled>
          <Labelled
            label={t("끝내기 전에 통과할 명령", "Commands that have to pass first")}
            help={t(
              "하네스에 더해집니다. 느슨하게 할 수는 없습니다.",
              "Added to its harness. It can only get stricter.",
            )}
          >
            <Lines
              mono
              value={(h.checks ?? []).map((c: Json) => (typeof c === "string" ? c : c.run))}
              placeholder="npm run typecheck"
              onSave={(l) =>
                seth(
                  "checks",
                  l.map((r) => (h.checks ?? []).find((c: Json) => c.run === r) ?? r),
                )
              }
            />
          </Labelled>
          <Labelled label={t("바꾸면 안 되는 경로", "Paths it may not change")}>
            <Lines mono value={h.deny_paths ?? []} placeholder="src/payment/**" onSave={(l) => seth("deny_paths", l)} />
          </Labelled>
          <div className="row">
            <Button small kind="ghost" onClick={() => go("agents", id)}>
              {t("에이전트 열기", "Open the agent")}
            </Button>
            <span className="grow" />
            {canRemove && (
              <Button small kind="ghost" className="bad" onClick={() => onChange(null)}>
                {t("이 스텝에서 빼기", "Remove from this step")}
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function Whole({
  p,
  issues,
  ext,
  repos,
  secrets,
  states,
  set,
  onDelete,
}: {
  p: Pipeline | null;
  issues: Issue[];
  ext: Extension[];
  repos: Json[];
  secrets: string[];
  states: Json[];
  set: (k: string, v: Json) => void;
  onDelete: () => void;
}) {
  const [sure, setSure] = useState(false);
  if (!p)
    return (
      <div style={{ padding: 18 }}>
        {issues.map((x, k) => (
          <div key={k} className="note bad">
            {said(x.message)}
          </div>
        ))}
      </div>
    );
  const starts = useStarts();
  const triggers = p.triggers ?? [],
    put = (i: number, v: Json) =>
      set("triggers", v ? triggers.map((x, j) => (j === i ? v : x)) : triggers.filter((_, j) => j !== i));
  const able = ext.flatMap((x) => x.entries).filter((e) => e.kind === "trigger"),
    tell = ext.flatMap((x) => x.entries).filter((e) => e.kind === "notifier"),
    notify = p.notify ?? [];
  return (
    <div className="scroll" style={{ padding: 18, display: "flex", flexDirection: "column", gap: 20 }}>
      <div>
        <h2 style={{ fontSize: 16, fontWeight: 600 }}>{t("파이프라인 설정", "Pipeline settings")}</h2>
        <p className="sub">{t("스텝을 누르면 그 스텝의 설정이 열립니다.", "Click a step to open its settings.")}</p>
      </div>
      {issues.map((x, k) => (
        <div key={k} className={`note ${x.error ? "bad" : "wait"}`}>
          {said(x.message)}
        </div>
      ))}
      <Labelled label={t("이름", "Name")}>
        <Text value={p.name} onSave={(v) => v && set("name", v)} />
      </Labelled>
      <Labelled label={t("레포지토리", "Repository")}>
        <select value={p.repository ?? ""} onChange={(e) => set("repository", e.target.value)}>
          <option value="">{t("없음", "None")}</option>
          <option value="any">{t("모든 레포지토리 (시작할 때 고름)", "Any repository (picked at the start)")}</option>
          {repos.map((r) => (
            <option key={r.id} value={r.id}>
              {r.repository?.name ?? r.id}
            </option>
          ))}
        </select>
      </Labelled>
      <Block title={t("시작 조건", "Starts when")}>
        {triggers.map((x, i) => {
          const e = able.find((a) => a.use.split("@")[0] === x.use.split("@")[0]),
            s = states.find((y) => y.use === x.use);
          return (
            <div key={i} className="card col" style={{ padding: 13 }}>
              <div className="row">
                <b className="grow" style={{ fontWeight: 600 }}>
                  {starts(x.use)}
                </b>
                <Button small kind="ghost" icon="x" name={t("빼기", "Remove")} onClick={() => put(i, null)} />
              </div>
              {x.use === "core/schedule" && (
                <Labelled
                  label={t("언제", "When")}
                  help={t(
                    "분 시 일 월 요일. 평일 9시는 0 9 * * 1-5",
                    "Minute, hour, day, month, weekday. Weekdays at nine: 0 9 * * 1-5",
                  )}
                >
                  <Text
                    mono
                    value={String(x.with?.cron ?? "")}
                    onSave={(v) => put(i, { ...x, with: { ...x.with, cron: v } })}
                  />
                </Labelled>
              )}
              {e && (
                <Form
                  fields={e.config}
                  value={x.with ?? {}}
                  secrets={secrets}
                  onChange={(v) => put(i, { ...x, with: v })}
                />
              )}
              {e && Object.keys(e.output).length > 0 && (
                <Labelled
                  label={t("에이전트가 읽을 요청", "The request agents read")}
                  help={t(
                    `쓸 수 있는 값: ${Object.keys(e.output).join(", ")}`,
                    `Available: ${Object.keys(e.output).join(", ")}`,
                  )}
                >
                  <Text
                    mono
                    area
                    rows={2}
                    value={x.inputs?.request ?? ""}
                    placeholder={`\${{ event.${Object.keys(e.output).find((k) => ["description", "body", "text"].includes(k)) ?? Object.keys(e.output)[0]} }}`}
                    onSave={(v) => put(i, { ...x, inputs: { ...x.inputs, request: v } })}
                  />
                </Labelled>
              )}
              {x.use !== "core/manual" && (
                <>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={x.start_from === "existing"}
                      onChange={(ev) => put(i, { ...x, start_from: ev.target.checked ? "existing" : undefined })}
                    />
                    {t("켤 때 이미 있는 것도 시작", "Also start for what already exists")}
                  </label>
                  {s?.error && <div className="note bad">{said(s.error)}</div>}
                </>
              )}
            </div>
          );
        })}
        <select
          aria-label={t("시작 조건 더하기", "Add a trigger")}
          value=""
          onChange={(e) => {
            const u = e.target.value,
              y = able.find((a) => a.use === u),
              keys = Object.keys(y?.output ?? {}),
              body = keys.find((k) => ["description", "body", "text"].includes(k)) ?? keys[0],
              title = keys.find((k) => ["title", "summary", "key"].includes(k));
            set("triggers", [
              ...triggers,
              {
                use: u,
                with: u === "core/schedule" ? { cron: "0 9 * * 1-5" } : undefined,
                inputs: body
                  ? { request: `\${{ event.${body} }}`, ...(title ? { title: `\${{ event.${title} }}` } : {}) }
                  : undefined,
              },
            ]);
          }}
        >
          <option value="">{t("+ 시작 조건 더하기", "+ Add a trigger")}</option>
          {!triggers.some((x) => x.use === "core/manual") && (
            <option value="core/manual">{starts("core/manual")}</option>
          )}
          <option value="core/schedule">{starts("core/schedule")}</option>
          {able.map((a) => (
            <option key={a.use} value={a.use}>
              {a.title || a.id}
            </option>
          ))}
        </select>
      </Block>
      <Block title={t("알림", "Notifications")}>
        <label className="check">
          <input
            type="checkbox"
            checked={notify.some((n) => n.use === "core/desktop")}
            onChange={(e) =>
              set(
                "notify",
                e.target.checked
                  ? [...notify, { use: "core/desktop" }]
                  : notify.filter((n) => n.use !== "core/desktop"),
              )
            }
          />
          {t("바탕화면으로 알리기", "On the desktop")}
        </label>
        {tell.map((e) => {
          const i = notify.findIndex((n) => n.use === e.use);
          return (
            <div key={e.use} className="col">
              <label className="check">
                <input
                  type="checkbox"
                  checked={i >= 0}
                  onChange={(x) =>
                    set(
                      "notify",
                      x.target.checked ? [...notify, { use: e.use }] : notify.filter((n) => n.use !== e.use),
                    )
                  }
                />
                {e.title || e.id}
              </label>
              {i >= 0 && (
                <div className="col" style={{ paddingLeft: 25 }}>
                  <Form
                    fields={e.config}
                    value={notify[i].with ?? {}}
                    secrets={secrets}
                    onChange={(v) =>
                      set(
                        "notify",
                        notify.map((n, j) => (j === i ? { ...n, with: v } : n)),
                      )
                    }
                  />
                </div>
              )}
            </div>
          );
        })}
      </Block>
      <Labelled label={t("모든 에이전트에게 전할 지침", "Instructions for every agent here")}>
        <Text area rows={4} value={p.instructions ?? ""} onSave={(v) => set("instructions", v)} />
      </Labelled>
      <Labelled label={t("실행 한 번에 쓸 수 있는 비용 (USD)", "Cost limit for one run (USD)")}>
        <Text
          type="number"
          value={String(p.limits?.cost_usd ?? "")}
          onSave={(v) => set("limits", v ? { cost_usd: Number(v) } : "")}
        />
      </Labelled>
      <div style={{ marginTop: "auto" }}>
        {sure ? (
          <div className="row">
            <span className="grow sub">
              {t(
                "파일은 휴지통 폴더로 옮기고, 지난 실행은 남습니다.",
                "The file moves to the trash folder. Past runs stay.",
              )}
            </span>
            <Button small className="bad" onClick={onDelete}>
              {t("지우기", "Delete")}
            </Button>
            <Button small kind="ghost" onClick={() => setSure(false)}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        ) : (
          <Button small kind="ghost" className="bad" icon="trash" onClick={() => setSure(true)}>
            {t("파이프라인 지우기", "Delete this pipeline")}
          </Button>
        )}
      </div>
    </div>
  );
}

function TestRun({
  id,
  text,
  reach,
  onClose,
}: {
  id: string;
  text: string;
  /** Secrets that go somewhere new. */
  reach: Outside[];
  onClose: () => void;
}) {
  const [request, setRequest] = useState(""),
    [repository, setRepository] = useKept("start repository", ""),
    [busy, run] = useAction();
  const any = /^repository:\s*any\s*$/m.test(text);
  return (
    <Dialog title={t("시험 실행", "Test run")} onClose={onClose}>
      <p className="sub">
        {t(
          "배포하지 않은 지금 내용으로 돌립니다. 밖을 바꾸는 스텝은 보낼 내용만 보여 주고 실제로 보내지 않습니다. 에이전트의 비용은 듭니다.",
          "Runs what is on screen, deployed or not. Steps that change something outside only show what they would send. Agents still cost money.",
        )}
      </p>
      <Labelled label={t("시험할 요청", "Request to try")}>
        <textarea rows={4} value={request} onChange={(e) => setRequest(e.target.value)} />
      </Labelled>
      {any && <PickRepository value={repository} onChange={setRepository} />}
      <Leaving list={reach} />
      <div>
        <Button
          kind="pri"
          busy={busy}
          disabled={!request.trim() || (any && !repository)}
          onClick={() =>
            run(async () => {
              const r = await call("runs.start", {
                pipeline: id,
                test: true,
                text,
                request,
                repository,
                agreed: reach,
              });
              go("runs", r.run);
            })
          }
        >
          {t("돌려 보기", "Try it")}
        </Button>
      </div>
    </Dialog>
  );
}

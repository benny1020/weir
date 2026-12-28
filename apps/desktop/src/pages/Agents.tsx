import { Fragment, useEffect, useMemo, useState } from "react";
import { LOGIN, toolOf } from "../lib/access";
import { call, forget, go, refresh, saveText, toast, useAction, useCore, useKept } from "../lib/core";
import { modelWord } from "../lib/crew";
import { freeId, setPath } from "../lib/edit";
import type { Agent, AgentInfo, Issue, Json } from "../lib/types";
import { count, t } from "../lib/words";
import { Icon } from "../ui/icons";
import {
  Button,
  Dialog,
  Empty,
  Labelled,
  Lines,
  Loading,
  ProviderMark,
  providerOf,
  Seg,
  Switch,
  Text,
} from "../ui/parts";

export function AgentsPage({ id }: { id?: string }) {
  const { data } = useCore<AgentInfo[]>("agents.list"),
    [making, setMaking] = useState(false),
    // Outlives the editor, which starts over with the new version.
    [saved, setSaved] = useState<Saved | null>(null);
  // The demo's agents have the same names as the real ones, so they come last and under their own heading.
  const demo = (a: AgentInfo) => a.agent?.runner === "demo",
    list = data && [...data.filter((a) => !demo(a)), ...data.filter(demo)],
    now = list?.find((a) => a.id === id) ?? list?.[0];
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
            className="scroll list"
            style={{
              width: 236,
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
                    className="tile"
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

type Saved = { info: AgentInfo; version: number };
function AgentEditor({ info, onSaved }: { info: AgentInfo; onSaved: (s: Saved) => void }) {
  const [version, setVersion] = useState(info.version),
    { data } = useCore<Json>("agents.get", { id: info.id, version });
  if (!data) return <Loading />;
  return (
    <Form key={version} info={info} version={version} text0={data.text} onVersion={setVersion} onSaved={onSaved} />
  );
}

function Form({
  info,
  version,
  text0,
  onVersion,
  onSaved,
}: {
  info: AgentInfo;
  version: number;
  text0: string;
  onVersion: (v: number) => void;
  onSaved: (s: Saved) => void;
}) {
  const draft = `agent ${info.id}@${version}`;
  const [text, setText] = useKept(draft, text0),
    [look, setLook] = useState<{ agent: Agent | null; issues: Issue[] }>({
      agent: info.version === version ? info.agent : null,
      issues: [],
    }),
    [tab, setTab] = useState<"form" | "yaml">("form"),
    [typing, setTyping] = useState(false),
    [busy, run] = useAction();
  const { data: conns } = useCore<Json[]>("connections.list"),
    { data: rules } = useCore<Json[]>("rules.list"),
    { data: secrets } = useCore<string[]>("secrets.list"),
    { data: ext } = useCore<Json>("extensions.list");
  useEffect(() => {
    const timer = setTimeout(async () => {
      const r = await call("agents.check", { text });
      setLook((l) => ({ agent: r.agent ?? l.agent, issues: r.issues }));
    }, 150);
    return () => clearTimeout(timer);
  }, [text]);
  const a = look.agent;
  const set = (path: string | string[], v: Json) => {
    try {
      setText(setPath(text, Array.isArray(path) ? path : [path], v));
    } catch (e) {
      toast((e as Error).message, "bad");
    }
  };
  const changed = text !== text0,
    bad = look.issues.some((i) => i.error);
  const save = () =>
    run(async () => {
      const r = await call("agents.save", { id: info.id, text });
      forget(draft);
      refresh("agents.", "pipelines.");
      if (info.used.length && r.version !== version) onSaved({ info, version: r.version });
      else toast(t(`v${r.version}으로 저장했습니다`, `Saved as v${r.version}`));
    });
  if (!a)
    return look.issues.length ? (
      <div className="grow" style={{ display: "flex", flexDirection: "column" }}>
        <RawYaml text={text} onChange={setText} issues={look.issues} />
      </div>
    ) : (
      <Loading />
    );
  const runners = [
    ["claude-code", "Claude Code"],
    ["codex", "Codex"],
    ...(a.runner === "demo" ? [["demo", t("시연", "Demo")]] : []),
    ...(ext?.extensions ?? []).flatMap((x: Json) =>
      x.entries
        .filter((e: Json) => e.kind === "runner")
        .map((e: Json) => [e.use, `${e.title || e.id} (${t("시험 단계", "experimental")})`]),
    ),
  ] as [string, string][];
  const tool = toolOf(a.runner),
    keys = conns?.filter((c) => c.connection.provider === tool?.provider) ?? [],
    login = t("앱 로그인", "The app's sign-in"),
    models = [...new Set([...(tool?.models ?? []), ...(a.model ? [a.model] : [])])],
    h = a.harness ?? {};
  const pathsHelp = t("한 줄에 하나씩. 예: src/**", "One on each line, such as src/**");
  return (
    <>
      <div className="grow" style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
        <div className="row" style={{ padding: "16px 22px 12px", gap: 13 }}>
          <span
            className="tile"
            style={{ width: 42, height: 42, borderRadius: 12, fontSize: 17, background: a.color || "var(--blue)" }}
          >
            {a.name[0]}
          </span>
          <div className="grow">
            <h2 className="cut" style={{ fontSize: 18, fontWeight: 650 }}>
              {a.name}
            </h2>
            <p className="sub cut">{a.description}</p>
          </div>
          <select
            aria-label={t("버전", "Version")}
            style={{ width: 84 }}
            value={version}
            onChange={(e) => onVersion(Number(e.target.value))}
          >
            {[...info.versions].reverse().map((v) => (
              <option key={v} value={v}>
                v{v}
              </option>
            ))}
          </select>
          <Seg
            label={t("보기", "View")}
            value={tab}
            onChange={setTab}
            options={[
              ["form", t("설정", "Settings")],
              ["yaml", "YAML"],
            ]}
          />
        </div>
        {tab === "yaml" ? (
          <RawYaml text={text} onChange={setText} issues={look.issues} name={`${info.id}.yml`} />
        ) : (
          <div
            className="scroll grow"
            style={{ padding: "6px 22px 30px", display: "flex", flexDirection: "column", gap: 28 }}
          >
            {look.issues.map((i, k) => (
              <div key={k} className={`note ${i.error ? "bad" : "wait"}`}>
                {i.message}
              </div>
            ))}
            <section className="sect">
              <h3>{t("모델", "Model")}</h3>
              <div className="row wrap" style={{ gap: 12, alignItems: "flex-end" }}>
                <div style={{ flex: "1 1 150px" }}>
                  <Labelled label={t("실행기", "Runs on")}>
                    <select
                      value={a.runner}
                      onChange={(e) => {
                        const r = e.target.value;
                        let x = setPath(text, ["runner"], r);
                        const to = toolOf(r);
                        if (to) x = setPath(x, ["model"], to.models[0]);
                        setText(setPath(x, ["connection"], null));
                      }}
                    >
                      {runners.map(([k, n]) => (
                        <option key={k} value={k}>
                          {n}
                        </option>
                      ))}
                    </select>
                  </Labelled>
                </div>
                <div style={{ flex: "1.4 1 190px" }}>
                  <Labelled label={t("모델", "Model")}>
                    {typing ? (
                      <Text
                        mono
                        autoFocus
                        aria-label={t("모델 ID", "Model ID")}
                        value={a.model ?? ""}
                        placeholder="claude-opus-5-6"
                        onSave={(v) => {
                          setTyping(false);
                          if (v) set("model", v);
                        }}
                      />
                    ) : (
                      <select
                        value={a.model ?? ""}
                        onChange={(e) => {
                          if (e.target.value === "+") setTyping(true);
                          else set("model", e.target.value);
                        }}
                      >
                        {!a.model && <option value="">{t("기본 모델", "Default model")}</option>}
                        {models.map((m) => (
                          <option key={m} value={m}>
                            {modelWord(m)}
                          </option>
                        ))}
                        <option value="+">{t("직접 입력", "Type another")}</option>
                      </select>
                    )}
                  </Labelled>
                </div>
                <div style={{ flex: "1 1 160px" }}>
                  <Labelled label={t("모델 연결", "Model connection")}>
                    <select
                      value={a.connection ?? ""}
                      disabled={!tool}
                      onChange={(e) => set("connection", e.target.value)}
                    >
                      <option value="">
                        {t("설정대로", "As in the settings")}
                        {tool && ` (${keys.find((c) => c.used)?.connection.name ?? login})`}
                      </option>
                      {tool && <option value={LOGIN}>{login}</option>}
                      {keys.map((c) => (
                        <option key={c.connection.id} value={c.connection.id}>
                          {t(`API 키: ${c.connection.name}`, `API key: ${c.connection.name}`)}
                        </option>
                      ))}
                    </select>
                  </Labelled>
                </div>
              </div>
              <div className="field">
                {t("추론 강도", "Effort")}
                <div>
                  <Seg
                    label={t("추론 강도", "Effort")}
                    value={a.effort ?? "medium"}
                    onChange={(v) => set("effort", v)}
                    options={[
                      ["low", t("낮음", "Low")],
                      ["medium", t("보통", "Medium")],
                      ["high", t("높음", "High")],
                      ["xhigh", t("매우 높음", "Very high")],
                      ["max", t("최대", "Max")],
                    ]}
                  />
                </div>
              </div>
            </section>
            <section className="sect">
              <h3>{t("역할과 지침", "Role and instructions")}</h3>
              <div className="row wrap" style={{ gap: 12 }}>
                <div style={{ flex: "1 1 150px" }}>
                  <Labelled label={t("이름", "Name")}>
                    <Text value={a.name} onSave={(v) => v && set("name", v)} />
                  </Labelled>
                </div>
                <div style={{ flex: "2 1 240px" }}>
                  <Labelled label={t("한 줄 설명", "In one line")}>
                    <Text value={a.description ?? ""} onSave={(v) => set("description", v)} />
                  </Labelled>
                </div>
              </div>
              <Labelled label={t("지침", "Instructions")}>
                <Text
                  area
                  rows={9}
                  value={a.instructions ?? ""}
                  onSave={(v) => set("instructions", v.trimEnd() + (v.trim() ? "\n" : ""))}
                />
              </Labelled>
            </section>
            <ContextList list={a.context ?? []} rules={rules ?? []} onChange={(v) => set("context", v)} />
            <section className="sect" aria-label={t("하네스", "Harness")}>
              <h3>{t("하네스", "Harness")}</h3>
              <p className="sub" style={{ marginTop: -6 }}>
                {t(
                  "부탁이 아니라 Weir가 직접 확인하고 막는 규칙입니다. 하나라도 어긋나면 에이전트에게 돌려주고, 통과해야 끝납니다.",
                  "Not a request but rules that Weir checks and enforces. If one does not hold, the work goes back to the agent until it does.",
                )}
              </p>
              <div className="card col" style={{ padding: 16, gap: 16 }}>
                <Checks
                  list={(h.checks ?? []).map((c) => (typeof c === "string" ? { run: c } : c))}
                  onChange={(v) => set(["harness", "checks"], v)}
                />
                <div className="row wrap" style={{ gap: 14, alignItems: "flex-start" }}>
                  <div style={{ flex: "1 1 210px" }}>
                    <Labelled
                      label={t("이 경로만 바꿀 수 있음", "May change only these paths")}
                      help={t("비우면 어디든. ", "Anywhere when empty. ") + pathsHelp}
                    >
                      <Lines
                        mono
                        value={h.allow_paths ?? []}
                        placeholder="src/**"
                        onSave={(v) => set(["harness", "allow_paths"], v)}
                      />
                    </Labelled>
                  </div>
                  <div style={{ flex: "1 1 210px" }}>
                    <Labelled
                      label={t("바꿀 수 없는 경로", "May never change")}
                      help={t("바꾸면 되돌리고 알려 줍니다", "Changes are undone, and the agent is told")}
                    >
                      <Lines
                        mono
                        value={h.deny_paths ?? []}
                        placeholder=".github/**"
                        onSave={(v) => set(["harness", "deny_paths"], v)}
                      />
                    </Labelled>
                  </div>
                </div>
                <div className="row wrap" style={{ gap: 14, alignItems: "flex-end" }}>
                  {(
                    [
                      ["max_rounds", t("스스로 고칠 횟수", "Times it may fix itself"), "2"],
                      ["max_files", t("바꿀 수 있는 파일 수", "Files it may change"), t("제한 없음", "no limit")],
                      ["max_lines", t("바꿀 수 있는 줄 수", "Lines it may change"), t("제한 없음", "no limit")],
                    ] as const
                  ).map(([k, n, ph]) => (
                    <div key={k} style={{ flex: "1 1 130px" }}>
                      <Labelled label={n}>
                        <Text
                          type="number"
                          value={String(h[k] ?? "")}
                          placeholder={ph}
                          onSave={(v) => set(["harness", k], v === "" ? null : Number(v))}
                        />
                      </Labelled>
                    </div>
                  ))}
                </div>
                <div className="field">
                  {t("비워 두면 안 되는 항목", "Parts that may not be empty")}
                  <div className="row wrap" style={{ gap: 6 }}>
                    {(
                      [
                        ["conclusion", t("결론", "Conclusion")],
                        ["body", t("본문", "Body")],
                        ["risks", t("위험", "Risks")],
                        ["checks", t("확인한 것", "Checks")],
                        ["files", t("파일", "Files")],
                        ["decisions", t("정할 것", "Choices")],
                      ] as const
                    ).map(([k, n]) => {
                      const on = !!h.require?.includes(k);
                      return (
                        <button
                          type="button"
                          key={k}
                          className={`chip ${on ? "run" : ""}`}
                          aria-pressed={on}
                          style={{ height: 28, padding: "0 11px" }}
                          onClick={() =>
                            set(
                              ["harness", "require"],
                              on ? h.require!.filter((x) => x !== k) : [...(h.require ?? []), k],
                            )
                          }
                        >
                          {on && <Icon name="check" size={13} width={2.5} />}
                          {n}
                        </button>
                      );
                    })}
                  </div>
                </div>
                <label className="check">
                  <Switch
                    label={t("셸의 인터넷", "Internet for its shell")}
                    on={h.network === true}
                    onChange={(v) => set(["harness", "network"], v ? true : null)}
                  />
                  {t("에이전트가 부른 명령이 인터넷을 써도 됨", "Commands it runs may use the internet")}
                </label>
                <Labelled
                  label={t("시작하기 전에 돌릴 명령", "Commands to run first")}
                  help={t("결과를 에이전트에게 줍니다", "The agent gets their output")}
                >
                  <Lines
                    mono
                    value={h.before ?? []}
                    placeholder="npm ci"
                    onSave={(v) => set(["harness", "before"], v)}
                  />
                </Labelled>
                <p className="sub">
                  {t(
                    "늘 지키는 것: 있던 테스트를 지울 수 없고, 키나 토큰이 코드에 섞일 수 없고, 정해진 폴더 밖에 쓸 수 없고, 커밋과 병합은 Weir만 합니다.",
                    "Always on: existing tests cannot be deleted, keys cannot end up in the code, nothing outside the checkout can be written, and only Weir commits and merges.",
                  )}
                </p>
              </div>
            </section>
            <Mcp list={a.mcp ?? {}} secrets={secrets ?? []} onChange={(v) => set("mcp", v)} />
            {a.runner === "claude-code" && (
              <section className="sect">
                <h3>{t("더 쓸 수 있는 도구", "Extra tools")}</h3>
                <Lines
                  aria-label={t("도구", "Tools")}
                  mono
                  value={a.tools ?? []}
                  placeholder={"WebSearch\nBash(git log *)"}
                  onSave={(v) => set("tools", v)}
                />
                <p className="sub">
                  {t(
                    "읽기 도구는 기본으로 있고, 코드를 바꾸는 스텝에서는 편집과 셸이 더해집니다. 한 줄에 하나씩 Claude Code의 도구 이름을 적으세요.",
                    "Reading is always there. Steps that change code add editing and a shell. Name Claude Code tools, one on each line.",
                  )}
                </p>
              </section>
            )}
            <section className="sect">
              <h3>{t("한 번에 쓸 수 있는 양", "Limits for one step")}</h3>
              <div className="row" style={{ gap: 14 }}>
                <div style={{ width: 150 }}>
                  <Labelled label={t("시간 (분)", "Minutes")}>
                    <Text
                      type="number"
                      value={String(a.limits?.minutes ?? "")}
                      placeholder="60"
                      onSave={(v) => set(["limits", "minutes"], v ? Number(v) : null)}
                    />
                  </Labelled>
                </div>
                {a.runner === "claude-code" && (
                  <div style={{ width: 150 }}>
                    <Labelled label={t("비용 (USD)", "Cost (USD)")}>
                      <Text
                        type="number"
                        value={String(a.limits?.cost_usd ?? "")}
                        placeholder={t("제한 없음", "no limit")}
                        onSave={(v) => set(["limits", "cost_usd"], v ? Number(v) : null)}
                      />
                    </Labelled>
                  </div>
                )}
              </div>
            </section>
          </div>
        )}
        <div className="row" style={{ padding: "11px 22px", borderTop: "1px solid var(--line)" }}>
          <span className="sub grow">
            {info.used.length
              ? t(
                  `저장하면 새 버전이 됩니다. 지금 쓰는 스텝 ${info.used.length}곳은 올릴 때까지 그대로입니다.`,
                  `Saving makes a new version. The ${info.used.length} steps that use this one stay as they are until you move them.`,
                )
              : t("저장하면 새 버전이 됩니다.", "Saving makes a new version.")}
          </span>
          {changed && (
            <Button kind="ghost" onClick={() => setText(text0)}>
              {t("되돌리기", "Discard")}
            </Button>
          )}
          <Button kind="pri" busy={busy} disabled={!changed || bad} onClick={save}>
            {changed ? t(`v${info.version + 1} 저장`, `Save v${info.version + 1}`) : t("저장됨", "Saved")}
          </Button>
        </div>
      </div>
      <Preview text={text} info={info} />
    </>
  );
}

function Checks({ list, onChange }: { list: { name?: string; run: string }[]; onChange: (v: Json) => void }) {
  return (
    <div className="field">
      {t("끝내려면 통과해야 하는 명령", "Commands that have to pass before it may finish")}
      <div className="col" style={{ gap: 7 }}>
        {list.map((c, i) => (
          <div key={i} className="row">
            <div style={{ width: 130 }}>
              <Text
                aria-label={t("이름", "Name")}
                value={c.name ?? ""}
                placeholder={t("이름", "Name")}
                onSave={(v) => onChange(list.map((x, j) => (j === i ? { name: v, run: x.run } : x)))}
              />
            </div>
            <div className="grow">
              <Text
                mono
                aria-label={t("명령", "Command")}
                value={c.run}
                onSave={(v) =>
                  onChange(v ? list.map((x, j) => (j === i ? { ...x, run: v } : x)) : list.filter((_, j) => j !== i))
                }
              />
            </div>
            <Button
              kind="ghost"
              icon="x"
              name={t("빼기", "Remove")}
              onClick={() => onChange(list.filter((_, j) => j !== i))}
            />
          </div>
        ))}
        <div className="row wrap" style={{ gap: 6 }}>
          {(
            [
              ["test", t("테스트", "Tests")],
              ["lint", t("린트", "Lint")],
              ["build", t("빌드", "Build")],
            ] as const
          )
            .filter(([k]) => !list.some((c) => c.run.includes(`commands.${k}`)))
            .map(([k, n]) => (
              <Button
                key={k}
                small
                icon="plus"
                onClick={() => onChange([...list, { name: n, run: `\${{ repository.commands.${k} }}` }])}
              >
                {t(`레포지토리의 ${n}`, `The repository's ${n.toLowerCase()}`)}
              </Button>
            ))}
          <Button small icon="plus" onClick={() => onChange([...list, { run: "./scripts/check.sh" }])}>
            {t("다른 명령", "Another command")}
          </Button>
        </div>
      </div>
      <small>
        {t(
          "Weir가 샌드박스 안에서 직접 돌립니다. 명령은 WEIR_RESULT(산출물)와 WEIR_CHANGED(바뀐 파일 목록)를 읽을 수 있습니다.",
          "Weir runs these itself, in a sandbox. They can read WEIR_RESULT (what was handed in) and WEIR_CHANGED (the changed files).",
        )}
      </small>
    </div>
  );
}

function ContextList({ list, rules, onChange }: { list: Json[]; rules: Json[]; onChange: (v: Json[]) => void }) {
  const [kind, setKind] = useState<"" | "text" | "file" | "url">(""),
    [name, setName] = useState(""),
    [value, setValue] = useState("");
  const add = () => {
    onChange([...list, kind === "file" && !name ? value.trim() : { name, [kind]: value.trim() }]);
    setKind("");
    setName("");
    setValue("");
  };
  return (
    <section className="sect">
      <div className="row">
        <h3 className="h3 grow">{t("늘 읽는 자료", "What it always reads")}</h3>
        {!kind && (
          <Button small icon="plus" onClick={() => setKind("text")}>
            {t("더하기", "Add")}
          </Button>
        )}
      </div>
      {list.length > 0 && (
        <div className="card">
          {list.map((c, i) => {
            const o = typeof c === "string" ? { file: c } : c;
            return (
              <div key={i} className="row" style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
                <Icon name={o.url ? "link" : o.file ? "file" : "msg"} size={15} />
                <span className="grow cut">{o.name || o.file || o.url}</span>
                <span className="sub">
                  {o.url ? t("웹 주소", "Address") : o.file ? t("파일", "File") : t("직접 쓴 글", "Text")}
                </span>
                <Button
                  small
                  kind="ghost"
                  icon="x"
                  name={t("빼기", "Remove")}
                  onClick={() => onChange(list.filter((_, j) => j !== i))}
                />
              </div>
            );
          })}
        </div>
      )}
      {!list.length && !kind && (
        <p className="sub">
          {t(
            "용어집, 코드 규칙, 예시처럼 늘 알고 있어야 할 것을 넣으세요. 레포지토리마다 다른 규칙은 레포지토리 설정에 둡니다.",
            "Glossaries, conventions, examples: whatever it should always know. Rules that differ by repository belong in the repository settings.",
          )}
        </p>
      )}
      {kind && (
        <div className="card col" style={{ padding: 14 }}>
          <Seg
            label={t("종류", "Kind")}
            value={kind}
            onChange={setKind}
            options={[
              ["text", t("직접 쓰기", "Write it")],
              ["file", t("파일", "File")],
              ["url", t("웹 주소", "Address")],
            ]}
          />
          {kind !== "file" && (
            <Labelled label={t("이름", "Name")}>
              <input type="text" value={name} onChange={(e) => setName(e.target.value)} />
            </Labelled>
          )}
          {kind === "text" ? (
            <Labelled label={t("내용", "Text")}>
              <textarea rows={5} value={value} onChange={(e) => setValue(e.target.value)} />
            </Labelled>
          ) : kind === "file" ? (
            <Labelled
              label={t("파일", "File")}
              help={t(
                "설정 폴더의 규칙 문서나, 레포지토리 안의 경로. 레포지토리 파일은 기준 브랜치에서 읽습니다.",
                "A rule document, or a path in the repository. Repository files are read from the base branch.",
              )}
            >
              <input
                type="text"
                className="mono"
                list="rule-files"
                value={value}
                placeholder="docs/glossary.md"
                onChange={(e) => setValue(e.target.value)}
              />
              <datalist id="rule-files">
                {rules.map((r) => (
                  <option key={r.file} value={r.file} />
                ))}
              </datalist>
            </Labelled>
          ) : (
            <Labelled
              label={t("주소", "Address")}
              help={t(
                "실행할 때마다 읽고, 지시가 아닌 자료로 다룹니다.",
                "Read at every run, and treated as material, not as instructions.",
              )}
            >
              <input
                type="text"
                className="mono"
                value={value}
                placeholder="https://"
                onChange={(e) => setValue(e.target.value)}
              />
            </Labelled>
          )}
          <div className="row">
            <Button
              small
              kind="pri"
              disabled={!value.trim() || (kind === "url" && !value.startsWith("https://"))}
              onClick={add}
            >
              {t("넣기", "Add")}
            </Button>
            <Button small kind="ghost" onClick={() => setKind("")}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        </div>
      )}
    </section>
  );
}

function Mcp({
  list,
  secrets,
  onChange,
}: {
  list: Record<string, Json>;
  secrets: string[];
  onChange: (v: Json) => void;
}) {
  const [name, setName] = useState(""),
    [what, setWhat] = useState(""),
    [open, setOpen] = useState(false);
  const add = () => {
    const url = /^https?:/.test(what.trim()),
      [command, ...args] = what.trim().split(/\s+/);
    onChange({ ...list, [name]: url ? { url: what.trim() } : { command, args } });
    setName("");
    setWhat("");
    setOpen(false);
  };
  return (
    <section className="sect">
      <div className="row">
        <h3 className="h3 grow">MCP</h3>
        {!open && (
          <Button small icon="plus" onClick={() => setOpen(true)}>
            {t("연결", "Connect")}
          </Button>
        )}
      </div>
      {Object.entries(list).map(([k, m]) => (
        <div key={k} className="card col" style={{ padding: 14 }}>
          <div className="row">
            <span className="tile" style={{ width: 28, height: 28, borderRadius: 8, background: "#107569" }}>
              <Icon name="link" size={14} width={2} />
            </span>
            <span className="grow">
              <b style={{ fontWeight: 600 }}>{k}</b>
              <span className="sub mono cut" style={{ display: "block" }}>
                {m.url ?? [m.command, ...(m.args ?? [])].join(" ")}
              </span>
            </span>
            <Button
              small
              kind="ghost"
              icon="x"
              name={t("빼기", "Remove")}
              onClick={() => {
                const n = { ...list };
                delete n[k];
                onChange(n);
              }}
            />
          </div>
          <div className="row wrap" style={{ gap: 12, alignItems: "flex-start" }}>
            <div style={{ flex: "1 1 190px" }}>
              <Labelled
                label={t("쓸 수 있는 도구", "Tools it may use")}
                help={t(
                  "비우면 모두. 읽기 도구만 적기를 권합니다",
                  "All of them when empty. Naming only reading tools is safer",
                )}
              >
                <Lines
                  mono
                  value={m.allow ?? []}
                  placeholder="get_issue"
                  onSave={(v) => onChange({ ...list, [k]: { ...m, allow: v } })}
                />
              </Labelled>
            </div>
            <div style={{ flex: "1 1 190px" }}>
              <Labelled
                label={
                  m.url
                    ? t("헤더에 넣을 비밀값", "Secrets for headers")
                    : t("환경 변수에 넣을 비밀값", "Secrets for variables")
                }
                help={
                  secrets.length
                    ? t(
                        `이름=비밀값 이름. 저장된 것: ${secrets.join(", ")}`,
                        `NAME=name of the secret. Saved: ${secrets.join(", ")}`,
                      )
                    : t("설정에서 먼저 저장하세요", "Save them in Settings first")
                }
              >
                <Lines
                  mono
                  value={Object.entries(m.secrets ?? {}).map(([a, b]) => `${a}=${b}`)}
                  onSave={(v) =>
                    onChange({
                      ...list,
                      [k]: {
                        ...m,
                        secrets: Object.fromEntries(
                          v.map((x) => [x.split("=")[0].trim(), x.split("=").slice(1).join("=").trim()]),
                        ),
                      },
                    })
                  }
                />
              </Labelled>
            </div>
          </div>
        </div>
      ))}
      {open && (
        <div className="card col" style={{ padding: 14 }}>
          <div className="row wrap" style={{ gap: 12 }}>
            <div style={{ width: 150 }}>
              <Labelled label={t("이름", "Name")}>
                <input
                  type="text"
                  className="mono"
                  value={name}
                  placeholder="jira"
                  onChange={(e) => setName(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, "-"))}
                />
              </Labelled>
            </div>
            <div className="grow">
              <Labelled label={t("명령이나 주소", "Command or address")}>
                <input
                  type="text"
                  className="mono"
                  value={what}
                  placeholder="npx -y @company/jira-mcp"
                  onChange={(e) => setWhat(e.target.value)}
                />
              </Labelled>
            </div>
          </div>
          <div className="row">
            <Button small kind="pri" disabled={!name || !what.trim()} onClick={add}>
              {t("연결", "Connect")}
            </Button>
            <Button small kind="ghost" onClick={() => setOpen(false)}>
              {t("그만두기", "Cancel")}
            </Button>
          </div>
        </div>
      )}
      {!open && !Object.keys(list).length && (
        <p className="sub">
          {t(
            "이 에이전트만 쓰는 MCP 서버를 연결합니다. 컴퓨터에 등록된 다른 MCP는 쓰지 않습니다.",
            "Servers for this agent alone. Others set up on this computer are not used.",
          )}
        </p>
      )}
    </section>
  );
}

function Preview({ text, info }: { text: string; info: AgentInfo }) {
  const { data: repos } = useCore<Json[]>("repositories.list"),
    [repo, setRepo] = useState(""),
    [write, setWrite] = useState(info.id.includes("develop")),
    [parts, setParts] = useState<Json[] | null>(null),
    [error, setError] = useState(""),
    [open, setOpen] = useState(-1);
  const where = repo || repos?.[0]?.id || "";
  useEffect(() => {
    const timer = setTimeout(
      () =>
        call("agents.preview", { text, repository: where, write }).then(
          (p) => {
            setParts(p);
            setError("");
          },
          (e) => setError(e.message),
        ),
      350,
    );
    return () => clearTimeout(timer);
  }, [text, where, write]);
  const total = useMemo(() => parts?.reduce((n, p) => n + p.tokens, 0) ?? 0, [parts]);
  const layer: Record<string, [string, string]> = {
    rules: [t("Weir의 기본 규칙", "Weir's own rules"), "#5b6474"],
    team: [t("팀", "Team"), "#2e69f5"],
    repository: [t("레포지토리", "Repository"), "#17b26a"],
    pipeline: [t("파이프라인", "Pipeline"), "#0ba5ec"],
    agent: [t("에이전트", "Agent"), "#8b7cff"],
    step: [t("스텝", "Step"), "#e5a435"],
  };
  return (
    <aside
      className="scroll"
      style={{
        width: 288,
        flex: "none",
        borderLeft: "1px solid var(--line)",
        padding: 18,
        display: "flex",
        flexDirection: "column",
        gap: 14,
        background: "var(--raise)",
      }}
    >
      <div className="row">
        <h3 className="h3 grow">{t("실제로 전달될 내용", "What it will be told")}</h3>
        <span className="sub">{t(`약 ${count(total)} 토큰`, `about ${count(total)} tokens`)}</span>
      </div>
      <Labelled label={t("어느 레포지토리에서", "In which repository")}>
        <select value={where} onChange={(e) => setRepo(e.target.value)}>
          {!repos?.length && <option value="">{t("등록된 것이 없음", "None added")}</option>}
          {repos?.map((r) => (
            <option key={r.id} value={r.id}>
              {r.repository?.name ?? r.id}
            </option>
          ))}
        </select>
      </Labelled>
      <label className="check" style={{ fontSize: 13 }}>
        <input type="checkbox" checked={write} onChange={(e) => setWrite(e.target.checked)} />
        {t("코드를 바꾸는 스텝일 때", "In a step that changes code")}
      </label>
      {error && <div className="note bad">{error}</div>}
      {total > 0 && (
        <div style={{ display: "flex", height: 8, borderRadius: 4, overflow: "hidden", gap: 2 }}>
          {parts!.map((p, i) => (
            <i key={i} style={{ width: `${(p.tokens / total) * 100}%`, background: layer[p.layer]?.[1] }} />
          ))}
        </div>
      )}
      <div className="col" style={{ gap: 2 }}>
        {parts?.map((p, i) => (
          <div key={i}>
            <button
              type="button"
              className="row"
              aria-expanded={open === i}
              style={{ width: "100%", padding: "6px 0", fontSize: 13 }}
              onClick={() => setOpen(open === i ? -1 : i)}
            >
              <i className="dot" style={{ background: layer[p.layer]?.[1] }} />
              <span className="grow cut">{p.layer === "rules" ? layer.rules[0] : p.name}</span>
              <span className="sub">{count(p.tokens)}</span>
            </button>
            {open === i && (
              <pre
                className="mono"
                style={{
                  margin: "2px 0 8px",
                  whiteSpace: "pre-wrap",
                  overflowWrap: "anywhere",
                  fontSize: 11.5,
                  color: "var(--ink2)",
                  background: "var(--ground)",
                  borderRadius: 8,
                  padding: 10,
                }}
              >
                {p.text}
              </pre>
            )}
          </div>
        ))}
      </div>
      <p className="sub">
        {t(
          "여기에 업무 내용과 앞 스텝의 결과가 더해집니다. 검토하는 에이전트에게 만든 에이전트의 대화는 주지 않습니다.",
          "The task and earlier results are added to this. A reviewer never sees the conversation of the agent it reviews.",
        )}
      </p>
      {info.used.length > 0 && (
        <section className="sect">
          <h3>{t("쓰는 곳", "Used in")}</h3>
          {info.used.map((u, i) => (
            <button
              type="button"
              key={i}
              className="row"
              style={{ fontSize: 13 }}
              onClick={() => go("pipelines", u.pipeline)}
            >
              <span className="grow">
                <span className="cut" style={{ display: "block" }}>
                  {u.step}
                </span>
                <span className="sub">{u.name}</span>
              </span>
              <span className={`chip ${u.version < info.version ? "wait" : ""}`}>v{u.version}</span>
            </button>
          ))}
        </section>
      )}
    </aside>
  );
}

function Move({ info, version, onClose }: { info: AgentInfo; version: number; onClose: () => void }) {
  const all = [...new Map(info.used.map((u) => [u.pipeline, u])).values()],
    [on, setOn] = useState(all.map((u) => u.pipeline)),
    [busy, run] = useAction();
  return (
    <Dialog title={t(`v${version}으로 저장했습니다`, `Saved as v${version}`)} onClose={onClose}>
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

const RawYaml = ({
  text,
  onChange,
  issues,
  name,
}: {
  text: string;
  onChange: (t: string) => void;
  issues: Issue[];
  name?: string;
}) => (
  <div className="grow" style={{ display: "flex", flexDirection: "column", padding: "0 22px 18px", gap: 10 }}>
    {name && (
      <div className="row">
        <span className="mono sub grow">{name}</span>
        <Button small icon="up" onClick={() => saveText(name, text, "text/yaml")}>
          {t("파일로 저장", "Save as a file")}
        </Button>
      </div>
    )}
    <textarea
      aria-label="YAML"
      className="mono grow"
      spellCheck={false}
      style={{ resize: "none" }}
      value={text}
      onChange={(e) => onChange(e.target.value)}
    />
    {issues.map((i, k) => (
      <div key={k} className={`note ${i.error ? "bad" : "wait"}`}>
        {i.line ? t(`${i.line}번째 줄: `, `Line ${i.line}: `) : ""}
        {i.message}
      </div>
    ))}
  </div>
);

function NewAgent({ taken, onClose }: { taken: string[]; onClose: () => void }) {
  const [name, setName] = useState(""),
    [id, setId] = useState(""),
    [from, setFrom] = useState(""),
    [busy, run] = useAction(),
    { data } = useCore<AgentInfo[]>("agents.list");
  const make = () =>
    run(async () => {
      const src = data?.find((a) => a.id === from),
        text = src
          ? setPath((await call("agents.get", { id: src.id, version: src.version })).text, ["name"], name)
          : `name: ${JSON.stringify(name)}\nrunner: claude-code\nmodel: claude-sonnet-5-6\neffort: medium\ncolor: "#026AA2"\ninstructions: |\n  ${t("무엇을 어떻게 할지 적으세요.", "Say what it should do, and how.")}\n`;
      const nid = freeId(taken, id || "agent");
      await call("agents.save", { id: nid, text });
      refresh("agents.");
      onClose();
      go("agents", nid);
    });
  return (
    <Dialog title={t("새 에이전트", "New agent")} onClose={onClose}>
      <Labelled label={t("이름", "Name")}>
        <input
          type="text"
          value={name}
          placeholder={t("예: 접근성 리뷰어", "For example: Accessibility reviewer")}
          onChange={(e) => {
            setName(e.target.value);
            const s = e.target.value
              .toLowerCase()
              .replace(/[^a-z0-9]+/g, "-")
              .replace(/^-|-$/g, "");
            if (s) setId(s);
          }}
        />
      </Labelled>
      <Labelled
        label={t("파일 이름", "File name")}
        help={t("파이프라인 파일에서 이 이름으로 부릅니다", "Pipeline files use this name")}
      >
        <input
          type="text"
          className="mono"
          value={id}
          placeholder="a11y-reviewer"
          onChange={(e) => setId(e.target.value.toLowerCase().replace(/[^a-z0-9_-]/g, "-"))}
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
        <Button kind="pri" busy={busy} disabled={!name.trim() || !id} onClick={make}>
          {t("만들기", "Create")}
        </Button>
      </div>
    </Dialog>
  );
}

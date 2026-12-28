import { useEffect, useState } from "react";
import { call, go, refresh, toast, useAction, useCore, useKept } from "../lib/core";
import type { Json } from "../lib/types";
import { ago, t } from "../lib/words";
import { Button, Dialog, Labelled, Lines, Loading, Seg, Tabs } from "../ui/parts";
import { MODELS } from "./Agents";
import { recordWord } from "./Run";
import { ToolState } from "./Setup";

type Tab = "models" | "rules" | "secrets" | "general" | "record";
export function SettingsPage({ tab }: { tab?: string }) {
  const now = (["models", "rules", "secrets", "general", "record"].includes(tab ?? "") ? tab : "models") as Tab;
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1>{t("설정", "Settings")}</h1>
        <Tabs
          value={now}
          onChange={(v) => go("settings", v)}
          options={[
            ["models", t("모델 연결", "Model connections")],
            ["rules", t("팀 규칙", "Team rules")],
            ["secrets", t("비밀값", "Secrets")],
            ["general", t("일반", "General")],
            ["record", t("기록", "Record")],
          ]}
        />
      </div>
      <div className="body scroll">
        <div style={{ maxWidth: 760, margin: "0 auto", display: "flex", flexDirection: "column", gap: 28 }}>
          {
            {
              models: <Models />,
              rules: <Rules />,
              secrets: <SecretList />,
              general: <General />,
              record: <Records />,
            }[now]
          }
        </div>
      </div>
    </div>
  );
}

function Models() {
  const { data: tools } = useCore<Json>("connections.probe"),
    { data } = useCore<Json[]>("connections.list"),
    [edit, setEdit] = useState<Json>(null),
    [busy, run] = useAction(),
    [result, setResult] = useState<Record<string, Json>>({});
  const test = (key: string, runner: string, model: string, connection?: Json) =>
    run(async () => {
      setResult((r) => ({ ...r, [key]: "…" }));
      const x = await call("connections.test", { runner, model, connection });
      setResult((r) => ({ ...r, [key]: x }));
    });
  const say = (r: Json) =>
    r === "…" ? (
      <span className="sub row">
        <span className="spin" />
        {t("모델에 짧게 물어보는 중", "Asking the model something short")}
      </span>
    ) : (
      r &&
      (r.ok ? (
        <span className="chip ok">{t("답이 왔습니다", "It answered")}</span>
      ) : (
        <div className="note bad" style={{ overflowWrap: "anywhere" }}>
          {r.kind === "sign-in"
            ? t("로그인이 필요합니다. ", "It needs a sign-in. ")
            : r.kind === "model"
              ? t("이 모델을 쓸 수 없습니다. ", "This model cannot be used. ")
              : ""}
          {r.error}
        </div>
      ))
    );
  return (
    <>
      <section className="sect">
        <h3>{t("로그인된 도구", "Signed-in tools")}</h3>
        <p className="sub" style={{ marginTop: -6 }}>
          {t(
            "연결을 고르지 않은 에이전트는 이 컴퓨터에 로그인된 계정으로 일합니다.",
            "Agents without a connection use the account signed in on this computer.",
          )}
        </p>
        <div className="card">
          {(
            [
              ["claude", "Claude Code", "claude-code", "claude auth login", "claude update"],
              ["codex", "Codex", "codex", "codex login", "npm install -g @openai/codex@latest"],
            ] as const
          ).map(([k, n, r, c, u], i) => (
            <div key={k} style={{ borderTop: i ? "1px solid var(--line)" : 0 }}>
              <div className="row" style={{ paddingRight: 14 }}>
                <div className="grow">
                  <ToolState name={n} state={tools?.[k]} command={c} update={u} />
                </div>
                <Button
                  small
                  busy={busy && result[k] === "…"}
                  disabled={!tools?.[k]?.installed}
                  onClick={() => test(k, r, MODELS[r][0])}
                >
                  {t("시험", "Test")}
                </Button>
              </div>
              {result[k] && <div style={{ padding: "0 14px 12px 30px" }}>{say(result[k])}</div>}
            </div>
          ))}
        </div>
      </section>
      <section className="sect">
        <div className="row">
          <h3 className="h3 grow">{t("직접 등록한 연결", "Your own connections")}</h3>
          <Button
            small
            icon="plus"
            onClick={() => setEdit({ id: "", name: "", provider: "claude", base_url: "", models: {} })}
          >
            {t("연결 추가", "Add a connection")}
          </Button>
        </div>
        <p className="sub" style={{ marginTop: -6 }}>
          {t(
            "사내 게이트웨이나 별도 키를 쓸 때 등록합니다. Claude와 OpenAI 형식만 받습니다.",
            "For your own gateway or a separate key. Claude and OpenAI formats only.",
          )}
        </p>
        {data?.map(({ connection: c, has_key }) => (
          <div key={c.id} className="card col" style={{ padding: 14 }}>
            <div className="row">
              <span className="tile" style={{ background: c.provider === "claude" ? "#b5563a" : "#0e8a6b" }}>
                {c.provider === "claude" ? "C" : "O"}
              </span>
              <span className="grow">
                <b style={{ fontWeight: 600 }}>{c.name}</b>
                <span className="sub mono cut" style={{ display: "block" }}>
                  {c.base_url || t("공식 API", "Official API")}
                </span>
              </span>
              {!has_key && <span className="chip wait">{t("키 없음", "No key")}</span>}
              <Button
                small
                onClick={() =>
                  test(
                    c.id,
                    c.provider === "claude" ? "claude-code" : "codex",
                    MODELS[c.provider === "claude" ? "claude-code" : "codex"][0],
                    c,
                  )
                }
              >
                {t("시험", "Test")}
              </Button>
              <Button small kind="ghost" onClick={() => setEdit({ ...c, old: true })}>
                {t("고치기", "Edit")}
              </Button>
            </div>
            {say(result[c.id])}
          </div>
        ))}
        {data && !data.length && <p className="sub">{t("아직 없습니다.", "None yet.")}</p>}
      </section>
      {edit && <Connection start={edit} onClose={() => setEdit(null)} />}
    </>
  );
}

function Connection({ start, onClose }: { start: Json; onClose: () => void }) {
  const [c, setC] = useState<Json>(start),
    [key, setKey] = useState(""),
    [busy, run] = useAction(),
    set = (k: string, v: Json) => setC({ ...c, [k]: v });
  const { old, ...conn } = c;
  return (
    <Dialog title={old ? c.name : t("연결 추가", "Add a connection")} onClose={onClose}>
      {!old && (
        <Seg
          label={t("형식", "Format")}
          value={c.provider}
          onChange={(v) => set("provider", v)}
          options={[
            ["claude", "Claude"],
            ["openai", "OpenAI"],
          ]}
        />
      )}
      <Labelled label={t("이름", "Name")}>
        <input
          type="text"
          value={c.name}
          placeholder={t("사내 게이트웨이", "Company gateway")}
          onChange={(e) =>
            setC({
              ...c,
              name: e.target.value,
              id: old
                ? c.id
                : e.target.value
                    .toLowerCase()
                    .replace(/[^a-z0-9]+/g, "-")
                    .replace(/^-|-$/g, "") || `${c.provider}-1`,
            })
          }
        />
      </Labelled>
      <Labelled label={t("엔드포인트 주소", "Endpoint")} help={t("비우면 공식 API", "The official API when empty")}>
        <input
          type="text"
          className="mono"
          value={c.base_url ?? ""}
          placeholder={c.provider === "claude" ? "https://llm.example.com/anthropic" : "https://llm.example.com/v1"}
          onChange={(e) => set("base_url", e.target.value.trim())}
        />
      </Labelled>
      <Labelled
        label={t("API 키", "API key")}
        help={t(
          "이 컴퓨터의 키체인에만 저장합니다. 파일, 로그, 내보내기에는 들어가지 않고, 에이전트가 부른 명령에서도 보이지 않습니다.",
          "Kept only in this computer's keychain. It never goes into files, logs or exports, and commands run by agents cannot see it.",
        )}
      >
        <input
          type="password"
          autoComplete="off"
          value={key}
          placeholder={old ? t("그대로 두려면 비워 두세요", "Leave empty to keep it") : ""}
          onChange={(e) => setKey(e.target.value)}
        />
      </Labelled>
      <Labelled
        label={t("모델 이름이 다르면", "If models have other names there")}
        help={t("한 줄에 하나씩, 원래 이름=그곳의 이름", "One on each line: usual name=name there")}
      >
        <Lines
          mono
          value={Object.entries(c.models ?? {}).map(([a, b]) => `${a}=${b}`)}
          placeholder="claude-opus-5-6=company-opus"
          onSave={(v) =>
            set(
              "models",
              Object.fromEntries(
                v.map((x) => [x.split("=")[0].trim(), x.split("=").slice(1).join("=").trim()]).filter(([, b]) => b),
              ),
            )
          }
        />
      </Labelled>
      <Labelled label={t("한 달 상한 (USD)", "Monthly limit (USD)")}>
        <input
          type="number"
          value={c.monthly_usd ?? ""}
          onChange={(e) => set("monthly_usd", e.target.value ? Number(e.target.value) : undefined)}
        />
      </Labelled>
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          disabled={!c.name}
          onClick={() =>
            run(async () => {
              await call("connections.save", { connection: conn, key: key || undefined });
              refresh("connections.");
              toast(t("저장했습니다", "Saved"));
              onClose();
            })
          }
        >
          {t("저장", "Save")}
        </Button>
        <span className="grow" />
        {old && (
          <Button
            kind="ghost"
            className="bad"
            busy={busy}
            onClick={() =>
              run(async () => {
                await call("connections.delete", { id: c.id });
                refresh("connections.");
                onClose();
              })
            }
          >
            {t("지우기", "Delete")}
          </Button>
        )}
      </div>
    </Dialog>
  );
}

function Rules() {
  const { data } = useCore<Json>("settings.get"),
    { data: docs } = useCore<Json[]>("rules.list"),
    // Only what was changed here, so that nothing saved elsewhere in the meantime is undone.
    [edits, setEdits] = useKept<Json>("team rules", {}),
    [open, setOpen] = useState<Json>(null),
    [busy, run] = useAction();
  if (!data) return <Loading />;
  const s = { ...data.settings, ...edits },
    set = (k: string, v: Json) => setEdits({ ...edits, [k]: v }),
    uses = (f: string) => (s.context ?? []).some((c: Json) => c.file === f);
  return (
    <>
      <section className="sect">
        <h3>{t("모든 에이전트가 따르는 지침", "What every agent follows")}</h3>
        <textarea
          rows={7}
          aria-label={t("지침", "Instructions")}
          value={s.instructions ?? ""}
          placeholder={t("예: 고객 정보를 로그에 남기지 않습니다", "For example: never log customer data")}
          onChange={(e) => set("instructions", e.target.value)}
        />
      </section>
      <section className="sect">
        <div className="row">
          <h3 className="h3 grow">{t("규칙 문서", "Rule documents")}</h3>
          <Button small icon="plus" onClick={() => setOpen({ file: "", text: "" })}>
            {t("새 문서", "New document")}
          </Button>
        </div>
        <div className="card">
          {docs?.map((d, i) => (
            <div
              key={d.file}
              className="row"
              style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}
            >
              <button type="button" className="link mono grow cut" onClick={() => setOpen(d)}>
                {d.file}
              </button>
              <label className="check" style={{ fontSize: 13 }}>
                <input
                  type="checkbox"
                  checked={uses(d.file)}
                  onChange={(e) =>
                    set(
                      "context",
                      e.target.checked
                        ? [...(s.context ?? []), { file: d.file }]
                        : s.context.filter((c: Json) => c.file !== d.file),
                    )
                  }
                />
                {t("모두에게", "For everyone")}
              </label>
            </div>
          ))}
          {!docs?.length && (
            <p className="sub" style={{ padding: 13 }}>
              {t(
                "긴 규칙은 문서로 두고, 필요한 에이전트나 스텝에만 붙일 수 있습니다.",
                "Keep long rules as documents, and attach them only where they are needed.",
              )}
            </p>
          )}
        </div>
      </section>
      <section className="sect">
        <h3>{t("모든 레포지토리에서 보호할 경로", "Protected in every repository")}</h3>
        <Lines
          mono
          rows={3}
          value={s.protected ?? []}
          placeholder="**/secrets/**"
          aria-label={t("경로", "Paths")}
          onSave={(v) => set("protected", v)}
        />
      </section>
      <section className="sect">
        <h3>{t("작은 변경", "Small changes")}</h3>
        <div style={{ width: 200 }}>
          <Labelled
            label={t("파일 몇 개까지", "Up to how many files")}
            help={t("보호 경로가 있으면 하나라도 작은 변경이 아닙니다", "Never when a protected path is touched")}
          >
            <input
              type="number"
              min={0}
              value={s.small_files ?? 3}
              onChange={(e) => set("small_files", Number(e.target.value))}
            />
          </Labelled>
        </div>
      </section>
      <div className="row">
        <Button
          kind="pri"
          busy={busy}
          onClick={() =>
            run(async () => {
              await call("settings.save", { settings: s });
              setEdits({});
              refresh();
              toast(
                t(
                  "저장했습니다. 파이프라인을 다시 배포하면 적용됩니다.",
                  "Saved. Deploy the pipelines again to use this.",
                ),
              );
            })
          }
        >
          {t("저장", "Save")}
        </Button>
      </div>
      {open && <Doc start={open} onClose={() => setOpen(null)} />}
    </>
  );
}
function Doc({ start, onClose }: { start: Json; onClose: () => void }) {
  const [file, setFile] = useState(start.file.replace(/^rules\/|\.md$/g, "")),
    [text, setText] = useState(start.text),
    [busy, run] = useAction();
  return (
    <Dialog wide title={start.file || t("새 규칙 문서", "New rule document")} onClose={onClose}>
      {!start.file && (
        <Labelled label={t("파일 이름", "File name")}>
          <input
            type="text"
            className="mono"
            value={file}
            placeholder="code-style"
            onChange={(e) => setFile(e.target.value.replace(/[^\w가-힣-]/g, "-"))}
          />
        </Labelled>
      )}
      <textarea
        className="mono"
        rows={18}
        aria-label={t("내용", "Text")}
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div>
        <Button
          kind="pri"
          busy={busy}
          disabled={!file}
          onClick={() =>
            run(async () => {
              await call("rules.save", { file: `rules/${file}.md`, text });
              refresh("rules.");
              onClose();
            })
          }
        >
          {t("저장", "Save")}
        </Button>
      </div>
    </Dialog>
  );
}

function SecretList() {
  const { data } = useCore<string[]>("secrets.list"),
    [name, setName] = useState(""),
    [value, setValue] = useState(""),
    [busy, run] = useAction();
  return (
    <section className="sect">
      <h3>{t("저장한 비밀값", "Saved secrets")}</h3>
      <p className="sub" style={{ marginTop: -6 }}>
        {t(
          "값은 키체인에만 있고 다시 볼 수 없습니다. 파이프라인과 확장에는 이름만 적습니다.",
          "Values stay in the keychain and cannot be shown again. Pipelines and extensions only name them.",
        )}
      </p>
      <div className="card">
        {data?.map((n, i) => (
          <div key={n} className="row" style={{ padding: "8px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
            <span className="mono grow">{n}</span>
            <Button
              small
              kind="ghost"
              className="bad"
              onClick={() =>
                run(async () => {
                  await call("secrets.delete", { name: n });
                  refresh("secrets.", "extensions.");
                })
              }
            >
              {t("지우기", "Delete")}
            </Button>
          </div>
        ))}
        {!data?.length && (
          <p className="sub" style={{ padding: 13 }}>
            {t("아직 없습니다.", "None yet.")}
          </p>
        )}
      </div>
      <div className="row wrap" style={{ alignItems: "flex-end" }}>
        <div style={{ flex: "1 1 180px" }}>
          <Labelled label={t("이름", "Name")}>
            <input
              type="text"
              className="mono"
              value={name}
              placeholder="SLACK_WEBHOOK"
              onChange={(e) => setName(e.target.value.trim())}
            />
          </Labelled>
        </div>
        <div style={{ flex: "2 1 240px" }}>
          <Labelled label={t("값", "Value")}>
            <input type="password" autoComplete="off" value={value} onChange={(e) => setValue(e.target.value)} />
          </Labelled>
        </div>
        <Button
          kind="pri"
          busy={busy}
          disabled={!name || !value}
          onClick={() =>
            run(async () => {
              await call("secrets.set", { name, value });
              setName("");
              setValue("");
              refresh("secrets.");
              toast(t("저장했습니다", "Saved"));
            })
          }
        >
          {t("저장", "Save")}
        </Button>
      </div>
    </section>
  );
}

function General() {
  const { data } = useCore<Json>("settings.get"),
    [busy, run] = useAction(),
    [theme, setTheme] = useState(document.documentElement.dataset.theme === "light" ? "light" : "dark"),
    [now, setNow] = useState<Json>(null);
  useEffect(() => setNow(null), [data]);
  if (!data) return <Loading />;
  const s = now ?? data.settings;
  const save = (next: Json) => {
    setNow(next);
    void run(async () => {
      await call("settings.save", { settings: next }).catch((e) => {
        // Not saved, so do not show it as if it were.
        setNow(null);
        throw e;
      });
      refresh("settings.", "overview");
    });
  };
  return (
    <>
      <section className="sect">
        <h3>{t("화면", "Display")}</h3>
        <div className="row wrap" style={{ gap: 20 }}>
          <div className="field">
            {t("테마", "Theme")}
            <Seg
              label={t("테마", "Theme")}
              value={theme}
              options={[
                ["dark", t("어둡게", "Dark")],
                ["light", t("밝게", "Light")],
              ]}
              onChange={(v) => {
                setTheme(v);
                localStorage.setItem("weir-theme", v);
                if (v === "light") document.documentElement.dataset.theme = "light";
                else delete document.documentElement.dataset.theme;
              }}
            />
          </div>
          <div className="field">
            {t("언어", "Language")}
            <Seg
              label={t("언어", "Language")}
              value={s.language || "ko"}
              options={[
                ["ko", "한국어"],
                ["en", "English"],
              ]}
              onChange={(v) => save({ ...s, language: v })}
            />
          </div>
        </div>
        <p className="sub">
          {t(
            "언어는 화면과 에이전트가 쓰는 글에 모두 적용됩니다.",
            "The language applies to this window and to what agents write.",
          )}
        </p>
      </section>
      <section className="sect">
        <h3>{t("동시에 할 일", "At the same time")}</h3>
        <div className="row" style={{ gap: 16 }}>
          <div style={{ width: 150 }}>
            <Labelled label={t("실행", "Runs")}>
              <input
                type="number"
                min={1}
                max={32}
                defaultValue={s.max_runs ?? 4}
                onBlur={(e) => save({ ...s, max_runs: Number(e.target.value) })}
              />
            </Labelled>
          </div>
          <div style={{ width: 150 }}>
            <Labelled label={t("에이전트", "Agents")}>
              <input
                type="number"
                min={1}
                max={32}
                defaultValue={s.max_agents ?? 4}
                onBlur={(e) => save({ ...s, max_agents: Number(e.target.value) })}
              />
            </Labelled>
          </div>
        </div>
        <p className="sub">{t("앱을 다시 켜면 적용됩니다.", "Takes effect the next time the app starts.")}</p>
      </section>
      <section className="sect">
        <h3>{t("폴더", "Folders")}</h3>
        <div className="card">
          {[
            [
              t("설정", "Settings"),
              data!.home,
              t(
                "파이프라인, 에이전트, 규칙. Git에 올려 팀과 나눌 수 있습니다",
                "Pipelines, agents and rules. Put it in Git to share with your team",
              ),
            ],
            [t("기록", "Records"), data!.data, t("실행과 승인 기록", "Runs and approvals")],
          ].map(([k, v, w], i) => (
            <div key={k} style={{ padding: "10px 13px", borderTop: i ? "1px solid var(--line)" : 0 }}>
              <b style={{ fontWeight: 600 }}>{k}</b> <span className="sub">{w}</span>
              <div className="mono sub">{v}</div>
            </div>
          ))}
        </div>
      </section>
      <section className="sect">
        <h3>{t("승인이 막을 수 있는 것", "What approvals can and cannot stop")}</h3>
        <p style={{ color: "var(--ink2)" }}>
          {t(
            "Weir의 승인은 에이전트와 파이프라인을 멈춥니다. 이 컴퓨터에서 도는 다른 프로그램까지 막지는 못합니다. 병합을 확실히 지키려면 GitHub에서 기준 브랜치를 보호하고 리뷰를 필수로 하세요.",
            "Weir's approvals hold back agents and pipelines. They cannot hold back other programs on this computer. To be sure about merges, protect the base branch on GitHub and require a review.",
          )}
        </p>
      </section>
      <div>
        <Button busy={busy} onClick={() => go("setup")}>
          {t("처음 설정 다시 보기", "Open the first-time setup")}
        </Button>
      </div>
    </>
  );
}

function Records() {
  const { data } = useCore<Json[]>("record");
  if (!data) return <Loading />;
  return (
    <section className="sect">
      <h3>{t("누가 무엇을 결정했나", "Who decided what")}</h3>
      <p className="sub" style={{ marginTop: -6 }}>
        {t("고치거나 지울 수 없습니다.", "This cannot be changed or deleted.")}
      </p>
      <div className="card">
        {data.map((r, i) => (
          <div
            key={r.id}
            className="row"
            style={{ padding: "9px 13px", borderTop: i ? "1px solid var(--line)" : 0, alignItems: "flex-start" }}
          >
            <span className="sub" style={{ width: 82 }}>
              {ago(r.at)}
            </span>
            <span className="grow">
              <b style={{ fontWeight: 600 }}>{r.who === "weir" ? "Weir" : r.who}</b> {recordWord(r.what)}
              {r.title && (
                <>
                  {" "}
                  <button type="button" className="link" onClick={() => go("runs", r.run_id)}>
                    {r.title}
                  </button>
                </>
              )}
              {r.detail?.pipeline && !r.title && (
                <span className="mono">
                  {" "}
                  {r.detail.pipeline} v{r.detail.number}
                </span>
              )}
              {r.detail?.reason && (
                <span className="sub" style={{ display: "block" }}>
                  {r.detail.reason}
                </span>
              )}
              {r.detail?.choices?.map((c: Json, k: number) => (
                <span key={k} className="sub" style={{ display: "block" }}>
                  {c.question} {c.label}
                </span>
              ))}
            </span>
          </div>
        ))}
        {!data.length && (
          <p className="sub" style={{ padding: 13 }}>
            {t("아직 없습니다.", "None yet.")}
          </p>
        )}
      </div>
    </section>
  );
}

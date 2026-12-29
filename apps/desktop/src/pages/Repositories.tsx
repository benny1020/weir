import { useRef, useState } from "react";
import { keep, call, forget, go, pickFolder, refresh, toast, useAction, useCore, useKept } from "../lib/core";
import { explain } from "../lib/said";
import type { Hosts, Json, RunRow } from "../lib/types";
import { ago, statusKind, statusWord, t } from "../lib/words";
import { HostChoice } from "../ui/HostChoice";
import { Icon } from "../ui/icons";
import { Button, Labelled, Lines, Loading, Problem } from "../ui/parts";
import { NEW } from "./Pipelines";

export function RepositoryPage({ id }: { id?: string }) {
  const { data, error } = useCore<Json>(id ? "repositories.get" : null, { id }),
    [found, setFound] = useState<Json>(null),
    [path, setPath] = useState(""),
    [bad, setBad] = useState(""),
    [busy, run] = useAction((e) => setBad(e.message));
  const inspect = (p: string) =>
    run(async () => {
      setPath(p);
      setBad("");
      setFound(await call("repositories.inspect", { path: p }));
    });
  if (id)
    return error ? (
      <div className="sheet">
        <Problem text={error} />
      </div>
    ) : data ? (
      <Edit key={data.text} id={id} start={data.repository} hosts={data.hosts} asks={data.asks} />
    ) : (
      <div className="sheet">
        <Loading />
      </div>
    );
  if (found)
    return (
      <Edit
        id={found.id}
        start={found.repository}
        hosts={found.hosts}
        asks={found.asks}
        fresh
        onBack={() => setFound(null)}
      />
    );
  const wrong = bad && explain(bad);
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <h1 className="grow">{t("레포지토리 추가", "Add a repository")}</h1>
      </div>
      <div className="empty" style={{ maxWidth: 520 }}>
        <span className="tile" style={{ background: "var(--blue)", width: 44, height: 44 }}>
          <Icon name="folder" size={22} />
        </span>
        <h2>{t("어느 폴더에서 일할까요?", "Which folder should it work in?")}</h2>
        <p>
          {t(
            "이 컴퓨터에 받아 둔 Git 폴더를 고르세요. 테스트와 린트 명령, 기준 브랜치는 찾아서 채웁니다. 여러분의 작업 폴더는 건드리지 않고, 실행마다 따로 복사본을 만들어 일합니다.",
            "Choose a Git folder on this computer. The test and lint commands and the base branch are filled in for you. Your own checkout is never touched: every run works in a copy of its own.",
          )}
        </p>
        <div className="row" style={{ width: "100%" }}>
          <input
            type="text"
            className="mono"
            aria-label={t("폴더", "Folder")}
            value={path}
            placeholder="~/work/order-service"
            aria-invalid={!!wrong}
            onChange={(e) => {
              setPath(e.target.value);
              setBad("");
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && path) void inspect(path);
            }}
          />
          <Button
            icon="folder"
            onClick={async () => {
              const d = await pickFolder();
              if (d) void inspect(d);
            }}
          >
            {t("찾기", "Browse")}
          </Button>
          <Button kind="pri" busy={busy} disabled={!path} onClick={() => inspect(path)}>
            {t("다음", "Next")}
          </Button>
        </div>
        {wrong && (
          <div className="field wrong" role="alert" style={{ textAlign: "left", width: "100%" }}>
            <small>{wrong.text}</small>
            {wrong.more && <small className="mono why">{wrong.more}</small>}
          </div>
        )}
      </div>
    </div>
  );
}

/** What a file in the home folder belongs to. */
const TOOL: [string, string][] = [
  [".npmrc", "npm"],
  [".yarnrc", "Yarn"],
  [".bunfig", "Bun"],
  [".gradle", "Gradle"],
  [".m2", "Maven"],
  [".sbt", "sbt"],
  [".ivy2", "sbt"],
  ["/uv/", "uv"],
  ["pypoetry", "Poetry"],
  ["pip", "pip"],
  [".pypirc", "PyPI"],
  [".bundle", "Bundler"],
  [".docker", "Docker"],
];

/** Files of the home folder that are opened to agents. Few need it, so it is folded away and says so. */
function Opened({ r, asks, set }: { r: Json; asks: string[]; set: (k: string, v: Json) => void }) {
  const read: string[] = r.readable ?? [],
    write: string[] = r.writable ?? [],
    n = read.length + write.length;
  return (
    <details className="more">
      <summary>
        <b>{t("에이전트에게 더 열어 줄 파일", "More files that agents may open")}</b>
        <span className="sub">{n ? t(`${n}개 열림`, `${n} open`) : t("없어도 됩니다", "Optional")}</span>
      </summary>
      <div className="col" style={{ gap: 14, paddingTop: 10 }}>
        <p className="sub">
          {t(
            "에이전트와 테스트는 작업 폴더와 빌드 도구만 봅니다. 홈 폴더의 나머지는 닫혀 있습니다.",
            "Agents and tests see their checkout and the build tools. The rest of your home folder is closed.",
          )}
        </p>
        {asks.length > 0 && (
          <div className="col" style={{ gap: 8 }}>
            {asks.map((f) => (
              <label key={f} className="check">
                <input
                  type="checkbox"
                  checked={read.includes(f)}
                  onChange={(e) => set("readable", e.target.checked ? [...read, f] : read.filter((x) => x !== f))}
                />
                <span>
                  <span className="mono">{f}</span>{" "}
                  <span className="sub">{TOOL.find(([part]) => f.includes(part))?.[1]}</span>
                </span>
              </label>
            ))}
            <p className="sub">
              {t(
                "비밀번호가 들어 있을 수 있습니다. 비밀번호만 필요하면 테스트 스텝의 비밀값으로 주세요.",
                "These may hold passwords. If a password is all you need, give it to the test step as a secret.",
              )}
            </p>
          </div>
        )}
        <Labelled label={t("읽기만", "To read")}>
          <Lines
            mono
            value={read.filter((f) => !asks.includes(f))}
            placeholder="~/work/shared-config"
            onSave={(v) => set("readable", [...read.filter((f) => asks.includes(f)), ...v])}
          />
        </Labelled>
        <Labelled label={t("읽고 쓰기", "To read and write")}>
          <Lines mono value={write} placeholder="~/.testcontainers" onSave={(v) => set("writable", v)} />
        </Labelled>
      </div>
    </details>
  );
}

function Edit({
  id,
  start,
  hosts,
  asks,
  fresh,
  onBack,
}: {
  id: string;
  start: Json;
  hosts: Hosts;
  /** Settings of build tools in the home folder that this repository may need. */
  asks: string[];
  fresh?: boolean;
  onBack?: () => void;
}) {
  const draft = `repository ${id}`;
  // Only what was changed, so that nothing saved elsewhere in the meantime is undone.
  const [edits, setEdits] = useKept<Json>(draft, {}),
    [name, setName] = useState(id),
    [busy, run] = useAction(),
    r: Json = { ...start, ...edits },
    set = (k: string, v: Json) => setEdits({ ...edits, [k]: v });
  const connection = useRef<(() => Promise<void>) | null>(null);
  const { data: runs } = useCore<RunRow[]>(fresh ? null : "runs.list", { repository: id, limit: 6 }),
    { data: pipes } = useCore<Json[]>("pipelines.list"),
    mine = pipes?.filter((p) => p.repository === id) ?? [],
    // Those of the repository itself come first, then the ones that work in any.
    ready = [...mine, ...(pipes ?? []).filter((p) => p.repository === "any")].find((p) => p.number);
  const others = [
    [
      "lint",
      t("린트", "Lint"),
      "npm run lint",
      t("적어 두면 하네스가 함께 돌립니다.", "Harnesses also run it if it is set."),
    ],
    [
      "build",
      t("빌드", "Build"),
      "npm run build",
      t("빌드가 깨지는지 확인할 때 씁니다.", "To see whether it still builds."),
    ],
    [
      "install",
      t("설치", "Install"),
      "npm ci",
      t("파이프라인에서 설치만 따로 부를 때 씁니다.", "For a pipeline that calls it on its own."),
    ],
  ] as const;
  const cmd = r.commands ?? {},
    setc = (k: string, v: string) => {
      const c = { ...cmd };
      if (v.trim()) c[k] = v;
      else delete c[k];
      set("commands", c);
    },
    changed = fresh || JSON.stringify(r) !== JSON.stringify(start);
  const save = () =>
    run(async () => {
      // One button for the whole page: what was typed into the card of the host goes along.
      await connection.current?.();
      await call("repositories.save", { id: name, repository: r });
      forget(draft);
      refresh();
      if (!fresh) {
        toast(
          t("저장했습니다. 파이프라인을 다시 배포하면 적용됩니다.", "Saved. Deploy its pipelines again to use this."),
        );
        return;
      }
      const list: Json[] = await call("pipelines.list"),
        any = list.find((p) => p.repository === "any" && p.number);
      keep("start repository", name);
      if (any) {
        toast(
          t("레포지토리를 더했습니다. 바로 업무를 시작할 수 있습니다.", "Added. You can start work in it right away."),
        );
        go("start", any.id);
        return;
      }
      const pid = `${name}-development`;
      if (!list.some((p) => p.id === pid))
        await call("pipelines.create", { id: pid, template: "development", repository: name });
      refresh();
      toast(
        t(
          "레포지토리를 더하고, 팀 표준으로 개발 파이프라인을 만들었습니다. 보고 배포하세요.",
          "Added, with a development pipeline on the team standard. Look at it, then deploy.",
        ),
      );
      go("pipelines", pid);
    });
  return (
    <div className="sheet">
      <div data-tauri-drag-region className="bar">
        <div className="grow">
          <h1>{r.name}</h1>
          <div className="sub mono cut">{r.path}</div>
        </div>
        {!fresh && ready && (
          <Button
            icon="plus"
            onClick={() => {
              keep("start repository", id);
              go("start", ready.id);
            }}
          >
            {t("새 업무", "New work")}
          </Button>
        )}
        {onBack && (
          <Button kind="ghost" onClick={onBack}>
            {t("다른 폴더", "Another folder")}
          </Button>
        )}
        <Button kind="pri" busy={busy} disabled={!changed} onClick={save}>
          {fresh ? t("더하기", "Add") : changed ? t("저장", "Save") : t("저장됨", "Saved")}
        </Button>
      </div>
      <div className="split">
        <div className="scroll grow" style={{ padding: "22px 24px 40px" }}>
          <div style={{ maxWidth: 660, display: "flex", flexDirection: "column", gap: 28 }}>
            <section className="sect">
              <h3>{t("기본", "Basics")}</h3>
              <div className="row wrap" style={{ gap: 12 }}>
                <div style={{ flex: "1 1 180px" }}>
                  <Labelled label={t("이름", "Name")}>
                    <input type="text" value={r.name} onChange={(e) => set("name", e.target.value)} />
                  </Labelled>
                </div>
                {fresh && (
                  <div style={{ flex: "1 1 180px" }}>
                    <Labelled label={t("파일 이름", "File name")}>
                      <input
                        type="text"
                        className="mono"
                        value={name}
                        onChange={(e) => setName(e.target.value.toLowerCase().replace(/[^a-z0-9_-]/g, "-"))}
                      />
                    </Labelled>
                  </div>
                )}
                <div style={{ flex: "1 1 140px" }}>
                  <Labelled label={t("기준 브랜치", "Base branch")}>
                    <input
                      type="text"
                      className="mono"
                      value={r.base ?? "main"}
                      onChange={(e) => set("base", e.target.value)}
                    />
                  </Labelled>
                </div>
              </div>
              <HostChoice hosts={hosts} value={r.host ?? ""} onChange={(v) => set("host", v)} unsaved={connection} />
            </section>
            <section className="sect">
              <h3>{t("테스트 명령", "Test command")}</h3>
              <input
                type="text"
                className="mono"
                aria-label={t("테스트", "Tests")}
                value={cmd.test ?? ""}
                placeholder="npm ci && npm test"
                onChange={(e) => setc("test", e.target.value)}
              />
              <p className="sub">
                {t(
                  "이것 하나만 있으면 됩니다. 에이전트가 만든 코드를 이 명령으로 확인합니다. 실행마다 새 복사본에서 돌기 때문에, 의존성 설치가 필요하면 앞에 함께 적으세요.",
                  "This is the only one you need. It checks what the agents have made. Every run starts from a fresh checkout, so put installing dependencies in front of it if needed.",
                )}
              </p>
              <details className="more">
                <summary>
                  <b>{t("다른 명령", "Other commands")}</b>
                  <span className="sub">
                    {others
                      .filter(([k]) => cmd[k])
                      .map(([, n]) => n)
                      .join(", ") || t("없어도 됩니다", "Optional")}
                  </span>
                </summary>
                <div className="col" style={{ gap: 10, paddingTop: 10 }}>
                  {others.map(([k, n, like, why]) => (
                    <Labelled key={k} label={n} help={why}>
                      <input
                        type="text"
                        className="mono"
                        value={cmd[k] ?? ""}
                        placeholder={like}
                        onChange={(e) => setc(k, e.target.value)}
                      />
                    </Labelled>
                  ))}
                </div>
              </details>
            </section>
            <section className="sect">
              <h3>{t("보호 경로", "Protected paths")}</h3>
              <Lines
                mono
                rows={4}
                value={r.protected ?? []}
                placeholder={"src/payment/**\nmigrations/**"}
                aria-label={t("보호 경로", "Protected paths")}
                onSave={(v) => set("protected", v)}
              />
              <p className="sub">
                {t(
                  "여기가 바뀌면 작은 변경이라도 모든 스텝을 거치고, 승인할 때 꼭 봐야 합니다. CI 설정과 에이전트 설정 파일은 늘 보호됩니다.",
                  "A change here always takes every step and has to be looked at before approval. CI and agent settings are always protected.",
                )}
              </p>
            </section>
            <section className="sect">
              <h3>{t("이 레포지토리의 규칙", "Rules of this repository")}</h3>
              <textarea
                rows={6}
                aria-label={t("규칙", "Rules")}
                value={r.instructions ?? ""}
                placeholder={t(
                  "예: 컨트롤러에는 업무 규칙을 두지 않습니다",
                  "For example: no business rules in controllers",
                )}
                onChange={(e) => set("instructions", e.target.value)}
              />
              <Labelled
                label={t("늘 읽을 문서", "Documents to always read")}
                help={t(
                  "CLAUDE.md와 AGENTS.md는 자동으로 읽습니다. 하위 폴더의 것은 그 폴더를 고칠 때 읽습니다. 그 밖에 늘 읽을 문서가 있으면 경로를 적으세요. 기준 브랜치에서 읽으므로 작업 중에 바꿔도 영향이 없습니다.",
                  "CLAUDE.md and AGENTS.md are read on their own, and those of a folder when something in it is changed. Add the paths of others here. They are read from the base branch, so a change in progress cannot rewrite them.",
                )}
              >
                <Lines
                  mono
                  value={(r.context ?? [])
                    .map((c: Json) => (typeof c === "string" ? c : (c.file ?? "")))
                    .filter(Boolean)}
                  placeholder="docs/architecture.md"
                  onSave={(v) =>
                    set(
                      "context",
                      v.map((f) => ({ file: f })),
                    )
                  }
                />
              </Labelled>
            </section>
            <Opened r={r} asks={asks} set={set} />
          </div>
        </div>
        {!fresh && (
          <aside
            className="scroll"
            style={{
              width: 290,
              flex: "none",
              borderLeft: "1px solid var(--line)",
              padding: 20,
              display: "flex",
              flexDirection: "column",
              gap: 22,
            }}
          >
            <section className="sect">
              <h3>{t("파이프라인", "Pipelines")}</h3>
              {mine.map((p) => (
                <button type="button" key={p.id} className="row" onClick={() => go("pipelines", p.id)}>
                  <span className="grow cut">{p.name}</span>
                  <span className={`chip ${p.number ? "" : "wait"}`}>
                    {p.number ? `v${p.number}` : t("초안", "Draft")}
                  </span>
                </button>
              ))}
              <Button
                small
                icon="plus"
                onClick={() => {
                  keep(NEW, id);
                  go("pipelines");
                }}
              >
                {t("더하기", "Add")}
              </Button>
            </section>
            <section className="sect">
              <h3>{t("최근 실행", "Recent runs")}</h3>
              {runs?.map((x) => (
                <button type="button" key={x.id} className="row" onClick={() => go("runs", x.id)}>
                  <span className="grow">
                    <span className="cut" style={{ display: "block" }}>
                      {x.title}
                    </span>
                    <span className="sub">{ago(x.created_at)}</span>
                  </span>
                  <span className={`chip ${statusKind(x.status)}`}>{statusWord(x.status)}</span>
                </button>
              ))}
              {!runs?.length && <p className="sub">{t("아직 없습니다.", "None yet.")}</p>}
            </section>
          </aside>
        )}
      </div>
    </div>
  );
}

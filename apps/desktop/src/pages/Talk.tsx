import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { call, go, keep, refresh, toast, useAction, useKept } from "../lib/core";
import { isTrouble } from "../lib/access";
import { modelWord } from "../lib/crew";
import type { Writing } from "../lib/agui";
import { useTalk } from "../lib/talk";
import { isOver, stepStatus, tellAboutCode } from "../lib/standing";
import type { Conversation, Json, Message, Part, RunView } from "../lib/types";
import { said } from "../lib/said";
import { clock, count, money, particle, span, t, with_ } from "../lib/words";
import { Icon, type IconName } from "../ui/icons";
import { Button, Loading, Logs, Markdown, Problem } from "../ui/parts";
import { Again, Need } from "./Dialogs";

export const Face = ({ who, size = 28 }: { who?: { name?: string; color?: string }; size?: number }) => (
  <span
    className="tile"
    style={{
      width: size,
      height: size,
      borderRadius: Math.round(size * 0.29),
      fontSize: size * 0.45,
      background: who?.color || "var(--blue)",
    }}
  >
    {who?.name?.[0] ?? "A"}
  </span>
);

/** What people tend to ask. It depends on what the agent did and how that went. */
function ideasFor(c: Conversation): string[] {
  if (c.approval)
    return [
      t("더 단순하게 할 수 있나요?", "Can this be simpler?"),
      t("가장 걱정되는 점은요?", "What worries you most?"),
      t("쉬운 말로 다시 설명해 주세요", "Say it again in plain words"),
    ];
  if (c.work?.status === "failed" || c.work?.status === "cancelled" || c.work?.status === "interrupted")
    return [
      t("왜 끝내지 못했나요?", "Why did it not work out?"),
      t("무엇을 바꾸면 될까요?", "What has to change?"),
      t("어디까지 했나요?", "How far did you get?"),
    ];
  return c.step.code
    ? [
        t("무엇을 왜 바꿨나요?", "What did you change, and why?"),
        t("어떻게 확인했나요?", "How did you check it?"),
        t("남은 위험이 있나요?", "Is any risk left?"),
      ]
    : [
        t("왜 이렇게 정했나요?", "Why did you decide this?"),
        t("다른 방법은 없었나요?", "Was there another way?"),
        t("놓친 것이 있을까요?", "Did you miss anything?"),
      ];
}

/** The conversation with one agent of a run: beside an open approval, or in the history of any run. */
export function Talk({
  view,
  step,
  agent,
  quote = "",
  clear,
  locked = false,
  place = "approval",
  wide = false,
  onCode,
}: {
  view: RunView;
  step: string;
  agent: string;
  quote?: string;
  clear?: () => void;
  locked?: boolean;
  /** Beside an open approval, or in a run. */
  place?: "approval" | "run";
  /** On the whole page instead of beside the map. */
  wide?: boolean;
  /** Shows the changed code. */
  onCode?: () => void;
}) {
  const run = view.run.id as number,
    { data, error, pending, writing } = useTalk(run, step, agent),
    [text, setText] = useKept(`message ${run} ${step} ${agent}`, ""),
    [busy, act] = useAction(),
    [again, setAgain] = useState<Message | null>(null);
  const list = useRef<HTMLDivElement>(null),
    box = useRef<HTMLTextAreaElement>(null),
    stick = useRef(true),
    sent = useRef(0),
    [away, setAway] = useState(false);
  // Follows the talk only when something was said, not when somebody unfolds a part of it to read.
  useLayoutEffect(() => {
    const l = list.current;
    if (l && stick.current) l.scrollTop = l.scrollHeight;
  }, [data?.messages.length, pending?.id, writing?.text, writing?.parts.length, wide]);
  useEffect(() => {
    if (quote) box.current?.focus();
  }, [quote]);
  useLayoutEffect(() => {
    const b = box.current;
    if (!b) return;
    b.style.height = "auto";
    b.style.height = `${Math.min(b.scrollHeight, 190)}px`;
  }, [text, !data]);
  if (!data)
    return (
      <section className="talk" aria-label={t("에이전트와 대화", "Talk with the agent")}>
        {error ? <Problem text={error} /> : <Loading />}
      </section>
    );
  const model = modelWord(data.reach.model) + (data.reach.runner === "demo" ? t(", 시연", ", demo") : ""),
    busyRun = view.agent_runs.filter((a) => a.step === step && a.agent === agent && a.status === "running").pop(),
    versions = view.artifacts.filter((a) => a.step === step && !a.stale).map((a) => a.data.files ?? []),
    files = [...new Map(versions.flat().map((f) => [f.path, f])).values()];
  const off = locked || !!data.silent,
    free = !pending && !busy && !off;
  const send = (body: string, about?: string | null) => {
    if (!body.trim() || !free) return;
    stick.current = true;
    sent.current = Date.now();
    box.current?.focus();
    void act(async () => {
      await call("talk.send", { run, step, agent, text: body, quote: about || undefined });
      refresh("talk.");
      if (body === text) setText("");
      clear?.();
    });
  };
  const messages = data.messages,
    last = messages[messages.length - 1],
    asked = new Set(messages.filter((m) => m.role === "person").map((m) => m.body)),
    ideas = ideasFor(data).filter((x) => !asked.has(x));
  const showIdeas =
    free &&
    !text &&
    ideas.length > 0 &&
    (!last || (place !== "approval" && last.status !== "failed" && !last.proposal));
  return (
    <section
      className={`talk ${wide ? "wide" : ""}`}
      aria-label={t(`${with_(data.agent.name, "과", "와")} 대화`, `Talk with ${data.agent.name}`)}
    >
      {place === "approval" && (
        <header data-tauri-drag-region>
          <Face who={data.agent} size={26} />
          <div className="grow" style={{ minWidth: 0 }}>
            <b className="cut">{data.agent.name}</b>
            <span className="sub cut">{model}</span>
          </div>
        </header>
      )}
      <div
        ref={list}
        className="grow scroll"
        role="log"
        aria-busy={!!pending}
        onScroll={(e) => {
          const l = e.currentTarget;
          stick.current = l.scrollHeight - l.scrollTop - l.clientHeight < 40;
          if (away === stick.current) setAway(!stick.current);
        }}
      >
        <div className="said">
          {place === "run" && <Work c={data} model={model} />}
          {busyRun && (
            <div style={{ height: 230, display: "flex" }}>
              <Logs key={busyRun.step_run_id} step={busyRun.step_run_id} live />
            </div>
          )}
          {place === "approval" && !messages.length && (
            <p style={{ color: "var(--ink2)" }}>
              {t(
                "마음에 안 드는 곳이나 궁금한 것을 말해 주세요. 문서에서 문장을 끌어 고르면 그 부분을 집어 말할 수 있습니다.",
                "Say what you would change, or ask anything. Select a sentence in the document to talk about that part.",
              )}
            </p>
          )}
          {messages.map((m, i) =>
            m.role === "person" ? (
              <div key={m.id} className="me">
                {m.quote && <q>{m.quote}</q>}
                {m.body}
              </div>
            ) : (
              <Answer
                key={m.id}
                m={m}
                writing={m === pending ? writing : undefined}
                c={data}
                busy={busy}
                locked={off}
                onRetry={() => send(messages[i - 1]?.body ?? "", messages[i - 1]?.quote)}
                last={i === messages.length - 1}
                onAgain={() => setAgain(m)}
                over={view.pipeline.steps.some((s) => view.outside.includes(s.id) && isOver(stepStatus(view, s)))}
                done={() => box.current?.focus()}
                act={act}
              />
            ),
          )}
        </div>
      </div>
      <div className="ask">
        {away && (
          <button
            type="button"
            className="bottom"
            aria-label={t("맨 아래로", "Jump to the latest")}
            onClick={() => {
              const l = list.current!;
              l.scrollTo({ top: l.scrollHeight, behavior: "smooth" });
            }}
          >
            <Icon name="down" size={16} width={2} />
          </button>
        )}
        {showIdeas && (
          <div className="row wrap" style={{ gap: 6 }}>
            {ideas.map((x) => (
              <button type="button" key={x} className="idea" onClick={() => send(x)}>
                {x}
              </button>
            ))}
          </div>
        )}
        {quote && (
          <div className="note row" style={{ padding: "7px 10px" }}>
            <span className="grow cut">“{quote}”</span>
            <Button small kind="ghost" icon="x" name={t("인용 빼기", "Remove the quote")} onClick={clear} />
          </div>
        )}
        {place === "run" && data.step.code && files.length > 0 && (
          <button type="button" className="changed" onClick={onCode}>
            <Icon name="diff" size={14} />
            <span className="grow">
              {t(
                `이 스텝에서 파일 ${files.length}개 바뀜`,
                `${files.length} file${files.length > 1 ? "s" : ""} changed in this step`,
              )}
            </span>
            {/* Counted once per try, so they only add up when there was one. */}
            {versions.length === 1 && (
              <>
                <b className="plus">+{files.reduce((n, f) => n + (f.added ?? 0), 0)}</b>
                <b className="minus">−{files.reduce((n, f) => n + (f.removed ?? 0), 0)}</b>
              </>
            )}
          </button>
        )}
        <div className="box" onClick={() => box.current?.focus()}>
          <textarea
            ref={box}
            rows={1}
            value={text}
            disabled={off}
            aria-label={t("에이전트에게 말하기", "Message to the agent")}
            title={t("Enter로 보내고 Shift+Enter로 줄을 바꿉니다", "Enter sends, Shift+Enter starts a new line")}
            placeholder={
              data.silent === "working"
                ? t("지금 일하는 중입니다. 끝나면 말할 수 있습니다", "It is working. You can talk when it is done")
                : data.silent
                  ? t("아직 이 실행에서 일하지 않았습니다", "It has not worked on this run yet")
                  : data.approval
                    ? t("고쳤으면 하는 점을 말해 주세요", "Say what you would change")
                    : t("이 실행에 대해 무엇이든 물어보세요", "Ask anything about this run")
            }
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              // Enter also finishes a Korean syllable. That one must not send.
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && e.keyCode !== 229) {
                e.preventDefault();
                send(text, quote);
              }
            }}
          />
          {pending ? (
            <button
              type="button"
              className="round"
              aria-label={t("답 멈추기", "Stop the answer")}
              title={t("답 멈추기", "Stop the answer")}
              onClick={() => {
                // The second half of a double click on "Send" lands here.
                if (Date.now() - sent.current > 600) void act(() => call("talk.stop", { id: pending.id }));
                else box.current?.focus();
              }}
            >
              <i />
            </button>
          ) : (
            <button
              type="button"
              className="round"
              aria-label={t("보내기", "Send")}
              title={t("보내기", "Send")}
              disabled={!text.trim() || !free}
              onClick={() => send(text, quote)}
            >
              <Icon name="send" size={16} width={2.25} />
            </button>
          )}
        </div>
        <span className="sub" style={{ textAlign: "center" }}>
          {data.approval
            ? t("대화로는 승인되지 않습니다", "Talking never approves anything")
            : t("대화만으로는 아무것도 바뀌지 않습니다", "Talking alone changes nothing")}
        </span>
      </div>
      {again && (
        <Again
          view={view}
          from={step}
          start={taskOf(again)}
          busy={busy}
          onClose={() => setAgain(null)}
          onDone={async (from, note, how) => {
            await act(async () => {
              tellAboutCode(await call("runs.restart", { id: run, step: from, note, how, message: again.id }));
              refresh("runs.", "talk.", "waits.", "overview");
              go("runs", run);
              // Not after a failure, or what was written would be lost.
              setAgain(null);
            });
          }}
        />
      )}
    </section>
  );
}

/** What the agent handed in, as the beginning of the conversation. */
function Work({ c, model }: { c: Conversation; model: string }) {
  const w = c.work;
  return (
    <div className="card work">
      <span className="row">
        <Face who={c.agent} size={24} />
        <b>{c.agent.name}</b>
        <span className="sub cut">{model}</span>
      </span>
      {w ? (
        <Did w={w} />
      ) : (
        <span className="sub">{t("이 실행에서 아직 일하지 않았습니다.", "It has not worked on this run yet.")}</span>
      )}
    </div>
  );
}
function Did({ w }: { w: NonNullable<Conversation["work"]> }) {
  return (
    <>
      <span className="sub">
        {clock(w.started_at)}
        {w.ended_at && `, ${span(w.started_at, w.ended_at)}`}
        {w.status === "failed" && t(", 끝내지 못함", ", not finished")}
        {w.status === "cancelled" && t(", 중단됨", ", stopped")}
      </span>
      {w.status === "running" && (
        <span className="row">
          <span className="spin" style={{ width: 12, height: 12, color: "var(--blue-ink)" }} />
          {t("일하는 중입니다", "It is working")}
        </span>
      )}
      {w.title && <b>{w.title}</b>}
      {w.conclusion && <Markdown text={w.conclusion} />}
      {w.error && (
        <p style={{ color: "var(--red-ink)", whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
          {said(w.error.length > 600 ? `${w.error.slice(0, 600)}…` : w.error)}
        </p>
      )}
    </>
  );
}

function Answer({
  m,
  writing,
  c,
  busy,
  locked,
  last,
  onRetry,
  onAgain,
  over,
  done: after,
  act,
}: {
  m: Message;
  writing?: Writing;
  c: Conversation;
  busy: boolean;
  locked: boolean;
  last: boolean;
  /** Something of this run is already out in the world, such as a merged change. */
  over: boolean;
  /** The buttons of a card go away once pressed, so the keyboard goes back to the message. */
  done: () => void;
  onRetry: () => void;
  onAgain: () => void;
  act: ReturnType<typeof useAction>[1];
}) {
  const parts = writing?.parts ?? m.parts ?? [],
    trouble = parts.find((p) => p.kind === "trouble")?.code,
    done = parts.filter((p) => p.kind !== "trouble"),
    body = writing ? writing.text : m.body;
  return (
    <div className="you">
      {done.length > 0 && <Steps parts={done} live={!!writing && !body} />}
      {writing && !body && !done.length && (
        <span className="row sub">
          <i className="pulse" />
          {t("생각하는 중", "Thinking")}
        </span>
      )}
      {m.status === "failed" ? (
        isTrouble(trouble) ? (
          <div className="card" style={{ padding: "14px 16px", display: "flex", flexDirection: "column", gap: 12 }}>
            <Need
              p={{ ...c.reach, need: trouble, message: body }}
              busy={busy}
              onRetry={onRetry}
              retry={t("다시 묻기", "Ask again")}
            />
          </div>
        ) : (
          <div className="note bad">
            {trouble === "timeout"
              ? t("시간 안에 답하지 못했습니다.", "It did not answer in time.")
              : t("답하지 못했습니다: ", "It could not answer: ") + body}
          </div>
        )
      ) : (
        body && (
          <div className={writing ? "writing" : undefined}>
            <Markdown text={body} />
          </div>
        )
      )}
      {m.status === "stopped" && <span className="sub">{t("여기서 멈췄습니다", "Stopped here")}</span>}
      {m.proposal && (
        <Offer m={m} c={c} busy={busy} locked={locked} over={over} done={after} onAgain={onAgain} act={act} />
      )}
      {!writing && (
        <footer>
          {body && m.status !== "failed" && (
            <button
              type="button"
              aria-label={t("답 복사", "Copy the answer")}
              title={t("답 복사", "Copy the answer")}
              onClick={() =>
                void act(async () => {
                  await navigator.clipboard.writeText(body);
                  toast(t("복사했습니다", "Copied"));
                })
              }
            >
              <Icon name="copy" size={14} />
            </button>
          )}
          {last && (m.status === "stopped" || (m.status === "failed" && !isTrouble(trouble))) && (
            <button type="button" className="row" style={{ gap: 5 }} disabled={busy || locked} onClick={onRetry}>
              <Icon name="redo" size={14} />
              {t("다시 묻기", "Ask again")}
            </button>
          )}
          <span className="sub">
            {[
              m.ended_at && span(m.created_at, m.ended_at),
              m.tokens ? t(`토큰 ${count(m.tokens)}`, `${count(m.tokens)} tokens`) : "",
              m.cost_usd ? money(m.cost_usd) : "",
            ]
              .filter(Boolean)
              .join(", ")}
          </span>
        </footer>
      )}
    </div>
  );
}

/** What the agent read and did before it answered. Open while it works, folded once the answer is there. */
function Steps({ parts, live }: { parts: Part[]; live: boolean }) {
  const [open, setOpen] = useState<boolean | null>(null),
    tools = parts.filter((p) => p.kind === "tool").length,
    shown = open ?? live;
  return (
    <div className="did">
      <button type="button" className="row sub" aria-expanded={shown} onClick={() => setOpen(!shown)}>
        {live ? <i className="pulse" /> : <Icon name={shown ? "down" : "right"} size={13} width={2.25} />}
        {live
          ? t("찾아보는 중", "Looking into it")
          : tools
            ? t(`도구를 ${tools}번 쓰고 답함`, `Used ${tools} tool${tools > 1 ? "s" : ""}`)
            : t("답하기까지의 생각", "What it thought first")}
      </button>
      {shown && (
        <ol>
          {parts.map((p, i) => (
            <One key={p.id ?? i} p={p} live={live && i === parts.length - 1} />
          ))}
        </ol>
      )}
    </div>
  );
}
function One({ p, live }: { p: Part; live: boolean }) {
  if (p.kind !== "tool") return <li className={p.kind}>{p.text}</li>;
  const word = p.text ?? "",
    lines = p.result ? p.result.trimEnd().split("\n").length : 0,
    icon: IconName = word.startsWith("$") ? "code" : /^(Grep|Glob|WebSearch)\b/.test(word) ? "search" : "file";
  const head = (
    <>
      <Icon name={icon} size={14} />
      <span className="mono cut grow">{word}</span>
      {!!p.result && <small>{t(`${lines}줄`, `${lines} line${lines > 1 ? "s" : ""}`)}</small>}
      {p.ok === false ? (
        <span style={{ color: "var(--red-ink)", display: "flex" }} title={t("실패", "Failed")}>
          <Icon name="x" size={14} width={2.25} />
        </span>
      ) : p.ok ? (
        <span style={{ color: "var(--green-ink)", display: "flex" }}>
          <Icon name="check" size={14} width={2.25} />
        </span>
      ) : (
        // Not every tool says how it went. No sign is better than a wrong one.
        live && <span className="spin" style={{ width: 11, height: 11 }} />
      )}
    </>
  );
  return (
    <li className="tool">
      {p.result ? (
        <details>
          <summary className="row">{head}</summary>
          <pre className="mono scroll">{p.result}</pre>
        </details>
      ) : (
        <span className="row">{head}</span>
      )}
    </li>
  );
}

/** What an agent offers, as words that can be handed to whoever carries it out. */
const taskOf = (m: Message): string =>
  m.proposal?.task ??
  (m.proposal?.edits ?? [])
    .map((e: Json) =>
      e.replace.trim()
        ? t(
            `“${e.find.trim()}”${particle(e.find.trim(), "을", "를")} “${e.replace.trim()}”${particle(e.replace.trim(), "으로", "로")} 바꿔 주세요.`,
            `Change “${e.find.trim()}” to “${e.replace.trim()}”.`,
          )
        : t(`“${e.find.trim()}”${particle(e.find.trim(), "을", "를")} 빼 주세요.`, `Take out “${e.find.trim()}”.`),
    )
    .join("\n");

/** A change that an agent offers. It is carried out by a button and never by talking. */
function Offer({
  m,
  c,
  busy,
  locked,
  over,
  done,
  onAgain,
  act,
}: {
  m: Message;
  c: Conversation;
  busy: boolean;
  locked: boolean;
  over: boolean;
  done: () => void;
  onAgain: () => void;
  act: ReturnType<typeof useAction>[1];
}) {
  const apply = () =>
    act(async () => {
      await call("talk.apply", { id: m.id });
      toast(
        t(
          "적용했습니다. 검사를 다시 통과하면 승인할 수 있습니다.",
          "Applied. You can approve once the checks have passed again.",
        ),
      );
      refresh("runs.", "talk.", "waits.", "overview");
      done();
    });
  const leave = () =>
    act(async () => {
      await call("talk.dismiss", { id: m.id });
      refresh("talk.", "runs.");
      done();
    });
  const fresh = () => {
    keep(
      "start request",
      `${taskOf(m)}\n\n${t(`(실행 ${c.run.id} "${c.run.title}"에서 이어짐)`, `(Follows run ${c.run.id}, "${c.run.title}")`)}`,
    );
    go("start", c.run.pipeline);
  };
  const redo = (
    <Button key="redo" small kind={over ? undefined : "pri"} busy={busy} disabled={locked} onClick={onAgain}>
      {t("이 스텝에서 고치기", "Change it in this step")}
    </Button>
  );
  const next = (
    <Button key="new" small kind={over ? "pri" : undefined} onClick={fresh}>
      {t("새 업무로 시작", "Start as new work")}
    </Button>
  );
  return (
    <div className="offer" role="group" aria-label={t("제안하는 변경", "A change it offers")}>
      <b>{t("제안하는 변경", "A change it offers")}</b>
      {m.proposal.edits?.map((e: Json, i: number) => (
        <div key={i}>
          <div className="del">- {e.find.trim()}</div>
          {e.replace.trim() && <div className="add">+ {e.replace.trim()}</div>}
        </div>
      ))}
      {m.proposal.task && (
        <div className="task">
          <Markdown text={m.proposal.task} />
        </div>
      )}
      <footer>
        {m.status === "ready" ? (
          <>
            {c.approval ? (
              <Button small kind="pri" busy={busy} disabled={locked} onClick={apply}>
                {t("이대로 고치기", "Make this change")}
              </Button>
            ) : over ? (
              [next, redo]
            ) : (
              [redo, next]
            )}
            <Button small kind="ghost" onClick={leave}>
              {t("적용 안 함", "Dismiss")}
            </Button>
          </>
        ) : (
          <span className="sub row">
            {m.status === "applied" ? (
              <>
                <Icon name="check" size={14} width={2.25} />
                {t("적용함", "Applied")}
              </>
            ) : (
              t("적용하지 않음", "Not applied")
            )}
          </span>
        )}
      </footer>
    </div>
  );
}

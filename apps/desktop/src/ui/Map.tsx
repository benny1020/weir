import { memo, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useStarts } from "../lib/crew";
import { type Crew, type Kind, type Lane, type Layout, layout, type Node } from "../lib/map";
import type { Step, Trigger } from "../lib/types";
import type { Mark } from "../lib/standing";
import { span, t, with_ } from "../lib/words";
import { useTick } from "../lib/core";
import { Icon, type IconName } from "./icons";
import { Button, ProviderMark } from "./parts";

export const KIND_ICON: Record<Kind, IconName> = {
  agent: "bot",
  code: "code",
  gate: "hand",
  ask: "msg",
  wait: "clock",
};
export const KIND_COLOR: Record<Kind, string> = {
  agent: "#5b4be0",
  code: "#107569",
  gate: "#dc6803",
  ask: "#026aa2",
  wait: "#475467",
};
export const laneWord = (l: Lane) =>
  ({ human: t("사람", "People"), agent: t("에이전트", "Agents"), auto: t("자동", "Automatic") })[l];
export function noteOf(s: Step): string {
  switch (s.use) {
    case "core/approval":
      return s.seats === "risk"
        ? t("위험한 변경만 승인", "Only risky changes")
        : s.seats === 0
          ? t("승인 없이 지나감", "Passes on its own")
          : t("산출물을 보고 승인", "Looks at it and approves");
    case "core/command":
      return String(s.with?.run ?? "").replace(/\$\{\{\s*repository\.commands\.(\w+)\s*\}\}/, (_, k) =>
        t(`레포지토리의 ${k} 명령`, `The repository's ${k} command`),
      );
    case "core/http":
      return `${s.with?.method ?? "GET"} ${s.with?.url ?? ""}`;
    case "core/ask":
      return String(s.with?.question ?? "");
    case "core/wait":
      return String(s.with?.for ?? "");
    case "core/agent":
      return (s.agents?.length ?? 0) > 1
        ? s.run === "sequence"
          ? t("차례로", "One by one")
          : t("동시에", "At once")
        : "";
    default:
      return s.use.startsWith("host/") ? t("코드 저장소", "Code host") : s.use.split("@")[0];
  }
}
export const makeLayout = (
  steps: Step[],
  triggers: Trigger[],
  crew: (use: string) => Crew,
  starts: (use: string) => string,
  fold?: number,
  run?: boolean,
): Layout =>
  layout(
    steps,
    triggers,
    crew,
    {
      note: noteOf,
      start: (x) => starts(x.use),
      back: (s) =>
        t(`실패하면 되돌아감, ${s.on_fail?.max ?? 2}번까지`, `Back on failure, up to ${s.on_fail?.max ?? 2}×`),
      review: () => t("의견을 반영하면 다시 검사", "Checked again after a change"),
      away: (to) => t(`${to.name || to.id}부터 다시`, `Back to ${to.name || to.id}`),
    },
    fold,
    run,
  );

export interface MapProps {
  steps: Step[];
  triggers: Trigger[];
  crew: (use: string) => Crew;
  selected?: string;
  /** The agent of the selected step that is looked at. */
  picked?: string;
  /** Kept in sight when the map of a run is larger than its window. */
  focus?: string;
  onSelect?: (id: string, agent?: string) => void;
  status?: Record<string, string>;
  /** What a run adds to a step and its agents. With it the agents can be pressed on their own. */
  marks?: Record<string, Mark>;
  onAdd?: (after: string | null, at: { x: number; y: number }) => void;
  adding?: string | null;
  tools?: ReactNode;
  children?: (place: (x: number, y: number) => { left: number; top: number }) => ReactNode;
  still?: boolean;
}

/** The same picture in the editor, in a run and in a template. */
export function PipelineMap({
  steps,
  triggers,
  crew,
  selected,
  picked,
  focus,
  onSelect,
  status,
  marks,
  onAdd,
  adding,
  tools,
  children,
  still,
}: MapProps) {
  const run = !!marks,
    starts = useStarts(),
    box = useRef<HTMLDivElement>(null),
    [size, setSize] = useState({ w: 0, h: 0 }),
    [whole, setWhole] = useState(false);
  // The names have to stay readable. What does not fit then follows the step that is looked at.
  const least = still ? 0.25 : whole ? 0.3 : run ? 0.9 : 0.85;
  // Of all the ways to fold it, take the one that can be drawn largest in this window.
  const l = useMemo(() => {
    if (still) steps = steps.map((s) => ({ ...s, group: undefined }));
    let best = makeLayout(steps, triggers, crew, starts, still ? 12 : undefined, run);
    if (!size.w) return best;
    const scale = (x: Layout) => Math.min(1, (size.w - 20) / x.width, (size.h - (still ? 10 : 60)) / x.height);
    const all = [
      best,
      ...(still ? [7, 5, 4] : [5, 4, 3, 2]).map((n) => makeLayout(steps, triggers, crew, starts, n, run)),
    ];
    for (const x of all) if (scale(x) > scale(best) * 1.04) best = x;
    if (scale(best) >= least) return best;
    // Not all of it can be seen at once. Then it should at least be no wider than the window.
    const fits = all.filter((x) => x.width * least <= size.w - 12);
    return fits.length
      ? fits.reduce((a, b) => (b.height < a.height ? b : a))
      : all.reduce((a, b) => (b.width < a.width ? b : a));
  }, [steps, triggers, crew, starts, size, still, run, least]);
  const world = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ x: 12, y: 8, k: 1 }),
    [glide, setGlide] = useState(false);
  const v = useRef(view);
  v.current = view;
  const touched = useRef(false);
  const [reached, setReached] = useState<string>();
  useEffect(() => setReached(undefined), [focus, selected]);
  const eye = still || whole ? undefined : l.nodes.find((n) => n.id === (reached ?? focus ?? selected));
  const fit = useCallback(() => {
    const b = box.current;
    if (!b || !b.clientWidth) return;
    const w = b.clientWidth,
      h = b.clientHeight - (still ? 10 : 60),
      wide = (w - 20) / l.width,
      // A little smaller is better than an edge that is cut off.
      k = Math.min(1, Math.max(Math.min(least, Math.max(wide, least * 0.8)), Math.min(wide, h / l.height)));
    // In the middle when it fits, and otherwise as far as it takes to have this step in sight.
    const along = (size: number, room: number, from: number, long: number, now: number, first: number) => {
      if (size * k <= room) return first;
      const [low, high] = [room - size * k - 8, 8],
        inside = now >= low && now <= high;
      // With nothing to follow it stays where it is, so that no step moves away from under the pointer.
      if (!long) return inside ? now : high;
      const clear = now + from * k > 16 && now + (from + long) * k < room - 16;
      return inside && clear ? now : Math.min(high, Math.max(low, room / 2 - (from + long / 2) * k));
    };
    const same = Math.abs(v.current.k - k) < 0.001;
    setView({
      k,
      x: along(l.width, w, eye?.x ?? 0, eye?.w ?? 0, same ? v.current.x : 1e9, Math.max(6, (w - l.width * k) / 2)),
      y: along(l.height, h, eye?.y ?? 0, eye?.h ?? 0, same ? v.current.y : 1e9, Math.max(5, (h - l.height * k) / 2.4)),
    });
    setGlide(same);
  }, [l.width, l.height, still, least, eye?.x, eye?.y, eye?.w, eye?.h]);
  useLayoutEffect(() => {
    if (!touched.current) fit();
  }, [fit]);
  useEffect(() => {
    const b = box.current!;
    const o = new ResizeObserver(() => {
      if (!touched.current)
        setSize((s) =>
          Math.abs(s.w - b.clientWidth) + Math.abs(s.h - b.clientHeight) > 8
            ? { w: b.clientWidth, h: b.clientHeight }
            : s,
        );
    });
    o.observe(b);
    return () => o.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (box.current) setSize({ w: box.current.clientWidth, h: box.current.clientHeight });
  }, []);
  const zoom = (by: number, cx?: number, cy?: number) => {
    touched.current = true;
    setGlide(false);
    const b = box.current!,
      { x, y, k } = v.current,
      n = Math.min(1.6, Math.max(0.3, k * by)),
      px = cx ?? b.clientWidth / 2,
      py = cy ?? b.clientHeight / 2;
    setView({ k: n, x: px - ((px - x) / k) * n, y: py - ((py - y) / k) * n });
  };
  useEffect(() => {
    const b = box.current!;
    if (still) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      touched.current = true;
      setGlide(false);
      if (e.ctrlKey || e.metaKey) {
        const r = b.getBoundingClientRect();
        zoom(Math.exp(-e.deltaY * 0.01), e.clientX - r.left, e.clientY - r.top);
      } else setView((s) => ({ ...s, x: s.x - e.deltaX, y: s.y - e.deltaY }));
    };
    b.addEventListener("wheel", wheel, { passive: false });
    return () => b.removeEventListener("wheel", wheel);
  }, [still]);
  const drag = (e: React.PointerEvent) => {
    if (still || e.button !== 0 || (e.target as HTMLElement).closest("button, .pop, .map-tools")) return;
    const b = box.current!,
      from = { x: e.clientX - v.current.x, y: e.clientY - v.current.y };
    b.setPointerCapture(e.pointerId);
    b.classList.add("drag-on");
    touched.current = true;
    setGlide(false);
    const move = (m: PointerEvent) => setView((s) => ({ ...s, x: m.clientX - from.x, y: m.clientY - from.y }));
    const up = () => {
      b.classList.remove("drag-on");
      b.removeEventListener("pointermove", move);
    };
    b.addEventListener("pointermove", move);
    b.addEventListener("pointerup", up, { once: true });
    b.addEventListener("pointercancel", up, { once: true });
  };
  const lanes = useMemo(() => {
    const n = { human: 0, agent: 0, auto: 0 };
    l.nodes.forEach((x) => n[x.lane]++);
    return n;
  }, [l]);
  return (
    <div
      ref={box}
      className="map"
      onPointerDown={drag}
      onFocus={(e) => {
        // Somebody walks through the steps with the keyboard: the map moves along.
        const id = (e.target as HTMLElement).closest<HTMLElement>("[data-step]")?.dataset.step;
        if (id && e.target.matches(":focus-visible")) {
          touched.current = false;
          setReached(id);
        }
      }}
    >
      <div
        ref={world}
        className={`world ${glide ? "glide" : ""}`}
        style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.k})`, width: l.width, height: l.height }}
      >
        <Scene l={l} selected={selected} picked={picked} onSelect={onSelect} status={status} marks={marks} />
        {onAdd &&
          l.nodes.map((n) => {
            const e = l.edges.find((x) => !x.back && x.from === n.id);
            const x = e ? e.px : n.x + n.w + 16,
              y = e ? e.py : n.y + 22;
            return (
              <button
                type="button"
                key={n.id}
                className="plus"
                style={{ left: x, top: y }}
                aria-expanded={adding === n.id}
                aria-label={t(`${n.name} 다음에 넣기`, `Add after ${n.name}`)}
                onClick={() => onAdd(n.id, { x, y })}
              >
                <Icon name="plus" size={11} width={3} />
              </button>
            );
          })}
        {onAdd && !l.nodes.length && (
          <button
            type="button"
            className="plus"
            style={{ left: 270, top: 57 }}
            aria-label={t("첫 스텝 넣기", "Add the first step")}
            onClick={() => onAdd(null, { x: 270, y: 57 })}
          >
            <Icon name="plus" size={11} width={3} />
          </button>
        )}
      </div>
      {children?.((x, y) => ({
        left: Math.max(8, Math.min(x * view.k + view.x + 14, (box.current?.clientWidth ?? 900) - 280)),
        top: Math.max(8, Math.min(y * view.k + view.y + 14, (box.current?.clientHeight ?? 700) - 392)),
      }))}
      {!still && size.h > 0 && (
        <div className="beyond">
          {(["up", "down"] as const).map((way) => {
            const out = l.nodes.filter((n) =>
              way === "up" ? (n.y + n.h) * view.k + view.y < 12 : n.y * view.k + view.y > size.h - 60,
            );
            // The nearest one is brought into the middle, and with it those around it.
            const next = way === "up" ? out.at(-1) : out[0];
            return (
              next && (
                <button
                  type="button"
                  key={way}
                  className={way}
                  onClick={() => {
                    touched.current = false;
                    setGlide(true);
                    setReached(next.id);
                  }}
                >
                  <Icon name="down" size={13} width={2.25} />
                  {way === "up"
                    ? t(`위에 스텝 ${out.length}개`, `${out.length} more above`)
                    : t(`아래에 스텝 ${out.length}개`, `${out.length} more below`)}
                </button>
              )
            );
          })}
        </div>
      )}
      {!still && (
        <div className="map-tools left">
          <Button small kind="ghost" icon="minus" name={t("작게", "Smaller")} onClick={() => zoom(1 / 1.15)} />
          <span style={{ minWidth: 40, textAlign: "center" }}>{Math.round(view.k * 100)}%</span>
          <Button small kind="ghost" icon="plus" name={t("크게", "Larger")} onClick={() => zoom(1.15)} />
          <Button
            small
            kind="ghost"
            icon="fit"
            name={whole ? t("읽기 좋은 크기로", "Readable size") : t("전체 보기", "Show all of it")}
            onClick={() => {
              touched.current = false;
              const b = box.current!;
              setSize({ w: b.clientWidth, h: b.clientHeight });
              // Once more brings back the readable size.
              setWhole(!whole);
              fit();
            }}
          />
        </div>
      )}
      {!still && (
        <div className="map-tools right">
          {tools ??
            (["human", "agent", "auto"] as Lane[]).map(
              (k) =>
                lanes[k] > 0 && (
                  <span className="key" key={k}>
                    <i style={{ background: `var(--${k === "auto" ? "auto" : k})` }} />
                    {laneWord(k)} <b>{lanes[k]}</b>
                  </span>
                ),
            )}
          {!tools && <span />}
        </div>
      )}
    </div>
  );
}

const Scene = memo(function Scene({
  l,
  selected,
  picked,
  onSelect,
  status,
  marks,
}: {
  l: Layout;
  selected?: string;
  picked?: string;
  onSelect?: MapProps["onSelect"];
  status?: Record<string, string>;
  marks?: Record<string, Mark>;
}) {
  const wire = (e: Layout["edges"][number]) => {
    if (e.back) return "wire back";
    if (!status) return "wire";
    const from = e.from ? status[e.from] : "done",
      to = status[e.to];
    if (to === "running" || to === "sleeping") return "wire now";
    return ["done", "open", "skipped"].includes(from) && to && to !== "later" ? "wire past" : "wire";
  };
  return (
    <>
      {l.bands.flatMap((b) =>
        b.lanes.map((x) => (
          <div
            key={`${b.y}${x.lane}`}
            className={`lane ${x.lane}`}
            style={{ top: x.y, height: x.h, width: l.width - 24 }}
          >
            <span>{laneWord(x.lane)}</span>
          </div>
        )),
      )}
      {l.bands.map(
        (b) =>
          b.name && (
            <h3 key={b.y} className="band" style={{ top: b.y }}>
              {b.name}
            </h3>
          ),
      )}
      <svg
        aria-hidden
        width={l.width}
        height={l.height}
        style={{ position: "absolute", left: 0, top: 0, overflow: "visible" }}
      >
        <defs>
          <Arrow id="a" c="var(--wire)" />
          <Arrow id="b" c="var(--human)" />
          <Arrow id="g" c="var(--go)" />
        </defs>
        {l.edges.map((e, i) => {
          const c = wire(e);
          return <path key={i} d={e.d} className={c} markerEnd={`url(#${e.back ? "b" : c === "wire" ? "a" : "g"})`} />;
        })}
      </svg>
      {l.starts.map((s) => (
        <div key={s.id} className="start" style={{ left: s.x, top: s.y, width: s.w, height: s.h }}>
          <i>
            <Icon name="play" size={12} width={2.25} />
          </i>
          <span className="cut">{s.name}</span>
        </div>
      ))}
      {l.nodes.map((n) => (
        <NodeBox
          key={n.id}
          n={n}
          on={selected === n.id}
          status={status ? (status[n.id] ?? "later") : ""}
          picked={selected === n.id ? picked : undefined}
          mark={marks?.[n.id]}
          onSelect={onSelect}
        />
      ))}
      {l.edges.map(
        (e, i) =>
          e.label && (
            <span key={i} className="wire-name" style={{ left: e.lx, top: e.ly }}>
              {e.label}
            </span>
          ),
      )}
    </>
  );
});
const Arrow = ({ id, c }: { id: string; c: string }) => (
  <marker
    id={id}
    viewBox="0 0 10 10"
    refX="8.5"
    refY="5"
    markerWidth="7"
    markerHeight="7"
    markerUnits="userSpaceOnUse"
    orient="auto-start-reverse"
  >
    <path d="M0 0.5L9 5L0 9.5z" fill={c} />
  </marker>
);

const statusIcon: Record<string, ReactNode> = {
  done: <Icon name="check" size={12} width={3} />,
  running: <span className="spin" />,
  sleeping: <Icon name="clock" size={13} width={2.25} />,
  open: <Icon name="alert" size={12} width={2.25} />,
  waiting: <Icon name="hand" size={12} width={2.25} />,
  failed: <Icon name="x" size={12} width={3} />,
  unclear: <Icon name="alert" size={12} width={2.25} />,
  stopped: <Icon name="stop" size={11} width={3} />,
};
/** Seconds that go on by themselves, so that the rest of the map does not have to be drawn again. */
function Since({ from }: { from: string }) {
  useTick(1000);
  return span(from);
}
const NodeBox = memo(function NodeBox({
  n,
  on,
  status,
  picked,
  mark,
  onSelect,
}: {
  n: Node;
  on: boolean;
  status: string;
  picked?: string;
  mark?: Mark;
  onSelect?: MapProps["onSelect"];
}) {
  const word =
      {
        done: t("끝남", "done"),
        open: t("다시 검사할 것이 있음", "something is checked again"),
        running: t("일하는 중", "working"),
        sleeping: t("정한 시간을 기다림", "waiting for the set time"),
        waiting: t("사람을 기다림", "waiting for a person"),
        failed: t("실패", "failed"),
        unclear: t("확인 필요", "needs a look"),
        stopped: t("여기서 멈춤", "stopped here"),
        skipped: t("건너뜀", "left out"),
      }[status] ?? "",
    said = {
      open: t("다시 검사", "Again later"),
      unclear: t("확인 필요", "Check"),
      stopped: t("멈춤", "Stopped"),
    }[status];
  return (
    <div
      className={`node ${n.kind} ${on ? "on" : ""} ${status ? `st-${status}` : ""}`}
      style={{ left: n.x, top: n.y, width: n.w, minHeight: n.h }}
      data-step={n.id}
    >
      {/* Lies over the whole step, and under its agents. */}
      <button
        type="button"
        className="cover"
        aria-pressed={on}
        aria-label={`${n.name}, ${laneWord(n.lane)}${word ? `, ${word}` : ""}`}
        onClick={() => onSelect?.(n.id)}
      />
      {!!mark && mark.tries > 1 && (
        <span className="tries" title={t(`${mark.tries}번째로 한 결과`, `Result of try ${mark.tries}`)}>
          {t(`${mark.tries}번째`, `Try ${mark.tries}`)}
        </span>
      )}
      <header>
        <i>
          <Icon name={KIND_ICON[n.kind]} size={14} width={2} />
        </i>
        <b className="cut">{n.name}</b>
        {said ? (
          <small>{said}</small>
        ) : status === "running" && mark?.since ? (
          <small>
            <Since from={mark.since} />
          </small>
        ) : (
          mark?.took && ["done", "failed"].includes(status) && <small>{mark.took}</small>
        )}
        {statusIcon[status] ? (
          <span className="state">{statusIcon[status]}</span>
        ) : (
          n.lock && (
            <span style={{ color: "var(--ink3)" }} title={t("팀 표준이 정한 스텝", "Required by the team standard")}>
              <Icon name="lock" size={13} width={2} />
            </span>
          )
        )}
      </header>
      {n.crew.map((c, i) => {
        const at = mark?.crew[c.use ?? ""],
          body = (
            <>
              <ProviderMark provider={c.provider} />
              <span>
                <b className="cut">{c.name}</b>
                <small className="cut">{c.model}</small>
              </span>
            </>
          );
        if (!at)
          return (
            <span key={i} className="who">
              {body}
            </span>
          );
        return (
          <button
            type="button"
            key={i}
            className="who"
            aria-pressed={on && picked === c.use}
            aria-label={t(`${with_(c.name, "과", "와")} 대화, ${n.name}`, `Talk with ${c.name}, ${n.name}`)}
            title={t(`${with_(c.name, "과", "와")} 대화`, `Talk with ${c.name}`)}
            onClick={() => onSelect?.(n.id, c.use)}
          >
            {body}
            <span className="talks">
              {at.state === "running" ? (
                <span className="spin" />
              ) : at.state === "later" ? null : at.state === "failed" ? (
                <Icon name="x" size={13} width={2.5} />
              ) : (
                <Icon name="msg" size={14} width={2} />
              )}
              {at.said > 0 && at.said}
            </span>
          </button>
        );
      })}
      {n.kind === "agent" && !n.crew.length && (
        <span className="tip">{t("에이전트를 넣어 주세요", "Add an agent")}</span>
      )}
      {n.note && status !== "skipped" && (
        <span className="tip cut" title={n.note}>
          {n.note}
        </span>
      )}
      {n.away && status !== "skipped" && (
        <span className="tip away" title={n.away}>
          <Icon name="undo" size={12} width={2} />
          <span className="cut">{n.away}</span>
        </span>
      )}
      {status === "skipped" && <span className="tip">{t("건너뜀", "Skipped")}</span>}
    </div>
  );
});

/** The map as a picture of its own, for documents and pull requests. */
export function toSvg(l: Layout, title: string): string {
  const x = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
  const c = {
    ground: "#0e1014",
    line: "#2a2f38",
    ink: "#eceef2",
    dim: "#99a1af",
    human: "#f5a524",
    agent: "#8b7cff",
    auto: "#2fbfa9",
    ask: "#4db5f0",
    wait: "#99a1af",
    wire: "#5b6474",
  };
  const of = (k: Kind) => (k === "gate" ? c.human : k === "agent" ? c.agent : k === "code" ? c.auto : c[k]),
    bg = (k: Kind) => ({ gate: "#2b200c", agent: "#1a1838", code: "#0e2624", ask: "#14263a", wait: "#1c2027" })[k];
  const fit = (s: string, n: number) => {
    let w = 0,
      i = 0;
    for (; i < s.length; i++) {
      w += s.charCodeAt(i) > 0x2e80 ? 2 : 1.1;
      if (w > n) return s.slice(0, i) + "…";
    }
    return s;
  };
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${l.width} ${l.height + 16}" width="${l.width}" height="${l.height + 16}" role="img" aria-label="${x(title)}" font-family="-apple-system, 'Apple SD Gothic Neo', 'Segoe UI', sans-serif"><defs>${[
    ["a", c.wire],
    ["b", c.human],
  ]
    .map(
      ([i, f]) =>
        `<marker id="${i}" viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="7" markerHeight="7" markerUnits="userSpaceOnUse" orient="auto-start-reverse"><path d="M0 .5L9 5L0 9.5z" fill="${f}"/></marker>`,
    )
    .join("")}</defs><rect width="100%" height="100%" rx="16" fill="${c.ground}"/>${l.bands
    .map(
      (b) =>
        (b.name
          ? `<text x="14" y="${b.y + 14}" font-size="13" font-weight="600" fill="${c.ink}">${x(b.name)}</text>`
          : "") +
        b.lanes
          .map(
            (n) =>
              `<rect x="12" y="${n.y}" width="${l.width - 24}" height="${n.h}" rx="12" fill="${n.lane === "human" ? "#f5a5240d" : "#ffffff05"}" stroke="${n.lane === "human" ? "#f5a52447" : c.line}" stroke-dasharray="4 4"/><text x="24" y="${n.y + 21}" font-size="12" font-weight="600" fill="${c[n.lane]}">${x(laneWord(n.lane))}</text>`,
          )
          .join(""),
    )
    .join("")}${l.edges
    .map(
      (e) =>
        `<path d="${e.d}" fill="none" stroke="${e.back ? c.human : c.wire}" stroke-width="${e.back ? 1.5 : 1.75}"${e.back ? ' stroke-dasharray="4 4"' : ""} marker-end="url(#${e.back ? "b" : "a"})"/>`,
    )
    .join("")}${l.starts
    .map(
      (s) =>
        `<rect x="${s.x}" y="${s.y}" width="${s.w}" height="${s.h}" rx="17" fill="#1a2a4d" stroke="#5b8cff"/><circle cx="${s.x + 17}" cy="${s.y + 17}" r="11" fill="#2e69f5"/><path d="M${s.x + 14} ${s.y + 12}l8 5l-8 5z" fill="#fff"/><text x="${s.x + 36}" y="${s.y + 21.5}" font-size="12.5" fill="${c.ink}">${x(fit(s.name, 17))}</text>`,
    )
    .join("")}${l.nodes
    .map(
      (n) =>
        `<rect x="${n.x}" y="${n.y}" width="${n.w}" height="${n.h}" rx="13" fill="${bg(n.kind)}" stroke="${of(n.kind)}" stroke-width="1.25"/><rect x="${n.x + 10}" y="${n.y + 10}" width="24" height="24" rx="7" fill="${KIND_COLOR[n.kind]}"/><text x="${n.x + 42}" y="${n.y + 27}" font-size="13.5" font-weight="600" fill="${c.ink}">${x(fit(n.name, 19))}</text>${n.crew.map((m, i) => `<rect x="${n.x + 10}" y="${n.y + 41 + i * 40}" width="${n.w - 20}" height="34" rx="8" fill="#00000038"/><rect x="${n.x + 18}" y="${n.y + 49 + i * 40}" width="18" height="18" rx="5" fill="${m.provider === "claude" ? "#b5563a" : m.provider === "openai" ? "#0e8a6b" : "#5b6474"}"/><text x="${n.x + 27}" y="${n.y + 62 + i * 40}" font-size="10.5" font-weight="700" fill="#fff" text-anchor="middle">${m.provider === "claude" ? "C" : m.provider === "openai" ? "O" : "·"}</text><text x="${n.x + 43}" y="${n.y + 55 + i * 40}" font-size="12.5" fill="${c.ink}">${x(fit(m.name, 19))}</text><text x="${n.x + 43}" y="${n.y + 69 + i * 40}" font-size="11" fill="${c.dim}">${x(fit(m.model, 22))}</text>`).join("")}${n.note ? `<text x="${n.x + 11}" y="${n.y + n.h - (n.away ? 34 : 12)}" font-size="12" fill="#aeb5c2">${x(fit(n.note, 27))}</text>` : ""}${n.away ? `<text x="${n.x + 11}" y="${n.y + n.h - 12}" font-size="12" fill="#f3c06a">${x(fit(n.away, 27))}</text>` : ""}`,
    )
    .join("")}${l.edges
    .filter((e) => e.label)
    .map((e) => {
      const w = [...e.label!].reduce((a, ch) => a + (ch.charCodeAt(0) > 0x2e80 ? 11 : 6.2), 14);
      return `<rect x="${e.lx! - w / 2}" y="${e.ly! - 8.5}" width="${w}" height="17" rx="6" fill="${c.ground}"/><text x="${e.lx}" y="${e.ly! + 4}" font-size="11.5" fill="#f3c06a" text-anchor="middle">${x(e.label!)}</text>`;
    })
    .join("")}</svg>`;
}

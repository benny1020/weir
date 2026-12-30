import {
  Fragment,
  type ButtonHTMLAttributes,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { call, closeToast, listen, useToasts } from "../lib/core";
import type { Field as FieldDef, Json } from "../lib/types";
import { said } from "../lib/said";
import { t } from "../lib/words";
import { placeOf } from "../lib/places";
import { Icon, type IconName } from "./icons";

type Btn = ButtonHTMLAttributes<HTMLButtonElement> & {
  kind?: "pri" | "go" | "ghost" | "bad";
  icon?: IconName;
  small?: boolean;
  busy?: boolean;
  name?: string;
};
export function Button({ kind, icon, small, busy, name, children, className = "", ...rest }: Btn) {
  return (
    <button
      type="button"
      aria-label={name}
      title={name}
      {...rest}
      disabled={rest.disabled || busy}
      className={`btn ${kind ?? ""} ${small ? "sm" : ""} ${children ? "" : "icon"} ${className}`}
    >
      {busy ? <span className="spin" /> : icon && <Icon name={icon} size={small ? 14 : 15} width={2} />}
      {children}
    </button>
  );
}
export function Seg<T extends string | number>({
  label,
  value,
  options,
  onChange,
  disabled,
}: {
  label: string;
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
  disabled?: boolean;
}) {
  return (
    <div role="group" aria-label={label} className="seg">
      {options.map(([v, name]) => (
        <button type="button" key={v} aria-pressed={v === value} disabled={disabled} onClick={() => onChange(v)}>
          {name}
        </button>
      ))}
    </div>
  );
}
export const Switch = ({
  label,
  on,
  onChange,
  disabled,
}: {
  label: string;
  on: boolean;
  onChange: (on: boolean) => void;
  disabled?: boolean;
}) => (
  <button
    type="button"
    role="switch"
    aria-checked={on}
    aria-label={label}
    disabled={disabled}
    className="switch"
    onClick={(e) => {
      e.stopPropagation();
      onChange(!on);
    }}
  />
);
export const Tabs = <T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
}) => (
  <div role="tablist" className="tabs">
    {options.map(([v, name]) => (
      <button type="button" role="tab" key={v} aria-selected={v === value} onClick={() => onChange(v)}>
        {name}
      </button>
    ))}
  </div>
);
export const Labelled = ({
  label,
  help,
  error,
  children,
}: {
  label: string;
  help?: ReactNode;
  /** What is wrong with what was typed. It takes the place of the help. */
  error?: string;
  children: ReactNode;
}) => (
  <label className={error ? "field wrong" : "field"}>
    {label}
    {children}
    {error ? <small role="alert">{error}</small> : help && <small>{help}</small>}
  </label>
);

/** Saves in the pauses of typing and on leaving the field. A button beside it that waits for a change is ready by then. */
export function Text({
  value,
  onSave,
  area,
  rows = 3,
  grow,
  whole,
  ...rest
}: {
  value: string;
  onSave: (v: string) => void;
  area?: boolean;
  rows?: number;
  /** As many rows as there are lines, so that nothing jumps when it is left. */
  grow?: boolean;
  /** Half of it means nothing, so it is only saved at the end. */
  whole?: boolean;
  mono?: boolean;
  placeholder?: string;
  disabled?: boolean;
  type?: string;
  autoFocus?: boolean;
  "aria-label"?: string;
}) {
  const [draft, setDraft] = useState(value),
    inside = useRef(false),
    own = useRef(false),
    save = useRef(onSave);
  save.current = onSave;
  useLayoutEffect(() => {
    // What comes back from saving may be tidied up. That must not move the text under the cursor.
    const back = own.current && inside.current;
    own.current = false;
    if (!back) setDraft(value);
  }, [value]);
  const hand = (v: string) => {
    own.current = true;
    save.current(v);
  };
  useEffect(() => {
    // An empty field often removes something, so that waits until it is left.
    if (whole || !inside.current || draft === value || !draft.trim()) return;
    const timer = setTimeout(() => hand(draft), 300);
    return () => clearTimeout(timer);
  }, [draft]);
  const { mono, ...attrs } = rest;
  const props = {
    ...attrs,
    className: mono ? "mono" : undefined,
    value: draft,
    onChange: (e: { target: { value: string } }) => setDraft(e.target.value),
    onFocus: () => {
      inside.current = true;
    },
    onBlur: () => {
      inside.current = own.current = false;
      if (draft !== value) save.current(draft);
    },
  };
  return area ? (
    <textarea
      rows={grow ? Math.min(8, Math.max(rows, draft.split("\n").length)) : rows}
      spellCheck={false}
      {...props}
    />
  ) : (
    <input
      type="text"
      spellCheck={false}
      {...props}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
    />
  );
}
/** One entry on each line. */
export const Lines = ({
  value,
  onSave,
  ...rest
}: {
  value: string[];
  onSave: (v: string[]) => void;
  rows?: number;
  placeholder?: string;
  mono?: boolean;
  disabled?: boolean;
  "aria-label"?: string;
}) => (
  <Text
    area
    grow
    rows={2}
    {...rest}
    value={value.join("\n")}
    onSave={(v) =>
      onSave(
        v
          .split("\n")
          .map((l) => l.trim())
          .filter(Boolean),
      )
    }
  />
);

export function Dialog({
  title,
  wide,
  huge,
  onClose,
  children,
}: {
  title: string;
  wide?: boolean;
  huge?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null),
    id = useId();
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    ref.current?.querySelector<HTMLElement>("input, textarea, select, button.btn")?.focus();
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key !== "Tab" || !ref.current) return;
      const all = [...ref.current.querySelectorAll<HTMLElement>("button, input, textarea, select, a[href]")].filter(
        (x) => !x.hasAttribute("disabled"),
      );
      const edge = e.shiftKey ? all[0] : all[all.length - 1];
      if (document.activeElement === edge) {
        e.preventDefault();
        (e.shiftKey ? all[all.length - 1] : all[0]).focus();
      }
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
      before?.focus();
    };
  }, []);
  return (
    <div
      className="veil"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={ref}
        role="dialog"
        aria-modal
        aria-labelledby={id}
        className={`dialog ${huge ? "huge" : wide ? "wide" : ""}`}
      >
        <header>
          <h2 id={id}>{title}</h2>
          <Button kind="ghost" small icon="x" name={t("닫기", "Close")} onClick={onClose} />
        </header>
        <div className="inside scroll">{children}</div>
      </div>
    </div>
  );
}
export const Toasts = () => (
  <div className="toasts" aria-live="polite">
    {useToasts().map((x) => (
      <div key={x.id} className={x.kind}>
        <span className="grow">
          {x.text}
          {x.more && <small title={x.more}>{x.more}</small>}
        </span>
        {x.action && (
          <Button
            small
            onClick={() => {
              x.action!.run();
              closeToast(x.id);
            }}
          >
            {x.action.name}
          </Button>
        )}
        <Button small kind="ghost" icon="x" name={t("닫기", "Close")} onClick={() => closeToast(x.id)} />
      </div>
    ))}
  </div>
);
/** Rarer choices behind one button, each with a line that says what it does. */
export function Menu({
  name,
  disabled,
  items,
}: {
  name: string;
  disabled?: boolean;
  items: { name: string; help: string; off?: boolean; run: () => void }[];
}) {
  const [open, setOpen] = useState(false),
    box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    box.current?.querySelector<HTMLElement>("[role=menuitem]:not(:disabled)")?.focus();
    const away = (e: Event) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [open]);
  const key = (e: React.KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      e.stopPropagation();
      setOpen(false);
      box.current?.querySelector<HTMLElement>("button")?.focus();
    }
    const all = [...(box.current?.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)") ?? [])],
      by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!open || !by) return;
    e.preventDefault();
    all[(all.indexOf(document.activeElement as HTMLElement) + by + all.length) % all.length]?.focus();
  };
  return (
    <div ref={box} className="menu" onKeyDown={key}>
      <Button disabled={disabled} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        {name}
        <Icon name="down" size={14} />
      </Button>
      {open && (
        <div role="menu" aria-label={name}>
          {items.map((x) => (
            <button
              type="button"
              role="menuitem"
              key={x.name}
              disabled={x.off}
              onClick={() => {
                setOpen(false);
                x.run();
              }}
            >
              <b>{x.name}</b>
              <span className="sub">{x.help}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
/** A path that breaks after its folders and not in the middle of a name. */
export function Path({ of, bare }: { of: string; /** The repository is said already. */ bare?: boolean }) {
  const { folder, rest } = placeOf(of);
  return (
    <span className="mono path">
      {folder && !bare && <span className="chip in">{folder}</span>}
      {rest.split(/(?<=\/)/).map((x, i) => (
        <Fragment key={i}>
          {i > 0 && <wbr />}
          {x}
        </Fragment>
      ))}
    </span>
  );
}
export const Loading = () => (
  <div className="empty">
    <span className="spin" />
  </div>
);
export const Problem = ({ text }: { text: string }) => (
  <div className="empty">
    <h2>{t("불러오지 못했습니다", "Could not load this")}</h2>
    <p>{said(text)}</p>
  </div>
);
export const Empty = ({ title, children }: { title: string; children?: ReactNode }) => (
  <div className="empty">
    <h2>{title}</h2>
    {children}
  </div>
);
export const ProviderMark = ({ provider }: { provider: string }) => (
  <u
    className="mark"
    style={{ background: provider === "claude" ? "#b5563a" : provider === "openai" ? "#0e8a6b" : "#5b6474" }}
  >
    {provider === "claude" ? "C" : provider === "openai" ? "O" : "·"}
  </u>
);
export const providerOf = (runner: string, model = "") =>
  (runner === "claude-code" || model.startsWith("claude")
    ? "claude"
    : runner === "codex" || model.startsWith("gpt")
      ? "openai"
      : "other") as "claude" | "openai" | "other";

/** The settings form of an extension, built from what its `extension.yml` says. */
export function Form({
  fields,
  value,
  onChange,
  secrets,
}: {
  fields: Record<string, FieldDef>;
  value: Record<string, Json>;
  onChange: (v: Record<string, Json>) => void;
  secrets: string[];
}) {
  const set = (k: string, v: Json) => {
    const next = { ...value };
    if (v === "" || v === undefined || v === null) delete next[k];
    else next[k] = v;
    onChange(next);
  };
  const keys = Object.keys(fields).sort((a, b) => Number(!!fields[b].required) - Number(!!fields[a].required));
  if (!keys.length) return <p className="sub">{t("설정할 것이 없습니다.", "Nothing to set.")}</p>;
  return (
    <>
      {keys.map((k) => {
        const f = fields[k],
          label = `${f.title || k}${f.required ? " *" : ""}`,
          now = value[k] ?? f.default ?? "";
        if (f.type === "boolean")
          return (
            <label className="check" key={k}>
              <input type="checkbox" checked={!!now} onChange={(e) => set(k, e.target.checked)} />
              {f.title || k}
            </label>
          );
        if (f.enum?.length)
          return (
            <Labelled key={k} label={label} help={f.help}>
              <select
                value={String(now)}
                onChange={(e) =>
                  set(
                    k,
                    f.enum!.find((x) => String(x) === e.target.value),
                  )
                }
              >
                {f.enum.map((o) => (
                  <option key={String(o)}>{String(o)}</option>
                ))}
              </select>
            </Labelled>
          );
        if (f.type === "secret")
          return (
            <Labelled key={k} label={label} help={f.help}>
              <select value={String(now)} onChange={(e) => set(k, e.target.value)}>
                <option value="">{t("저장한 비밀값 고르기", "Pick a saved secret")}</option>
                {secrets.map((s) => (
                  <option key={s}>{s}</option>
                ))}
              </select>
            </Labelled>
          );
        if (f.type === "list")
          return (
            <Labelled key={k} label={label} help={f.help ?? t("한 줄에 하나씩", "One on each line")}>
              <Lines value={(now || []) as string[]} onSave={(v) => set(k, v)} />
            </Labelled>
          );
        return (
          <Labelled key={k} label={label} help={f.help}>
            <Text
              area={f.type === "text"}
              value={String(now)}
              onSave={(v) => set(k, f.type === "number" && v !== "" && !v.includes("${{") ? Number(v) : v)}
            />
          </Labelled>
        );
      })}
    </>
  );
}

/** Markdown from an agent, drawn as elements. No HTML gets through. */
export function Markdown({
  text,
  fresh,
  onPick,
}: {
  text: string;
  fresh?: string[];
  onPick?: (quote: string) => void;
}) {
  const blocks = useMemo(() => parse(text), [text]);
  const pick = () => {
    const s = window.getSelection()?.toString().trim();
    if (s && onPick) onPick(s.slice(0, 600));
  };
  return (
    <div className="md" onMouseUp={pick}>
      {blocks.map((b, i) => (
        <Block key={i} b={b} fresh={!!fresh?.some((f) => f && b.raw.includes(f))} />
      ))}
    </div>
  );
}
interface B {
  kind: string;
  raw: string;
  items?: string[];
  rows?: string[][];
  level?: number;
}
export function parse(text: string): B[] {
  const out: B[] = [],
    lines = text.replace(/\r/g, "").split("\n");
  for (let i = 0; i < lines.length;) {
    const l = lines[i];
    if (!l.trim()) {
      i++;
      continue;
    }
    if (/^```/.test(l)) {
      const body = [];
      for (i++; i < lines.length && !/^```/.test(lines[i]); i++) body.push(lines[i]);
      i++;
      out.push({ kind: "code", raw: body.join("\n") });
      continue;
    }
    const h = /^(#{1,6})\s+(.*)/.exec(l);
    if (h) {
      out.push({ kind: "h", raw: h[2], level: h[1].length });
      i++;
      continue;
    }
    if (/^\s*([-*+]|\d+[.)])\s+/.test(l)) {
      const ordered = /^\s*\d/.test(l),
        items: string[] = [];
      for (; i < lines.length && lines[i].trim(); i++) {
        const m = /^\s*(?:[-*+]|\d+[.)])\s+(.*)/.exec(lines[i]);
        if (m) items.push(m[1]);
        else if (items.length && /^\s+/.test(lines[i])) items[items.length - 1] += " " + lines[i].trim();
        else break;
      }
      out.push({ kind: ordered ? "ol" : "ul", raw: items.join("\n"), items });
      continue;
    }
    if (/^\s*\|.*\|/.test(l) && /^\s*\|[\s:|-]+\|/.test(lines[i + 1] ?? "")) {
      const rows: string[][] = [];
      for (; i < lines.length && /^\s*\|/.test(lines[i]); i++)
        if (!/^\s*\|[\s:|-]+\|\s*$/.test(lines[i]))
          rows.push(
            lines[i]
              .trim()
              .replace(/^\||\|$/g, "")
              .split("|")
              .map((c) => c.trim()),
          );
      out.push({ kind: "table", raw: rows.flat().join(" "), rows });
      continue;
    }
    if (/^>\s?/.test(l)) {
      const q = [];
      for (; i < lines.length && /^>\s?/.test(lines[i]); i++) q.push(lines[i].replace(/^>\s?/, ""));
      out.push({ kind: "quote", raw: q.join(" ") });
      continue;
    }
    const p = [];
    for (
      ;
      i < lines.length && lines[i].trim() && !/^(#{1,6}\s|```|>\s?|\s*[-*+]\s|\s*\d+[.)]\s|\s*\|)/.test(lines[i]);
      i++
    )
      p.push(lines[i]);
    if (!p.length) p.push(lines[i++]);
    out.push({ kind: "p", raw: p.join("\n") });
  }
  return out;
}
function Block({ b, fresh }: { b: B; fresh: boolean }) {
  const c = fresh ? "new" : undefined;
  if (b.kind === "h")
    return b.level! < 3 ? <h2 className={c}>{inline(b.raw)}</h2> : <h3 className={c}>{inline(b.raw)}</h3>;
  if (b.kind === "code")
    return (
      <pre>
        <code>{b.raw}</code>
      </pre>
    );
  if (b.kind === "ul")
    return (
      <ul>
        {b.items!.map((x, i) => (
          <li key={i}>{inline(x)}</li>
        ))}
      </ul>
    );
  if (b.kind === "ol")
    return (
      <ol>
        {b.items!.map((x, i) => (
          <li key={i}>{inline(x)}</li>
        ))}
      </ol>
    );
  if (b.kind === "table")
    return (
      <div className="scroll">
        <table>
          <thead>
            <tr>
              {b.rows![0].map((x, i) => (
                <th key={i}>{inline(x)}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {b.rows!.slice(1).map((r, i) => (
              <tr key={i}>
                {r.map((x, j) => (
                  <td key={j}>{inline(x)}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  if (b.kind === "quote") return <blockquote>{inline(b.raw)}</blockquote>;
  return <p className={c}>{inline(b.raw)}</p>;
}
export function inline(s: string): ReactNode[] {
  // Links are shown as text: an address that an agent wrote is not something to click on blindly.
  return s.split(/(`[^`]+`|\*\*[^*]+\*\*|\[[^\]]+\]\([^)\s]+\))/g).map((x, i) => {
    if (x.startsWith("`") && x.length > 2) return <code key={i}>{x.slice(1, -1)}</code>;
    if (x.startsWith("**") && x.length > 4) return <strong key={i}>{x.slice(2, -2)}</strong>;
    const l = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(x);
    return l ? (
      <span key={i} title={l[2]}>
        {l[1]} <span className="sub mono">{l[2]}</span>
      </span>
    ) : (
      x
    );
  });
}

export function Diff({ text }: { text: string }) {
  const rows = useMemo(() => {
    let a = 0,
      b = 0;
    return text
      .split("\n")
      .filter(
        (l, i, all) =>
          !(i === all.length - 1 && !l) &&
          !/^(diff |index |--- |\+\+\+ |new file|deleted file|old mode|new mode|similarity|\\ No newline)/.test(l),
      )
      .map((l) => {
        const h = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(l);
        if (h) {
          a = +h[1];
          b = +h[2];
          return { c: "hunk", n: "", s: "" };
        }
        if (l[0] === "+") return { c: "add", n: b++, s: l };
        if (l[0] === "-") return { c: "del", n: a++, s: l };
        a++;
        return { c: "", n: b++, s: l };
      });
  }, [text]);
  return (
    <div className="diff">
      {rows.map((r, i) =>
        r.c === "hunk" ? (
          i ? (
            <div key={i} className="hunk">
              {"  ⋯"}
            </div>
          ) : null
        ) : (
          <div key={i} className={r.c}>
            <u>{r.n}</u>
            {r.s || " "}
          </div>
        ),
      )}
    </div>
  );
}

interface Line {
  id: number;
  source: string;
  line: string;
}
/** Only the lines in view are drawn, so a hundred thousand of them scroll as well as ten. */
export function Logs({ step, live }: { step: number; live: boolean }) {
  const [lines, setLines] = useState<Line[]>([]);
  const [view, setView] = useState({ top: 0, h: 400 });
  const box = useRef<HTMLDivElement>(null),
    stick = useRef(true);
  useEffect(() => {
    let on = true,
      last = 0,
      busy = false,
      again = false;
    setLines([]);
    const more = async () => {
      if (busy) {
        again = true;
        return;
      }
      busy = true;
      try {
        for (;;) {
          const got = await call<Line[]>("logs", { step_run: step, after: last });
          if (!on || !got.length) break;
          last = got[got.length - 1].id;
          setLines((l) => l.concat(got.flatMap((g) => g.line.split("\n").map((line) => ({ ...g, line })))));
          if (got.length < 5000) break;
        }
      } catch {
        /* shown elsewhere */
      }
      busy = false;
      if (again && on) {
        again = false;
        void more();
      }
    };
    void more();
    const off = listen((e) => {
      if (e.type === "log" && e.step_run === step) void more();
    });
    return () => {
      on = false;
      off();
    };
  }, [step]);
  useLayoutEffect(() => {
    const b = box.current;
    if (b && stick.current) b.scrollTop = b.scrollHeight;
  }, [lines]);
  useEffect(() => {
    const b = box.current;
    if (!b) return;
    const o = new ResizeObserver(() => setView((v) => ({ ...v, h: b.clientHeight })));
    o.observe(b);
    return () => o.disconnect();
  }, []);
  const from = Math.max(0, Math.floor(view.top / 18) - 10),
    to = Math.min(lines.length, from + Math.ceil(view.h / 18) + 20);
  return (
    <div
      ref={box}
      className="scroll"
      style={{ flex: 1, minHeight: 200, background: "var(--ground)", borderRadius: 11, padding: "10px 0" }}
      onScroll={(e) => {
        const b = e.currentTarget;
        stick.current = b.scrollHeight - b.scrollTop - b.clientHeight < 30;
        setView({ top: b.scrollTop, h: b.clientHeight });
      }}
    >
      {!lines.length && (
        <p className="sub" style={{ padding: "4px 14px" }}>
          {live ? t("아직 나온 것이 없습니다", "Nothing yet") : t("남은 로그가 없습니다", "No log was kept")}
        </p>
      )}
      <div className="logs" style={{ height: lines.length * 18 }}>
        {lines.slice(from, to).map((l, i) => {
          const [who, kind] = l.source.split("\u001f");
          return (
            <div key={from + i} className={kind ?? ""} style={{ top: (from + i) * 18 }} title={l.line}>
              {kind && <b>{who} </b>}
              {l.line}
            </div>
          );
        })}
      </div>
    </div>
  );
}

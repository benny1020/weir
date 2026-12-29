// Changes a pipeline or agent file the way a person would: only the lines that
// change, with comments and order left alone.
import { Document, isMap, isScalar, isSeq, parseDocument, type YAMLMap, type YAMLSeq } from "yaml";
import type { Json, Step } from "./types";

type Doc = Document.Parsed;
export function edit(text: string, change: (doc: Doc) => void): string {
  const doc = parseDocument(text, { keepSourceTokens: true });
  if (doc.errors.length) throw new Error(doc.errors[0].message.split("\n")[0]);
  change(doc);
  return asWritten(text, doc.toString({ lineWidth: 0, flowCollectionPadding: true }));
}
/** The writer lines comments and brackets up its own way. A line that says the same keeps its old look. */
function asWritten(before: string, after: string): string {
  const same = (line: string) =>
    line
      .replace(/\s+#/, " #")
      .replace(/([[{])\s+/g, "$1")
      .replace(/\s+([\]}])/g, "$1")
      .trimEnd();
  const old = new Map<string, string[]>();
  for (const line of before.split("\n")) {
    const k = same(line);
    old.set(k, [...(old.get(k) ?? []), line]);
  }
  return after
    .split("\n")
    .map((line) => old.get(same(line))?.shift() ?? line)
    .join("\n");
}
const steps = (doc: Doc) => {
  let s = doc.get("steps") as YAMLSeq | undefined;
  if (!isSeq(s)) {
    s = doc.createNode([]) as unknown as YAMLSeq;
    doc.set("steps", s);
  }
  return s;
};
const idOf = (item: unknown) => (isMap(item) ? String((item as YAMLMap).get("id")) : "");
const at = (doc: Doc, id: string) => steps(doc).items.findIndex((item) => idOf(item) === id);
const empty = (v: Json) =>
  v === undefined ||
  v === null ||
  v === "" ||
  (Array.isArray(v) && !v.length) ||
  (typeof v === "object" && !Array.isArray(v) && !Object.keys(v).length);

/** The step in this file. A step that comes from the standard gets an entry of its own first. */
function own(doc: Doc, id: string): YAMLMap {
  const i = at(doc, id);
  if (i >= 0) return steps(doc).items[i] as YAMLMap;
  const node = doc.createNode({ id }) as YAMLMap;
  steps(doc).add(node);
  return node;
}
export const setStep = (text: string, id: string, key: string, value: Json) =>
  edit(text, (doc) => {
    const step = own(doc, id);
    if (empty(value)) step.delete(key);
    else step.set(key, tidy(doc, key, value));
  });
function tidy(doc: Doc, key: string, value: Json) {
  const node = doc.createNode(clean(value));
  if ((isMap(node) || isSeq(node)) && ["on_fail", "limits", "show", "input"].includes(key)) node.flow = true;
  if (key === "agents" && isSeq(node) && node.items.every((i) => isScalar(i))) node.flow = true;
  return node;
}
/** Leaves out what is empty, and writes an agent without additions as plain `name@version`. */
export function clean(value: Json): Json {
  if (Array.isArray(value)) return value.map(clean).filter((v) => !empty(v));
  if (value && typeof value === "object") {
    const out = Object.fromEntries(
      Object.entries(value)
        .map(([k, v]) => [k, clean(v)])
        .filter(([, v]) => !empty(v)),
    );
    return Object.keys(out).length === 1 && typeof out.use === "string" ? out.use : out;
  }
  return value;
}
export const addStep = (text: string, after: string | null, step: Step, inherits: boolean) =>
  edit(text, (doc) => {
    const list = steps(doc);
    if (inherits) {
      const { id, ...rest } = step;
      list.add(doc.createNode(clean({ id, ...(after ? { after } : {}), ...rest })));
      return;
    }
    const i = after === null ? 0 : at(doc, after) + 1;
    list.items.splice(i, 0, doc.createNode(clean(step)) as never);
  });
export const removeStep = (text: string, id: string) =>
  edit(text, (doc) => {
    const list = steps(doc);
    const i = at(doc, id);
    if (i < 0) return;
    // The next added step may say it goes after this one.
    const before = i > 0 ? idOf(list.items[i - 1]) : null;
    const place = (list.items[i] as YAMLMap).get("after") ?? before;
    list.items.splice(i, 1);
    for (const item of list.items)
      if (isMap(item) && item.get("after") === id) {
        if (place) item.set("after", place);
        else item.delete("after");
      }
  });
export const moveStep = (text: string, id: string, by: -1 | 1) =>
  edit(text, (doc) => {
    const list = steps(doc),
      i = at(doc, id),
      j = i + by;
    if (i < 0 || j < 0 || j >= list.items.length) return;
    [list.items[i], list.items[j]] = [list.items[j], list.items[i]];
  });
export const hasStep = (text: string, id: string) => {
  try {
    return at(parseDocument(text), id) >= 0;
  } catch {
    return false;
  }
};
export const setTop = (text: string, key: string, value: Json) =>
  edit(text, (doc) => {
    if (empty(value)) doc.delete(key);
    else doc.set(key, doc.createNode(clean(value)));
  });
export const setPath = (text: string, path: string[], value: Json) =>
  edit(text, (doc) => {
    if (empty(value)) {
      doc.deleteIn(path);
      for (let p = path.slice(0, -1); p.length; p = p.slice(0, -1)) {
        const n = doc.getIn(p);
        if (isMap(n) && !n.items.length) doc.deleteIn(p);
      }
      return;
    }
    for (let i = 1; i < path.length; i++)
      if (!isMap(doc.getIn(path.slice(0, i)))) doc.setIn(path.slice(0, i), doc.createNode({}));
    const node =
      typeof value === "string" && value.includes("\n")
        ? Object.assign(doc.createNode(value), { type: "BLOCK_LITERAL" })
        : doc.createNode(clean(value));
    doc.setIn(path, node);
  });
const HANGUL = [
  "g kk n d tt r m b pp s ss  j jj ch k t p h",
  "a ae ya yae eo e yeo ye o wa wae oe yo u wo we wi yu eu ui i",
  " k k k n n n t l k m l l l p l m p p t t ng t t k t p t",
].map((x) => x.split(" "));
/** Korean as it is written in Latin letters, one syllable after the other. */
const latin = (s: string) =>
  s.normalize("NFC").replace(/[가-힣]/g, (c) => {
    const n = c.charCodeAt(0) - 0xac00;
    return HANGUL[0][Math.floor(n / 588)] + HANGUL[1][Math.floor((n % 588) / 28)] + HANGUL[2][n % 28];
  });
/** A short name for files and settings, that people still recognise. Empty when nothing of the text can be used. */
export const slug = (s: string) =>
  latin(s)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
export const freeId = (taken: string[], base: string) => {
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) if (!taken.includes(`${base}-${n}`)) return `${base}-${n}`;
};

// Rules are lines of the instructions that everybody, a repository or an agent has.
/** Without signs that nobody can see. A rule came from a model at first, and it stays. */
export const visible = (text: string) =>
  text.replace(
    /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]|[\u{e0000}-\u{e007f}]/gu,
    "",
  );
const line = (rule: string) =>
  `- ${visible(rule)
    .trim()
    .split(/\s*\n\s*/)
    .join("\n  ")}`;
/** The instructions with one more rule at the end. */
export const withRule = (instructions: string | undefined, rule: string) =>
  [instructions?.trimEnd(), line(rule)].filter(Boolean).join("\n");
/** Whether it says so already, with or without a dash in front. */
export const hasRule = (instructions: string | undefined, rule: string) =>
  !!rule.trim() && (instructions ?? "").replace(/^\s*-\s*/gm, "").includes(line(rule).slice(2));

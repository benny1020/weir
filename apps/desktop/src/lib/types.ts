import type { Reach } from "./access";
export type Json = any;
export type Seats = 0 | 1 | "risk";
export interface Harness {
  before?: string[];
  checks?: (string | { name?: string; run: string })[];
  max_rounds?: number;
  allow_paths?: string[];
  deny_paths?: string[];
  max_files?: number;
  max_lines?: number;
  network?: boolean;
  require?: string[];
}
export interface Context {
  name?: string;
  text?: string;
  file?: string;
  url?: string;
}
export interface AgentAdd {
  instructions?: string;
  context?: Context[];
  tools?: string[];
  effort?: string;
  harness?: Harness;
}
export interface Step {
  id: string;
  name?: string;
  use: string;
  group?: string;
  with?: Record<string, Json>;
  instructions?: string;
  agents?: { use: string; add?: AgentAdd }[];
  run?: "parallel" | "sequence";
  pass?: "all" | "any";
  writes?: "none" | "code";
  save_as?: string;
  when?: string;
  on_fail?: { back_to?: string; max?: number; then?: string };
  mode?: string;
  limits?: { minutes?: number; cost_usd?: number };
  show?: string[];
  chat_with?: string;
  seats?: Seats;
  due?: string;
  undo_window?: number;
  lock?: boolean;
  after?: string;
}
export interface Trigger {
  use: string;
  with?: Record<string, Json>;
  inputs?: Record<string, string>;
  start_from?: string;
}
export interface Pipeline {
  version: number;
  name: string;
  description?: string;
  extends?: string;
  repository?: string;
  instructions?: string;
  triggers?: Trigger[];
  notify?: { use: string; with?: Record<string, Json>; on?: string[] }[];
  limits?: { cost_usd?: number };
  steps: Step[];
}
export interface Agent {
  name: string;
  description?: string;
  runner: string;
  model?: string;
  effort?: string;
  connection?: string;
  instructions?: string;
  context?: Context[];
  tools?: string[];
  mcp?: Record<string, Json>;
  harness?: Harness;
  limits?: { minutes?: number; cost_usd?: number };
  color?: string;
}
export interface Issue {
  error: boolean;
  line: number | null;
  step: string | null;
  message: string;
}
export interface AgentInfo {
  id: string;
  version: number;
  versions: number[];
  agent: Agent | null;
  error: string | null;
  used: { pipeline: string; name: string; step: string; version: number }[];
}
export interface Field {
  type: string;
  title?: string;
  help?: string;
  required?: boolean;
  default?: Json;
  enum?: Json[];
}
export interface Entry {
  id: string;
  kind: "trigger" | "step" | "runner" | "notifier";
  use: string;
  title: string;
  description: string;
  mode?: string;
  config: Record<string, Field>;
  output: Record<string, Field>;
  changes_outside: boolean;
}
export interface Extension {
  /** The command that starts it. */
  run?: string | string[];
  name: string;
  title: string;
  description: string;
  version: string;
  major: number;
  dev: boolean;
  dir: string;
  permissions: { network: string[]; secrets: string[]; commands: string[] };
  secrets: { name: string; saved: boolean }[];
  /** Interfaces that it takes the part of: `host` for a place that keeps code. */
  provides: string[];
  /** What is filled in once for the whole extension, and what is in it now. */
  settings: Record<string, Field>;
  values: Record<string, Json>;
  entries: Entry[];
  used: string[];
}
export interface ExtensionList {
  extensions: Extension[];
  broken: Json[];
  /** The steps that every code host has. A pipeline uses these, and not those of one host. */
  host: { name: string; title: string; description: string; entries: Entry[] };
}
/** Where a repository can send its changes, and where its address says that it does. */
export interface Hosts {
  all: { name: string; title: string }[];
  found: string | null;
  server: string | null;
  project: string | null;
}
export interface Artifact {
  title: string;
  conclusion: string;
  body: string;
  decisions: Json[];
  risks: { text: string; level: string; by?: string }[];
  checks: { text: string; ok: boolean; evidence: string }[];
  files: { path: string; change: string; why: string; added?: number; removed?: number }[];
  findings: Json[];
  questions: Json[];
  verdict: string;
  reviews?: { agent: string; verdict: string; conclusion: string; findings: Json[] }[];
}
export interface StepRun {
  id: number;
  step: string;
  attempt: number;
  status: string;
  output: Json;
  error: string | null;
  stale: number;
  cost_usd: number;
  tokens: number;
  wake_at: string | null;
  started_at: string;
  ended_at: string | null;
}
export interface AgentRun {
  id: number;
  step_run_id: number;
  step: string;
  agent: string;
  status: string;
  model: string;
  rounds: { round: number; checks: { name: string; ok: boolean; detail: string; run?: string }[] }[] | null;
  error: string | null;
  cost_usd: number | null;
  tokens: number;
  started_at: string;
  ended_at: string | null;
}
export interface Wait {
  id: number;
  run_id: number;
  step: string;
  kind: "approval" | "question" | "failed" | "unclear" | "limit";
  status: string;
  payload: Json;
  decision: Json;
  created_at: string;
  due_at: string | null;
  effective_at: string | null;
  title?: string;
  repository?: string;
  along?: string[] | null;
  pipeline?: string;
}
/** Something an agent did on the way to an answer. */
export interface Part {
  kind: "say" | "think" | "tool" | "trouble";
  id?: string;
  text?: string;
  ok?: boolean;
  result?: string;
  code?: string;
}
export interface Conversation {
  run: { id: number; title: string; status: string; pipeline: string };
  step: { id: string; name: string; code: boolean };
  agent: { id: string; name: string; color: string };
  reach: Reach;
  work: {
    id: number;
    status: string;
    error: string | null;
    title: string | null;
    conclusion: string | null;
    started_at: string;
    ended_at: string | null;
  } | null;
  messages: Message[];
  /** The open approval this belongs to. */
  approval: number | null;
  silent: "not-yet" | "working" | null;
}
export interface Message {
  id: number;
  step: string;
  agent: string;
  role: "person" | "agent";
  body: string;
  quote: string | null;
  proposal: Json;
  status: string;
  created_at: string;
  ended_at?: string | null;
  parts?: Part[] | null;
  cost_usd?: number | null;
  tokens?: number;
}
/** Something that a pipeline does outside of its checkout. */
export interface Outside {
  step: string | null;
  agent: string | null;
  kind: "secret" | "command" | "address" | "network" | "file";
  text: string;
  /** Where a secret goes, or the repository that a file is open for. */
  to: string | null;
  /** The version in use does not do this. */
  new?: boolean;
}
/** How a group of runs went. */
export interface Tally {
  id: string | number | null;
  runs: number;
  done: number;
  bad: number;
  judged: number;
  back: number;
  minutes: number | null;
  cost_usd: number;
}
export interface RunView {
  run: Json;
  pipeline: { id: string; name: string; steps: Step[]; triggers: Trigger[] };
  agents: Record<string, { name: string; model: string; runner: string; color: string; effort: string }>;
  repository: Json;
  /** Repositories that it changes besides that one, in the order in which they are merged before it. */
  along: { id: string; folder: string; repository: Json }[];
  /** What a step that goes from one of them to the next has done so far. */
  parts: Record<string, Json[]>;
  outside: string[];
  steps: StepRun[];
  agent_runs: AgentRun[];
  artifacts: { step: string; version: number; data: Artifact; stale: number; by: string; created_at: string }[];
  wait: Wait | null;
  messages: Message[];
  choices: Json[];
  /** The step the run is at. Null once all of them are over. */
  at: string | null;
  late: string[];
  skipped: string[];
  talk: { n: number; cost_usd: number; tokens: number };
  change: Json;
  record: Json[];
}
export interface RunRow {
  id: number;
  pipeline: string;
  name: string;
  number: number;
  title: string;
  status: string;
  source: string;
  repository: string;
  along: string[] | null;
  test: number;
  error: string | null;
  cost_usd: number;
  tokens: number;
  created_at: string;
  ended_at: string | null;
  steps: { id: string; name: string; use: string; status: string | null }[];
  wait: { id: number; kind: string; step: string; status: string } | null;
  at: string | null;
  late: string[];
  changes: number;
}

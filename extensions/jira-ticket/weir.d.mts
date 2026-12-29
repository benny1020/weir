// The interfaces of a Weir extension. A main.mjs that begins with `// @ts-check` is checked against them while you type:
//
//   /** @type {import("./weir.mjs").Trigger} */
//   const ticket = { async poll({ config, emit }) { … } };

/** Values that a person fills in: strings, numbers, yes or no, and lists of them. */
type Values = Record<string, any>;

/** What every call gets. */
export interface Call {
  /** The settings of this part in the pipeline, as `config:` in extension.yml describes them. */
  config: Values;
  /** What is filled in once for the whole extension, as `settings:` in extension.yml describes it. */
  settings: Values;
  /** Values of the secrets listed under `permissions.secrets`. One that is not saved yet is missing. */
  secrets: Record<string, string | undefined>;
  /** A test run, or the button "Try it". Change nothing outside. */
  dry_run: boolean;
  context: {
    run_id: number | null;
    step_id: string | null;
    attempt: number;
    /** The same when the same call is made again. Hand it on so that nothing happens twice. */
    idempotency_key: string;
  };
  /** Aborted when somebody stops the run. */
  signal: AbortSignal;
  /** Writes a line that people see while it works. */
  log(text: string): void;
}

/** Looks for something to start on. Called every few minutes. */
export interface Trigger {
  poll(
    call: Call & {
      /** What the last call gave back as `cursor`, or null the first time. */
      cursor: any;
      /** One id starts one run, once. Emit everything there is: Weir remembers what it has seen. */
      emit(event: { id: string | number; data?: Values }): void;
    },
  ): Promise<{ cursor?: any } | void>;
}

/** Does something when it is its turn. */
export interface Step {
  run(
    call: Call & {
      run: Run;
      /** What happened so far, as Markdown. This is the text of a pull request. */
      report: string;
    },
  ): Promise<{ output?: Values; artifact?: Values } | Wait | void>;
}

/** The work that a step is part of. */
export interface Run {
  title: string;
  request: string;
  /** What the trigger emitted as `data`. */
  event: Values | null;
  /** The checkout, when the pipeline has a repository. */
  dir: string | null;
  branch: string | null;
  base: string | null;
  /** The commit that is checked out now. */
  sha: string | null;
  /** The commit that a person approved last. */
  approved: string | null;
}

/** Passes news on. */
export interface Notifier {
  notify(
    call: Call & {
      event: { kind: "waiting" | "failed" | "done"; what: string; title: string; pipeline: string; run_id: number };
    },
  ): Promise<unknown>;
}

/** Runs an agent another way. This one may still change. */
export interface Runner {
  run(
    call: Call & {
      system: string;
      prompt: string;
      /** The JSON schema of `result`. */
      schema: Values;
      model: string;
      dir: string;
      /** Whether it may change files in `dir`. */
      write: boolean;
      resume: string | null;
    },
  ): Promise<{ result: Values; session?: string | null; tokens?: number; cost_usd?: number }>;
}

/**
 * A place that keeps code, such as GitHub or GitLab. An extension with `provides: [host]` has these three steps, and
 * a pipeline that says `host/pr@1` works with it.
 */
export interface Host {
  /** Pushes `run.branch` and opens a pull request into `run.base`, or updates the one that is there. */
  pr: Step & { run(call: any): Promise<{ output: { number: number; url: string } }> };
  /** Gives back a `Wait` until every check has passed, and throws when one has failed. */
  checks: Step & { run(call: any): Promise<{ output: { passed: number } } | Wait> };
  /** Merges `run.approved ?? run.sha` and no other commit. */
  merge: Step & { run(call: any): Promise<{ output: { merged: boolean; url: string } } | Wait> };
}

export function start(parts: {
  triggers?: Record<string, Trigger>;
  steps?: Record<string, Step>;
  notifiers?: Record<string, Notifier>;
  runners?: Record<string, Runner>;
}): void;

/** Not ready yet: Weir calls again after this many seconds, also after a restart. */
export class Wait {
  constructor(seconds: number, reason?: string);
  seconds: number;
  reason: string;
}

/** An error that is worth another try. */
export function retry(message: string): Error;

/**
 * Asks a service and gives back the JSON of its answer. Throws a readable error when it does not answer well, with the
 * `status` it had. Give `json` to send some.
 */
export function http(url: string | URL, options?: Omit<RequestInit, "body"> & { json?: unknown }): Promise<any>;

/** Runs a program without a shell and gives back what it printed. */
export function command(
  name: string,
  args: string[],
  options?: { cwd?: string; input?: string; env?: Record<string, string> },
): Promise<string>;

/** Pushes what a run has made to its own branch. For a host. */
export function push(run: Run): Promise<void>;

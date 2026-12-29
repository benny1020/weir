// The ways to a model. The core has the same two behind one interface, in access.rs.
import { particle, t } from "./words";

/** How an agent gets to its model, and what helps when that does not work. */
export interface Reach {
  runner: string;
  model: string;
  /** What people call its connection. Without one it is the tool's own sign-in. */
  connection: string | null;
  /** Commands for a terminal, by what is wrong. */
  fixes: { "sign-in": string; model: string } | null;
}
export type Trouble = "sign-in" | "model" | "quota";
export const isTrouble = (x?: string): x is Trouble => x === "sign-in" || x === "model" || x === "quota";

/** The tools whose agents can go either way. */
export const TOOLS = [
  {
    provider: "claude",
    runner: "claude-code",
    name: "Claude Code",
    /** Offered first. Any other name can be typed in. */
    models: ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
  },
  { provider: "openai", runner: "codex", name: "Codex", models: ["gpt-6.3-astra", "gpt-6.2", "gpt-6.1-sol"] },
];
export type ToolInfo = (typeof TOOLS)[number];
export const toolOf = (runner: string) => TOOLS.find((x) => x.runner === runner);
/** The name of the app's own sign-in, wherever a connection could be named. */
export const LOGIN = "login";

interface Way {
  /** What is wrong and what to do, in one or two sentences. */
  says(r: Reach): Record<Trouble, string>;
  /** Something to run in a terminal first. */
  command(r: Reach, what: Trouble): string | undefined;
}

const login: Way = {
  says: (r) => {
    const tool = toolOf(r.runner)?.name ?? r.runner;
    return {
      "sign-in": t(
        `${tool} 로그인이 없거나 만료됐습니다. 터미널에서 다시 로그인한 뒤 이어 가세요.`,
        `${tool} is not signed in, or its sign-in has expired. Sign in again in a terminal, then go on.`,
      ),
      model: t(
        `${tool}에서 ${r.model} 모델을 쓸 수 없습니다. 도구가 오래됐다면 올린 뒤 이어 가고, 아니면 에이전트의 모델을 바꾸세요.`,
        `${tool} cannot use ${r.model}. Update the tool if it is old, or give the agent another model.`,
      ),
      quota: t(
        `${tool}에 로그인된 계정이 사용 한도를 다 썼습니다. 풀린 뒤 이어 가거나, 모델 연결에서 API 키로 바꾸세요. 한 일은 그대로 있습니다.`,
        `The account signed in to ${tool} has used up its limit. Go on when it is available again, or change to an API key under Model connections. Nothing that was done is lost.`,
      ),
    };
  },
  command: (r, what) => (what === "quota" ? undefined : r.fixes?.[what]),
};

const key: Way = {
  says: (r) => ({
    "sign-in": t(
      `API 키 "${r.connection}"${particle(r.connection ?? "", "을", "를")} 쓸 수 없습니다. 모델 연결에서 키와 주소를 확인하거나 앱 로그인으로 바꾸세요.`,
      `The API key "${r.connection}" cannot be used. Check the key and the address under Model connections, or change to the app's sign-in.`,
    ),
    model: t(
      `API 키 "${r.connection}"${particle(r.connection ?? "", "으로는", "로는")} ${r.model} 모델을 쓸 수 없습니다. 그곳의 모델 이름을 적거나 에이전트의 모델을 바꾸세요.`,
      `The API key "${r.connection}" does not have ${r.model}. Say what the model is called there, or give the agent another one.`,
    ),
    quota: t(
      `API 키 "${r.connection}"의 한도를 다 썼습니다. 한도를 올리거나 앱 로그인으로 바꾼 뒤 이어 가세요. 한 일은 그대로 있습니다.`,
      `The API key "${r.connection}" has reached its limit. Raise it or change to the app's sign-in, then go on. Nothing that was done is lost.`,
    ),
  }),
  command: () => undefined,
};

export const wayOf = (r: Reach): Way => (r.connection ? key : login);

import { extension } from "./weir.mjs";

extension({
  async "agent:echo"({ system, prompt, schema, model, dir, write }) {
    const result = {
      title: "Echo",
      conclusion: prompt,
      body: prompt,
      decisions: [],
      risks: [],
      checks: [],
      files: [],
      questions: [],
      findings: [],
      verdict: "none",
    };
    return { result, session: null, tokens: 0 };
  },
});

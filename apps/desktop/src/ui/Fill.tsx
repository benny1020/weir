import { useState } from "react";
import { call, refresh, toast, useAction } from "../lib/core";
import type { Extension, Json } from "../lib/types";
import { t } from "../lib/words";
import { Button, Form, Labelled } from "./parts";

/** Whether an extension has everything it needs to be called. */
export const isFilled = (x: Extension) =>
  x.secrets.every((s) => s.saved) &&
  Object.entries(x.settings).every(([k, f]) => f.type === "secret" || !f.required || (x.values[k] ?? "") !== "");

/** An address that anybody on the way can read along with, but not one on this computer. */
const open = (url: string) => /^http:\/\/(?!(localhost|127\.0\.0\.1)(:|\/|$))/i.test(url);

/**
 * What is filled in once for a whole extension: its settings and its secrets. Every pipeline that uses it gets them.
 * `at` is an address that is likely the right one.
 */
export function Fill({ x, at, title }: { x: Extension; at?: string; title?: string }) {
  const start = { ...x.values, ...(at ? { url: at } : {}) };
  const [values, setValues] = useState<Record<string, Json>>(start),
    [secrets, setSecrets] = useState<Record<string, string>>({}),
    [plain, setPlain] = useState(false),
    [busy, run] = useAction();
  const fields = Object.fromEntries(Object.entries(x.settings).filter(([, f]) => f.type !== "secret")),
    some = Object.keys(fields).length > 0;
  if (!some && !x.secrets.length) return null;
  const url = String(values.url ?? ""),
    entered = Object.entries(secrets).filter(([, v]) => v),
    changed = entered.length > 0 || JSON.stringify(values) !== JSON.stringify(x.values);
  const save = () =>
    run(async () => {
      if (some) await call("extensions.settings", { name: x.name, values, plain });
      for (const [k, v] of entered) await call("secrets.set", { name: `${x.name}/${k}`, value: v });
      setSecrets({});
      refresh("extensions.", "secrets.", "repositories.");
      toast(t("저장했습니다. 비밀값은 키체인에 있습니다.", "Saved. Secrets are in the keychain."));
    });
  return (
    <section className="sect">
      <h3>{title ?? t("공통 설정", "Settings")}</h3>
      <p className="sub">
        {t(
          "한 번만 채우면 이 확장을 쓰는 모든 파이프라인에 적용됩니다.",
          "Filled in once, for every pipeline that uses this extension.",
        )}
      </p>
      {some && <Form fields={fields} value={values} onChange={setValues} secrets={[]} />}
      {open(url) && (
        <label className="check note wait">
          <input type="checkbox" checked={plain} onChange={(e) => setPlain(e.target.checked)} />
          {t(
            "http:// 주소는 토큰이 암호화되지 않은 채 지나갑니다. 사내망에서만 쓰는 주소가 맞습니다.",
            "With http:// the token travels where it can be read. This address is only used inside of our network.",
          )}
        </label>
      )}
      {x.secrets.map((s) => (
        <Labelled key={s.name} label={x.settings[s.name]?.title || s.name} help={x.settings[s.name]?.help}>
          <input
            type="password"
            autoComplete="off"
            value={secrets[s.name] ?? ""}
            placeholder={s.saved ? t("저장되어 있음", "Saved") : t("값을 넣으세요", "Enter the value")}
            onChange={(e) => setSecrets({ ...secrets, [s.name]: e.target.value })}
          />
        </Labelled>
      ))}
      <div>
        <Button busy={busy} disabled={!changed || (open(url) && !plain)} onClick={save}>
          {t("저장", "Save")}
        </Button>
      </div>
    </section>
  );
}

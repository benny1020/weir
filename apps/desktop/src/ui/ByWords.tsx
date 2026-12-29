import { toast, useCore } from "../lib/core";
import type { Json } from "../lib/types";
import { t } from "../lib/words";
import { Button } from "./parts";

/** Pipelines and agents are files, and there is a guide beside them that Claude Code and Codex read on their own. */
export function ByWords() {
  const { data } = useCore<Json>("overview");
  if (!data?.home) return null;
  const folder = String(data.home).replace(/^\/Users\/[^/]+/, "~"),
    command = `cd ${folder.replaceAll(" ", "\\ ")} && claude`;
  return (
    <div className="card col" style={{ padding: "12px 14px", gap: 8 }}>
      <span className="sub">
        {t(
          "말로 부탁해도 됩니다. 설정 폴더에서 Claude Code나 Codex를 열고 원하는 것을 말하면 파일을 쓰고 스스로 검사합니다.",
          "Or ask for it in words. Open Claude Code or Codex in the settings folder and say what you want. It writes the file and checks it.",
        )}
      </span>
      <div className="row">
        <code className="mono grow cut">{command}</code>
        <Button
          small
          onClick={() => {
            void navigator.clipboard.writeText(command);
            toast(t("복사했습니다", "Copied"));
          }}
        >
          {t("복사", "Copy")}
        </Button>
      </div>
    </div>
  );
}

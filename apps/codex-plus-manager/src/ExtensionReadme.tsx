import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { renderCodexPlusMarkdown } from "./extension-markdown.js";
import { t } from "./i18n";
import { errorText } from "./lib/utils";

type Readme = { markdown: string; assets: Record<string, string>; truncated: boolean };

export function ExtensionReadme({ scriptKey }: { scriptKey: string }) {
  const [content, setContent] = useState<{ html: string; truncated: boolean }>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setError("");
    setContent(undefined);
    void invoke<Readme>("extension_manager_readme", { key: scriptKey }).then((doc) => {
      if (active) setContent({ html: renderCodexPlusMarkdown(doc.markdown, { assets: doc.assets, localOnly: true }), truncated: doc.truncated });
    }).catch((failure) => {
      if (active) setError(errorText(failure));
    });
    return () => { active = false; };
  }, [scriptKey, attempt]);

  if (error && !content) return <div role="alert" className="field-hint">{error} <button type="button" onClick={() => setAttempt(attempt + 1)}>{t("重试")}</button></div>;
  if (!content) return <p role="status">{t("正在读取 README…")}</p>;
  if (!content.html) return <p>{t("这个拓展没有提供 README。")}</p>;
  return (
    <>
      {error ? <div role="alert" className="field-hint">{error}</div> : null}
      <div
        className="codex-plus-markdown"
        dangerouslySetInnerHTML={{ __html: content.html }}
        onClick={(event) => {
          const node = event.target as HTMLElement;
          const link = node.closest("a");
          if (link) {
            event.preventDefault();
            const anchor = link.dataset.codexPlusMdAnchor;
            if (anchor !== undefined) {
              event.currentTarget.querySelector(`#${CSS.escape(`codex-plus-md-${anchor}`)}`)?.scrollIntoView({ block: "nearest" });
            } else {
              setError("");
              void invoke<{ status: string; message: string }>("open_external_url", { url: link.href }).then((result) => {
                if (result.status === "failed") setError(result.message);
              }, (failure) => setError(errorText(failure)));
            }
          }
        }}
      />
      {content.truncated ? <p>{t("README 过长，仅显示部分内容。")}</p> : null}
    </>
  );
}

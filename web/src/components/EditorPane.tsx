import { useEffect, useMemo, useState } from "react";
import CodeMirror from "@uiw/react-codemirror";
import { markdown } from "@codemirror/lang-markdown";
import { EditorView } from "@codemirror/view";
import { marked } from "marked";
import DOMPurify from "dompurify";
import type { ChapterDetail } from "../types";

type Props = {
  chapter: ChapterDetail | null;
  loading?: boolean;
  mode: "edit" | "preview";
  draft: string;
  title: string;
  saving?: boolean;
  onModeChange: (mode: "edit" | "preview") => void;
  onDraftChange: (value: string) => void;
  onTitleChange: (value: string) => void;
  onSaveDraft: () => void;
  onCommit: () => void;
};

function useIsDark() {
  const [dark, setDark] = useState(
    () => document.documentElement.getAttribute("data-theme") === "dark",
  );
  useEffect(() => {
    const obs = new MutationObserver(() => {
      setDark(document.documentElement.getAttribute("data-theme") === "dark");
    });
    obs.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => obs.disconnect();
  }, []);
  return dark;
}

const editorTheme = EditorView.theme({
  "&": {
    backgroundColor: "transparent",
    height: "100%",
  },
  ".cm-content": {
    caretColor: "var(--text)",
  },
  "&.cm-focused .cm-cursor": {
    borderLeftColor: "var(--accent)",
  },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": {
    backgroundColor: "var(--accent-soft)",
  },
  ".cm-activeLine": {
    backgroundColor: "color-mix(in srgb, var(--accent) 6%, transparent)",
  },
  ".cm-gutters": {
    backgroundColor: "transparent",
    border: "none",
  },
});

export function EditorPane({
  chapter,
  loading,
  mode,
  draft,
  title,
  saving,
  onModeChange,
  onDraftChange,
  onTitleChange,
  onSaveDraft,
  onCommit,
}: Props) {
  const isDark = useIsDark();
  const wordCount = useMemo(() => [...draft].length, [draft]);
  const html = useMemo(() => {
    if (mode !== "preview") return "";
    const raw = marked.parse(draft, { async: false }) as string;
    return DOMPurify.sanitize(raw);
  }, [draft, mode]);

  const extensions = useMemo(
    () => [markdown(), EditorView.lineWrapping, editorTheme],
    [],
  );

  if (loading) {
    return (
      <div className="center-pane">
        <div className="empty-state">
          <p>加载章节…</p>
        </div>
      </div>
    );
  }

  if (!chapter) {
    return (
      <div className="center-pane">
        <div className="empty-state">
          <h2>选择一章开始写作</h2>
          <p>从左侧大纲打开章节，或在下方与 Agent 对话生成正文。</p>
        </div>
      </div>
    );
  }

  return (
    <div className="center-pane">
      <div className="editor-toolbar">
        <input
          value={title}
          onChange={(e) => onTitleChange(e.target.value)}
          aria-label="章节标题"
          style={{ flex: 1, maxWidth: 320 }}
        />
        <button
          type="button"
          className={mode === "edit" ? "active" : "ghost"}
          onClick={() => onModeChange("edit")}
        >
          编辑
        </button>
        <button
          type="button"
          className={mode === "preview" ? "active" : "ghost"}
          onClick={() => onModeChange("preview")}
        >
          预览
        </button>
        <button type="button" onClick={onSaveDraft} disabled={saving}>
          保存草稿
        </button>
        <button type="button" className="primary" onClick={onCommit} disabled={saving}>
          入库
        </button>
        <span className="meta">{wordCount} 字</span>
      </div>
      <div className="editor-body">
        {mode === "edit" ? (
          <CodeMirror
            value={draft}
            height="100%"
            theme={isDark ? "dark" : "light"}
            extensions={extensions}
            onChange={onDraftChange}
            basicSetup={{
              lineNumbers: false,
              foldGutter: false,
              highlightActiveLine: true,
            }}
          />
        ) : (
          <div
            className="preview-pane"
            dangerouslySetInnerHTML={{ __html: html }}
          />
        )}
      </div>
    </div>
  );
}

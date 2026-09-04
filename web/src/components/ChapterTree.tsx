import { Link } from "react-router-dom";
import type { ChapterListItem, OutlineTree } from "../types";

type Props = {
  tree: OutlineTree | null;
  chapters: ChapterListItem[];
  activeChapterId?: string;
  onSelectChapter: (
    id: string,
    chapterNo?: number,
    bodyChapterId?: string | null,
  ) => void;
  onOpenLore: () => void;
  onOpenCharacters: () => void;
};

export function ChapterTree({
  tree,
  chapters,
  activeChapterId,
  onSelectChapter,
  onOpenLore,
  onOpenCharacters,
}: Props) {
  return (
    <div>
      <p className="rail-section-title">筛选</p>
      <div className="filter-links">
        <button type="button" className="ghost" onClick={onOpenLore}>
          设定 / 世界观
        </button>
        <button type="button" className="ghost" onClick={onOpenCharacters}>
          角色
        </button>
      </div>

      <p className="rail-section-title">大纲</p>
      {tree && tree.volumes.length > 0 ? (
        <ul className="chapter-tree">
          {tree.volumes.map((vol) => (
            <li key={vol.id} className="volume">
              <div className="volume-title">
                卷{vol.volume_no} · {vol.title || "未命名"}
              </div>
              <ul className="chapter-tree">
                {vol.chapters.map((ch) => (
                  <li key={ch.id}>
                    <ChapterButton
                      title={ch.title}
                      chapterNo={ch.chapter_no}
                      light={ch.status_light}
                      active={
                        activeChapterId === ch.body_chapter_id ||
                        activeChapterId === ch.id
                      }
                      onClick={() =>
                        onSelectChapter(ch.id, ch.chapter_no, ch.body_chapter_id)
                      }
                    />
                  </li>
                ))}
              </ul>
            </li>
          ))}
          {tree.orphan_chapters.length > 0 && (
            <li className="volume">
              <div className="volume-title">其他章节</div>
              <ul className="chapter-tree">
                {tree.orphan_chapters.map((ch) => (
                  <li key={ch.id}>
                    <ChapterButton
                      title={ch.title}
                      chapterNo={ch.chapter_no}
                      light={ch.status_light}
                      active={
                        activeChapterId === ch.body_chapter_id ||
                        activeChapterId === ch.id
                      }
                      onClick={() =>
                        onSelectChapter(ch.id, ch.chapter_no, ch.body_chapter_id)
                      }
                    />
                  </li>
                ))}
              </ul>
            </li>
          )}
        </ul>
      ) : chapters.length > 0 ? (
        <ul className="chapter-tree">
          {chapters.map((ch) => (
            <li key={ch.id}>
              <ChapterButton
                title={ch.title}
                chapterNo={ch.chapter_no}
                light={
                  ch.status === "committed"
                    ? "green"
                    : ch.word_count > 0
                      ? "yellow"
                      : "grey"
                }
                active={activeChapterId === ch.id}
                onClick={() => onSelectChapter(ch.id, ch.chapter_no)}
              />
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">暂无章节。请先打开项目或生成大纲。</p>
      )}

      <p className="rail-section-title" style={{ marginTop: "var(--space-4)" }}>
        快捷
      </p>
      <div className="filter-links">
        <Link to="/admin/db">项目数据库</Link>
        <Link to="/admin/settings">LLM 设置</Link>
      </div>
    </div>
  );
}

function ChapterButton({
  title,
  chapterNo,
  light,
  active,
  onClick,
}: {
  title: string;
  chapterNo: number;
  light?: string;
  active?: boolean;
  onClick: () => void;
}) {
  const cls = light === "green" || light === "yellow" || light === "grey" ? light : "grey";
  return (
    <button
      type="button"
      className={`chapter-item${active ? " active" : ""}`}
      onClick={onClick}
    >
      <span className={`status-light ${cls}`} />
      <span>
        第{chapterNo}章 {title || "未命名"}
      </span>
    </button>
  );
}

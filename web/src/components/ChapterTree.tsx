import { Link } from "react-router-dom";
import type { ChapterListItem, OutlineTree } from "../types";

type Props = {
  tree: OutlineTree | null;
  chapters: ChapterListItem[];
  activeChapterId?: string;
  resolveBodyId: (
    outlineId: string,
    chapterNo?: number,
    bodyChapterId?: string | null,
  ) => string;
  onOpenLore: () => void;
  onOpenCharacters: () => void;
  onNavigated?: () => void;
};

export function ChapterTree({
  tree,
  chapters,
  activeChapterId,
  resolveBodyId,
  onOpenLore,
  onOpenCharacters,
  onNavigated,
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
                {vol.chapters.map((ch) => {
                  const href = `/write/${encodeURIComponent(
                    resolveBodyId(ch.id, ch.chapter_no, ch.body_chapter_id),
                  )}`;
                  return (
                    <li key={ch.id}>
                      <ChapterLink
                        to={href}
                        title={ch.title}
                        chapterNo={ch.chapter_no}
                        light={ch.status_light}
                        active={
                          activeChapterId === ch.body_chapter_id ||
                          activeChapterId === ch.id
                        }
                        onClick={onNavigated}
                      />
                    </li>
                  );
                })}
              </ul>
            </li>
          ))}
          {tree.orphan_chapters.length > 0 && (
            <li className="volume">
              <div className="volume-title">其他章节</div>
              <ul className="chapter-tree">
                {tree.orphan_chapters.map((ch) => {
                  const href = `/write/${encodeURIComponent(
                    resolveBodyId(ch.id, ch.chapter_no, ch.body_chapter_id),
                  )}`;
                  return (
                    <li key={ch.id}>
                      <ChapterLink
                        to={href}
                        title={ch.title}
                        chapterNo={ch.chapter_no}
                        light={ch.status_light}
                        active={
                          activeChapterId === ch.body_chapter_id ||
                          activeChapterId === ch.id
                        }
                        onClick={onNavigated}
                      />
                    </li>
                  );
                })}
              </ul>
            </li>
          )}
        </ul>
      ) : chapters.length > 0 ? (
        <ul className="chapter-tree">
          {chapters.map((ch) => (
            <li key={ch.id}>
              <ChapterLink
                to={`/write/${encodeURIComponent(ch.id)}`}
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
                onClick={onNavigated}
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

function ChapterLink({
  to,
  title,
  chapterNo,
  light,
  active,
  onClick,
}: {
  to: string;
  title: string;
  chapterNo: number;
  light?: string;
  active?: boolean;
  onClick?: () => void;
}) {
  const cls =
    light === "green" || light === "yellow" || light === "grey" ? light : "grey";
  return (
    <Link
      to={to}
      className={`chapter-item${active ? " active" : ""}`}
      onClick={onClick}
    >
      <span className={`status-light ${cls}`} />
      <span>
        第{chapterNo}章 {title || "未命名"}
      </span>
    </Link>
  );
}

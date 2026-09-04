import { NavLink } from "react-router-dom";
import type { Meta } from "../types";

type Props = {
  meta: Meta | null;
  healthOk: boolean | null;
  mode: "write" | "admin";
  theme: "light" | "dark";
  onToggleTheme: () => void;
  onToggleLeft?: () => void;
  onToggleRight?: () => void;
  showRailToggles?: boolean;
};

export function Topbar({
  meta,
  healthOk,
  mode,
  theme,
  onToggleTheme,
  onToggleLeft,
  onToggleRight,
  showRailToggles,
}: Props) {
  return (
    <header className="topbar">
      {showRailToggles && (
        <button type="button" className="rail-toggle ghost" onClick={onToggleLeft} aria-label="大纲">
          大纲
        </button>
      )}
      <div className="topbar-brand">虚静</div>
      <div className="topbar-project" title={meta?.project || undefined}>
        {meta?.project || "未打开项目"}
      </div>
      <div className="topbar-spacer" />
      <nav className="topbar-mode" aria-label="模式切换">
        <NavLink to="/write" className={mode === "write" ? "active" : undefined}>
          写作
        </NavLink>
        <NavLink to="/admin" className={mode === "admin" ? "active" : undefined}>
          管理
        </NavLink>
      </nav>
      <button type="button" className="ghost" onClick={onToggleTheme} aria-label="切换主题">
        {theme === "light" ? "深色" : "浅色"}
      </button>
      <span className={`status-dot ${healthOk === true ? "ok" : healthOk === false ? "err" : ""}`} />
      <span className="status-label">
        {healthOk === true ? "在线" : healthOk === false ? "离线" : "…"}
      </span>
      {showRailToggles && (
        <button type="button" className="rail-toggle ghost" onClick={onToggleRight} aria-label="提案">
          提案
        </button>
      )}
    </header>
  );
}

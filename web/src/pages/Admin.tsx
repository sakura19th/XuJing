import { NavLink, Outlet } from "react-router-dom";

const LINKS = [
  { to: "/admin/crafts", label: "全局技法" },
  { to: "/admin/db", label: "项目数据库" },
  { to: "/admin/sessions", label: "会话" },
  { to: "/admin/extract", label: "技法提取" },
  { to: "/admin/compare", label: "模型对照" },
  { to: "/admin/settings", label: "LLM 设置" },
  { to: "/admin/security", label: "安全" },
];

export function Admin() {
  return (
    <div className="admin-shell">
      <nav className="admin-nav" aria-label="管理导航">
        {LINKS.map((l) => (
          <NavLink
            key={l.to}
            to={l.to}
            className={({ isActive }) => (isActive ? "active" : undefined)}
          >
            {l.label}
          </NavLink>
        ))}
      </nav>
      <main className="admin-content">
        <Outlet />
      </main>
    </div>
  );
}

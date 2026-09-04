import { useEffect, useState } from "react";
import {
  Navigate,
  Route,
  Routes,
  useLocation,
} from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api/client";
import { Topbar } from "./components/Topbar";
import { WriteDesk } from "./pages/WriteDesk";
import { Admin } from "./pages/Admin";
import { AdminCrafts } from "./admin/Crafts";
import { AdminDb } from "./admin/Db";
import { AdminSessions } from "./admin/Sessions";
import { AdminExtract } from "./admin/Extract";
import { AdminCompare } from "./admin/Compare";
import { AdminSettings } from "./admin/Settings";
import { AdminSecurity } from "./admin/Security";
import "./styles/app.css";

const THEME_KEY = "xujing.theme";

function useTheme() {
  const [theme, setTheme] = useState<"light" | "dark">(() => {
    const saved = localStorage.getItem(THEME_KEY);
    if (saved === "dark" || saved === "light") return saved;
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  });

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem(THEME_KEY, theme);
  }, [theme]);

  return {
    theme,
    toggle: () => setTheme((t) => (t === "light" ? "dark" : "light")),
  };
}

export default function App() {
  const { theme, toggle } = useTheme();
  const location = useLocation();
  const mode = location.pathname.startsWith("/admin") ? "admin" : "write";
  const [leftOpen, setLeftOpen] = useState(false);
  const [rightOpen, setRightOpen] = useState(false);

  const metaQ = useQuery({
    queryKey: ["meta"],
    queryFn: () => api.meta(),
    retry: 1,
  });
  const healthQ = useQuery({
    queryKey: ["health"],
    queryFn: () => api.health(),
    refetchInterval: 20_000,
    retry: 1,
  });

  return (
    <div className="app-shell">
      <Topbar
        meta={metaQ.data ?? null}
        healthOk={healthQ.isError ? false : healthQ.data?.ok ?? null}
        mode={mode}
        theme={theme}
        onToggleTheme={toggle}
        showRailToggles={mode === "write"}
        onToggleLeft={() => {
          setLeftOpen((v) => !v);
          setRightOpen(false);
        }}
        onToggleRight={() => {
          setRightOpen((v) => !v);
          setLeftOpen(false);
        }}
      />
      <Routes>
        <Route path="/" element={<Navigate to="/write" replace />} />
        <Route
          path="/write/:chapterId?"
          element={
            <WriteDesk
              leftOpen={leftOpen}
              rightOpen={rightOpen}
              onCloseDrawers={() => {
                setLeftOpen(false);
                setRightOpen(false);
              }}
            />
          }
        />
        <Route path="/admin" element={<Admin />}>
          <Route index element={<Navigate to="crafts" replace />} />
          <Route path="crafts" element={<AdminCrafts />} />
          <Route path="db" element={<AdminDb />} />
          <Route path="sessions" element={<AdminSessions />} />
          <Route path="extract" element={<AdminExtract />} />
          <Route path="compare" element={<AdminCompare />} />
          <Route path="settings" element={<AdminSettings />} />
          <Route path="security" element={<AdminSecurity />} />
        </Route>
        <Route path="*" element={<Navigate to="/write" replace />} />
      </Routes>
    </div>
  );
}

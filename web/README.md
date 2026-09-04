# @xujing/web

虚静写作台前端（Vite + React 19 + TypeScript）。

## 开发

```bash
pnpm --dir web install
pnpm --dir web dev
```

默认代理 `/api` → `http://127.0.0.1:7878`（`@xujing/server`）。

## 构建

```bash
pnpm --dir web build
```

产物输出到 `web/dist/`，由 `@xujing/server` 静态托管。

## 路由

- `/write` — 写作台
- `/admin/*` — 管理（技法 / 数据库 / 会话 / 设置等）

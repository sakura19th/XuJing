# 虚静 Web UI

Vite + React + TypeScript 三栏扁平查看端。

## 开发

```bash
# 终端 1：后端
xujing serve --project <你的项目路径>

# 终端 2：前端热更新（代理 /api → 7878）
cd web
npm install
npm run dev
```

## 发布构建

```bash
cd web
npm install
npm run build
```

产物输出到 `crates/xujing-web/static/`，之后只需 `xujing serve`。

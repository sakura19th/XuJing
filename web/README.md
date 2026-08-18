# 虚静 Web UI

Vite + React + TypeScript 三栏查看端。默认后端 `http://127.0.0.1:7878`（请勿暴露公网：API 无鉴权）。

可浏览世界库与会话、阅读章节、空闲时编辑白名单表（大纲结构表只读）、改设置、跑模型对照台、浏览/提取全局技法。CLI 持锁时项目写接口返回 403；全局技法不依赖 ProjectLock。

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

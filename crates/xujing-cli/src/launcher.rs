//! 虚静图形启动器（egui/eframe）：面向不熟悉终端的用户。
//!
//! 作为 `xujing` 的一个模式（默认无参数即进入）。「继续写作 / 网页查看 / 新建」会以
//! 子进程方式重新调用当前 exe 的 `run` / `serve` / `init` 子命令；「模型设置」直接读写
//! 全局 `~/.xujing/llm.toml`（复用 xujing-core 的 `LlmSection`）。

use eframe::egui;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use xujing_core::{load_llm_config_at, save_llm_config, LlmProfile, LlmSection};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 思考强度选项（0=不设置；1..3 = low/medium/high，写入 `extra_body.reasoning_effort`）。
const REASONING_OPTIONS: &[&str] = &["无", "low", "medium", "high"];

/// 面向写作的 Agent 路由键与中文标签。
const AGENTS: &[(&str, &str)] = &[
    ("main", "主叙事"),
    ("worldbuild", "建设定"),
    ("outline", "大纲"),
    ("body", "正文"),
    ("maintain", "库维护"),
    ("character", "人物"),
    ("shuangdian", "爽点"),
    ("editor", "编辑审定"),
    ("polish", "润色"),
    ("drive", "正文驱动"),
];

/// 次级路由（审计 / 提取 / Goal / 对照），收进可折叠区。
const ADVANCED_ROUTING: &[(&str, &str)] = &[
    ("drive_prose", "Drive 正文"),
    ("body_audit", "正文审计"),
    ("drive_beats_audit", "细纲审计"),
    ("outline_audit", "大纲审计"),
    ("worldbuild_audit", "建设定审计"),
    ("maintain_audit", "库维护审计"),
    ("editor_audit", "编辑审计"),
    ("extract_chunk", "提取·切段"),
    ("extract_merge", "提取·合并"),
    ("extract_audit", "提取·审计"),
    ("extract_revise", "提取·修订"),
    ("goal", "目标编排"),
    ("model_compare_audit", "模型对照审计"),
];

/// 打开图形启动器窗口；阻塞直到窗口关闭。
pub fn run_launcher() -> eframe::Result {
    #[cfg(windows)]
    hide_console_window();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("虚静")
            .with_inner_size([540.0, 500.0])
            .with_min_inner_size([460.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "虚静",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// 双点 exe 时 Windows 会先给控制台子系统进程建一个黑窗口；GUI 模式下把它藏掉。
/// 仅当自己是控制台里唯一进程（＝双击启动）时才隐藏，避免把用户的终端窗口藏掉。
#[cfg(windows)]
fn hide_console_window() {
    use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe {
        let mut procs = [0u32; 2];
        if GetConsoleProcessList(procs.as_mut_ptr(), 2) != 1 {
            return;
        }
        let hwnd = GetConsoleWindow();
        if hwnd != std::ptr::null_mut() {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

struct App {
    project_dir: String,
    port: String,
    status: String,
    serve_child: Option<Child>,
    // serve spawn 后的启动观察窗：满 1.2s 仍未退出视为启动成功，替代 UI 线程 sleep
    serve_started: Option<std::time::Instant>,
    show_settings: bool,
    llm: LlmSection,
    settings_status: String,
    // 添加模型表单
    add_base_url: String,
    add_api_key: String,
    add_model_id: String,
    add_name: String,
    add_temperature: String,
    add_reasoning: usize,
    fetched_models: Vec<String>,
    fetch_status: String,
    fetch_rx: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    // 代理
    use_proxy: bool,
    proxy_url: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_cjk_font(&cc.egui_ctx);
        let state = load_state();
        let llm = load_llm_config_at(&llm_path(), None).unwrap_or_else(|_| LlmSection::default());
        let use_proxy = !llm.http_proxy.is_empty();
        let proxy_url = if use_proxy {
            llm.http_proxy.clone()
        } else {
            "http://127.0.0.1:7890".into()
        };
        Self {
            project_dir: state.project_dir,
            port: state.port,
            status: "就绪。请先选择或新建一个小说目录。".into(),
            serve_child: None,
            serve_started: None,
            show_settings: false,
            llm,
            settings_status: String::new(),
            add_base_url: String::new(),
            add_api_key: String::new(),
            add_model_id: String::new(),
            add_name: String::new(),
            add_temperature: String::new(),
            add_reasoning: 0,
            fetched_models: Vec::new(),
            fetch_status: String::new(),
            fetch_rx: None,
            use_proxy,
            proxy_url,
        }
    }

    fn self_exe() -> PathBuf {
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("xujing.exe"))
    }

    fn profile_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.llm.profiles.keys().cloned().collect();
        v.sort();
        v
    }

    fn persist_llm(&mut self) {
        match save_llm_config(&self.llm) {
            Ok(()) => self.settings_status = "已保存到 llm.toml".into(),
            Err(e) => self.settings_status = format!("保存配置失败：{e}"),
        }
    }

    fn persist(&self) {
        let path = state_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let st = LauncherState {
            project_dir: self.project_dir.clone(),
            port: parse_web_port(&self.port)
                .map(|p| p.to_string())
                .unwrap_or_else(|_| default_port()),
        };
        if let Ok(text) = serde_json::to_string_pretty(&st) {
            let _ = std::fs::write(path, text);
        }
    }

    fn pick_project(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("选择小说目录")
            .pick_folder()
        {
            self.project_dir = folder.to_string_lossy().to_string();
            self.persist();
            self.status = format!("已选择：{}", folder.display());
        }
    }

    fn new_project(&mut self) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title("选择或新建小说文件夹")
            .pick_folder()
        else {
            return;
        };
        let name = folder
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "我的小说".into());
        let folder_str = folder.to_string_lossy().to_string();

        let exe = Self::self_exe();
        let out = Command::new(&exe)
            .args(["init", "--name", name.as_str(), "--path", folder_str.as_str()])
            .output();
        match out {
            Ok(o) if o.status.success() => {
                self.project_dir = folder_str;
                self.persist();
                self.status = format!("已创建小说「{name}」于 {}", folder.display());
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                let msg = if err.is_empty() {
                    String::from_utf8_lossy(&o.stdout).trim().to_string()
                } else {
                    err
                };
                self.status = format!("创建失败：{msg}");
            }
            Err(e) => self.status = format!("创建失败：{e}"),
        }
    }

    fn start_writing(&mut self) {
        let dir = self.project_dir.trim().to_string();
        if dir.is_empty() {
            self.status = "请先选择或新建一个小说目录。".into();
            return;
        }
        self.persist();
        let exe = Self::self_exe();
        let mut cmd = Command::new(&exe);
        cmd.args(["run", "--project", dir.as_str()]);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NEW_CONSOLE);
        match cmd.spawn() {
            Ok(_) => self.status = "已启动写作（TUI）。".into(),
            Err(e) => self.status = format!("启动失败：{e}"),
        }
    }

    fn toggle_web(&mut self) {
        if self.serve_child.is_some() {
            if let Some(mut child) = self.serve_child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.serve_started = None;
            self.status = "网页已停止。".into();
            return;
        }

        let dir = self.project_dir.trim().to_string();
        if dir.is_empty() {
            self.status = "请先选择或新建一个小说目录。".into();
            return;
        }
        let port = match parse_web_port(&self.port) {
            Ok(p) => p,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        self.port = port.to_string();
        self.persist();

        let log = state_dir().join("serve.log");
        let logf = match std::fs::File::create(&log) {
            Ok(f) => f,
            Err(e) => {
                self.status = format!("无法写日志文件 {}：{e}", log.display());
                return;
            }
        };
        let Ok(logf2) = logf.try_clone() else {
            self.status = "无法复制日志句柄".into();
            return;
        };

        let exe = Self::self_exe();
        let mut cmd = Command::new(&exe);
        cmd.args([
            "serve",
            "--project",
            dir.as_str(),
            "--host",
            "127.0.0.1",
            "--port",
            self.port.as_str(),
        ]);
        cmd.stdout(Stdio::from(logf2));
        cmd.stderr(Stdio::from(logf));
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        match cmd.spawn() {
            Ok(child) => {
                self.serve_child = Some(child);
                self.serve_started = Some(std::time::Instant::now());
                let url = format!("http://127.0.0.1:{port}");
                open_browser(&url);
                self.status = format!("网页已启动：{url}（点「停止网页」可关闭）");
            }
            Err(e) => self.status = format!("启动失败：{e}"),
        }
    }

    /// serve 启动观察窗到期检查：早期退出（端口占用等）报错，否则确认启动成功。
    fn check_serve_startup(&mut self) {
        let Some(started) = self.serve_started else { return };
        if started.elapsed() < std::time::Duration::from_millis(1200) {
            return;
        }
        self.serve_started = None;
        let exited = self
            .serve_child
            .as_mut()
            .and_then(|c| c.try_wait().ok().flatten());
        if let Some(status) = exited {
            if !status.success() {
                self.serve_child = None;
                let log = state_dir().join("serve.log");
                self.status = format!(
                    "网页启动失败（退出码 {:?}），详见 {}",
                    status.code(),
                    log.display()
                );
            }
        }
    }

    // ---------- 模型设置 ----------

    fn delete_profile(&mut self, name: &str) {
        self.llm.profiles.remove(name);
        if self.llm.default == name {
            self.llm.default = self
                .profile_names()
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        for v in self.llm.routing.values_mut() {
            if *v == name {
                *v = String::new();
            }
        }
        self.persist_llm();
    }

    fn start_fetch_models(&mut self) {
        let base_url = self.add_base_url.clone();
        let api_key = self.add_api_key.clone();
        let proxy = if self.use_proxy {
            Some(self.proxy_url.clone())
        } else {
            None
        };
        self.fetch_status = "正在获取…".into();
        let (tx, rx) = std::sync::mpsc::channel();
        self.fetch_rx = Some(rx);
        tokio::spawn(async move {
            let res = fetch_models_async(&base_url, &api_key, proxy.as_deref()).await;
            let _ = tx.send(res);
        });
    }

    fn poll_fetch(&mut self) {
        let Some(rx) = &self.fetch_rx else { return };
        match rx.try_recv() {
            Ok(Ok(ids)) => {
                self.fetch_status = format!("获取到 {} 个模型", ids.len());
                self.fetched_models = ids;
                if self.add_model_id.is_empty() && self.fetched_models.len() == 1 {
                    self.add_model_id = self.fetched_models[0].clone();
                }
                self.fetch_rx = None;
            }
            Ok(Err(e)) => {
                self.fetch_status = format!("获取失败：{e}");
                self.fetch_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.fetch_rx = None;
            }
        }
    }

    fn add_profile_from_form(&mut self) {
        if self.add_base_url.trim().is_empty() {
            self.settings_status = "请填写接口地址 base_url".into();
            return;
        }
        let model_id = self.add_model_id.trim().to_string();
        if model_id.is_empty() {
            self.settings_status = "请填写或选择模型名".into();
            return;
        }
        let name = {
            let n = self.add_name.trim().to_string();
            if n.is_empty() {
                model_id.clone()
            } else {
                n
            }
        };
        if self.llm.profiles.contains_key(&name) {
            self.settings_status = format!("模型名「{name}」已存在，请换一个名称");
            return;
        }
        let temperature = {
            let t = self.add_temperature.trim();
            if t.is_empty() {
                None
            } else {
                match t.parse::<f64>() {
                    Ok(v) if (0.0..=2.0).contains(&v) => Some(v),
                    _ => {
                        self.settings_status = "温度须在 0..=2 之间".into();
                        return;
                    }
                }
            }
        };
        let extra_body = match self.add_reasoning {
            0 => None,
            n => {
                let mut m = toml::Table::new();
                m.insert(
                    "reasoning_effort".to_string(),
                    toml::Value::String(REASONING_OPTIONS[n].to_string()),
                );
                Some(toml::Value::Table(m))
            }
        };
        let profile = LlmProfile {
            provider: "openai_compatible".into(),
            model: model_id,
            base_url: self.add_base_url.trim().to_string(),
            api_key: self.add_api_key.trim().to_string(),
            temperature,
            extra_body,
        };
        self.llm.profiles.insert(name.clone(), profile);
        self.add_model_id.clear();
        self.add_name.clear();
        self.add_temperature.clear();
        self.add_reasoning = 0;
        self.persist_llm();
        self.settings_status = format!("已添加模型「{name}」");
    }

    fn default_model_ui(&mut self, ui: &mut egui::Ui) {
        let names = self.profile_names();
        let current = self.llm.default.clone();
        ui.horizontal(|ui| {
            ui.label("默认模型：");
            egui::ComboBox::from_id_source("default_model")
                .selected_text(if current.is_empty() { "(无)".to_string() } else { current.clone() })
                .show_ui(ui, |ui| {
                    for n in &names {
                        if ui.selectable_label(current == *n, n).clicked() {
                            self.llm.default = n.clone();
                            self.persist_llm();
                        }
                    }
                });
        });
    }

    fn profiles_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("模型列表");
        let names = self.profile_names();
        for name in &names {
            let info = self
                .llm
                .profiles
                .get(name)
                .map(|p| format!("{}  ·  {}", p.model, p.base_url))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(format!("{name}  ·  {info}"));
                if ui.button("删除").clicked() {
                    self.delete_profile(name);
                }
            });
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("＋ 添加模型（从接口拉取或手填）")
            .default_open(false)
            .show(ui, |ui| {
                self.add_model_ui(ui);
            });
    }

    fn add_model_ui(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("add_model_grid")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("接口地址 base_url");
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_base_url)
                        .hint_text("https://api.openai.com/v1")
                        .desired_width(320.0),
                );
                ui.end_row();
                ui.label("API Key");
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_api_key)
                        .password(true)
                        .hint_text("sk-...")
                        .desired_width(320.0),
                );
                ui.end_row();
            });

        ui.horizontal(|ui| {
            if ui.button("获取模型列表").clicked() {
                self.start_fetch_models();
            }
            ui.label(&self.fetch_status);
        });

        if !self.fetched_models.is_empty() {
            ui.horizontal(|ui| {
                ui.label("从列表选择：");
                let selected = if self.add_model_id.is_empty() {
                    "选择模型".to_string()
                } else {
                    self.add_model_id.clone()
                };
                egui::ComboBox::from_id_source("fetched_models")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for m in &self.fetched_models {
                            if ui.selectable_label(self.add_model_id == *m, m).clicked() {
                                self.add_model_id = m.clone();
                            }
                        }
                    });
            });
        }

        egui::Grid::new("add_model_fields")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("模型名 model");
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_model_id)
                        .hint_text("gpt-4o-mini")
                        .desired_width(320.0),
                );
                ui.end_row();
                ui.label("名称（可留空=模型名）");
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_name)
                        .hint_text("如：写作主力 / 审计")
                        .desired_width(320.0),
                );
                ui.end_row();
                ui.label("温度（可空，0..=2）");
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_temperature)
                        .hint_text("0.7")
                        .desired_width(320.0),
                );
                ui.end_row();
                ui.label("思考强度");
                egui::ComboBox::from_id_source("reasoning")
                    .selected_text(REASONING_OPTIONS[self.add_reasoning])
                    .show_ui(ui, |ui| {
                        for (i, r) in REASONING_OPTIONS.iter().enumerate() {
                            if ui.selectable_label(self.add_reasoning == i, *r).clicked() {
                                self.add_reasoning = i;
                            }
                        }
                    });
                ui.end_row();
            });

        if ui.button("保存此模型").clicked() {
            self.add_profile_from_form();
        }
    }

    fn routing_combo(&mut self, ui: &mut egui::Ui, key: &str, label: &str, names: &[String]) {
        let current = self.llm.routing.get(key).cloned().unwrap_or_default();
        let display = if current.is_empty() {
            "跟随默认".to_string()
        } else {
            current.clone()
        };
        ui.horizontal(|ui| {
            ui.label(label);
            egui::ComboBox::from_id_source(format!("route_{key}"))
                .selected_text(display)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_empty(), "跟随默认").clicked() {
                        self.llm.routing.insert(key.to_string(), String::new());
                        self.persist_llm();
                    }
                    for n in names {
                        if ui.selectable_label(current == *n, n).clicked() {
                            self.llm.routing.insert(key.to_string(), n.clone());
                            self.persist_llm();
                        }
                    }
                });
        });
    }

    fn routing_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Agent 模型路由（不指定＝跟随默认）");
        let names = self.profile_names();
        for &(key, label) in AGENTS {
            self.routing_combo(ui, key, label, &names);
        }
        egui::CollapsingHeader::new("高级路由（审计 / 提取 / Goal / 对照）")
            .default_open(false)
            .show(ui, |ui| {
                for &(key, label) in ADVANCED_ROUTING {
                    self.routing_combo(ui, key, label, &names);
                }
            });
    }

    fn proxy_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("代理");
        ui.horizontal(|ui| {
            if ui.checkbox(&mut self.use_proxy, "使用 HTTP 代理").changed() {
                if !self.use_proxy {
                    self.llm.http_proxy = String::new();
                    self.persist_llm();
                }
            }
        });
        if self.use_proxy {
            ui.horizontal(|ui| {
                ui.label("代理地址：");
                ui.add(egui::TextEdit::singleline(&mut self.proxy_url).desired_width(260.0));
                if ui.button("保存").clicked() {
                    self.llm.http_proxy = self.proxy_url.trim().to_string();
                    self.persist_llm();
                }
            });
        }
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        egui::Window::new("模型设置")
            .open(&mut open)
            .default_width(620.0)
            .default_height(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.default_model_ui(ui);
                    ui.separator();
                    self.profiles_ui(ui);
                    ui.separator();
                    self.routing_ui(ui);
                    ui.separator();
                    self.proxy_ui(ui);
                    ui.separator();
                    ui.label(&self.settings_status);
                });
            });
        self.show_settings = open;
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_fetch();
        self.check_serve_startup();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("虚静");
            ui.label("AI 交互式小说引擎 · 图形启动器");
            ui.separator();

            ui.horizontal(|ui| {
                ui.label("小说目录：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.project_dir)
                        .hint_text("选择或新建一个目录")
                        .desired_width(240.0),
                );
                if ui.button("浏览…").clicked() {
                    self.pick_project();
                }
                if ui.button("＋ 新建").clicked() {
                    self.new_project();
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("✍ 继续写作（TUI）").clicked() {
                    self.start_writing();
                }
                let web_label = if self.serve_child.is_some() {
                    "■ 停止网页"
                } else {
                    "🌐 网页查看"
                };
                if ui.button(web_label).clicked() {
                    self.toggle_web();
                }
                if ui.button("⚙ 模型设置").clicked() {
                    self.show_settings = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("网页端口：");
                ui.add(egui::TextEdit::singleline(&mut self.port).desired_width(80.0));
                ui.label("（默认 7878）");
            });

            ui.separator();
            ui.label(&self.status);
        });

        self.settings_ui(ctx);

        // 拉模型列表 / serve 启动观察期：定时请求重绘，结果到达不依赖鼠标键盘输入
        if self.fetch_rx.is_some() || self.serve_started.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

impl Drop for App {
    /// 窗口关闭时带走 serve 子进程，避免留下不可见的后台进程占住端口。
    fn drop(&mut self) {
        if let Some(mut child) = self.serve_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// ---------- 模型列表拉取（异步 reqwest，复用现有运行时） ----------

async fn fetch_models_async(
    base_url: &str,
    api_key: &str,
    proxy: Option<&str>,
) -> Result<Vec<String>, String> {
    let base = base_url.trim().trim_end_matches('/');
    let url = format!("{base}/models");

    let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15));
    if let Some(p) = proxy.filter(|p| !p.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(p).map_err(|e| format!("代理配置无效：{e}"))?);
    }
    let client = builder.build().map_err(|e| e.to_string())?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| format!("请求失败：{e}"))?;
    let json: serde_json::Value = resp.json().await.map_err(|e| format!("解析失败：{e}"))?;
    let ids = json
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(ids)
}

// ---------- 中文字体（按平台加载系统 CJK 字体） ----------

fn install_cjk_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut paths: Vec<&str> = Vec::new();

    #[cfg(target_os = "windows")]
    paths.extend_from_slice(&[
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ]);
    #[cfg(target_os = "macos")]
    paths.extend_from_slice(&[
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ]);
    #[cfg(all(unix, not(target_os = "macos")))]
    paths.extend_from_slice(&[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    ]);

    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(bytes));
            break;
        }
    }
    if fonts.font_data.contains_key("cjk") {
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "cjk".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

// ---------- 启动器状态 ----------

#[derive(serde::Serialize, serde::Deserialize)]
struct LauncherState {
    #[serde(default)]
    project_dir: String,
    #[serde(default = "default_port")]
    port: String,
}

fn default_port() -> String {
    "7878".into()
}

/// 网页端口只接受 1..=65535；拒绝空串以外的脏值，避免拼进 `cmd /C start`。
fn parse_web_port(raw: &str) -> Result<u16, String> {
    let s = raw.trim();
    let s = if s.is_empty() { "7878" } else { s };
    let port: u16 = s
        .parse()
        .map_err(|_| format!("网页端口须为 1–65535 的数字，当前：{raw}"))?;
    if port == 0 {
        return Err("网页端口不能为 0".into());
    }
    Ok(port)
}

fn state_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".xujing")
}

fn state_path() -> PathBuf {
    state_dir().join("launcher.json")
}

fn llm_path() -> PathBuf {
    state_dir().join("llm.toml")
}

fn load_state() -> LauncherState {
    std::fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(LauncherState {
            project_dir: String::new(),
            port: default_port(),
        })
}

// ---------- 浏览器 ----------

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_web_port_accepts_default_and_number() {
        assert_eq!(parse_web_port("").unwrap(), 7878);
        assert_eq!(parse_web_port(" 7878 ").unwrap(), 7878);
        assert_eq!(parse_web_port("8080").unwrap(), 8080);
    }

    #[test]
    fn parse_web_port_rejects_injection() {
        for dirty in ["7878&calc", "80;notepad", "http://evil", "65536", "0", "-1"] {
            assert!(parse_web_port(dirty).is_err(), "{dirty}");
        }
    }
}

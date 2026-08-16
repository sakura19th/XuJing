//! llm_types
use super::*;


/// 命名 LLM 配置（可含明文 api_key）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmProfile {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub base_url: String,
    /// 明文 API Key；全局默认配置会写出空字符串占位，便于填写。
    #[serde(default)]
    pub api_key: String,
    /// 采样温度；不写则不传给接口。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// 厂商扩展字段（思考强度等），整表并入 Chat Completions 请求体。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<toml::Value>,
}

impl LlmProfile {
    /// 将 `extra_body` 转为 JSON，供请求合并。
    pub fn extra_body_json(&self) -> Option<serde_json::Value> {
        self.extra_body
            .as_ref()
            .and_then(|v| serde_json::to_value(v).ok())
    }

    /// 从 `extra_body.top_p` 读取（不写则 None）。
    pub fn top_p(&self) -> Option<f64> {
        self.extra_body_json()
            .as_ref()
            .and_then(|j| j.get("top_p"))
            .and_then(|v| v.as_f64())
    }

    /// 从 `extra_body.top_k` 读取（不写则 None；整数亦接受）。
    pub fn top_k(&self) -> Option<f64> {
        self.extra_body_json()
            .as_ref()
            .and_then(|j| j.get("top_k"))
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_i64().map(|n| n as f64))
                    .or_else(|| v.as_u64().map(|n| n as f64))
            })
    }
}

pub(super) fn empty_routing() -> HashMap<String, String> {
    default_routing_keys()
        .iter()
        .map(|k| ((*k).to_string(), String::new()))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmSection {
    /// 配置格式版本；启动时低于 CURRENT 则补齐缺键。
    #[serde(default)]
    pub schema_version: u32,
    /// 启动选用的 profile 名。
    #[serde(default = "default_profile_name")]
    pub default: String,
    #[serde(default)]
    pub profiles: HashMap<String, LlmProfile>,
    /// 用途 → profile 名；空字符串 = 跟随 `default`。
    #[serde(default)]
    pub routing: HashMap<String, String>,
    /// 可选 HTTP/SOCKS 代理（仅 LLM API）；空=直连。例：`http://127.0.0.1:7890`。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub http_proxy: String,
    /// 旧扁平字段（加载后迁入 profiles，序列化时跳过）。
    #[serde(default, skip_serializing)]
    pub provider: Option<String>,
    #[serde(default, skip_serializing)]
    pub model: Option<String>,
    #[serde(default, skip_serializing)]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing)]
    pub api_key: Option<String>,
}

pub(super) fn default_profile_name() -> String {
    "stub".into()
}

impl LlmSection {
    /// 将旧扁平 `[llm] provider/model/...` 迁入 `profiles`，并校验 `default`。
    pub fn normalize(&mut self) -> Result<()> {
        if self.profiles.is_empty() {
            let provider = self.provider.clone().unwrap_or_else(|| "stub".into());
            let model = self.model.clone().unwrap_or_else(|| "stub-model".into());
            let base_url = self
                .base_url
                .clone()
                .unwrap_or_else(|| "https://api.openai.com/v1".into());
            let name = if self.default.is_empty() || self.default == "stub" {
                // 旧文件无 default 字段时 serde 会给 "stub"；扁平迁移用 "default"
                if self.provider.is_some() || self.model.is_some() {
                    "default".into()
                } else {
                    self.default.clone()
                }
            } else {
                self.default.clone()
            };
            let key = if name.is_empty() {
                "default".to_string()
            } else {
                name
            };
            self.profiles.insert(
                key.clone(),
                LlmProfile {
                    provider,
                    model,
                    base_url,
                    api_key: self.api_key.clone().unwrap_or_default(),
                    temperature: None,
                    extra_body: None,
                },
            );
            self.default = key;
        }

        // 清空扁平字段，避免混淆
        self.provider = None;
        self.model = None;
        self.base_url = None;
        self.api_key = None;

        if self.profiles.is_empty() {
            bail!("[llm].profiles 为空，请至少配置一个命名模型");
        }
        if self.default.is_empty() || !self.profiles.contains_key(&self.default) {
            // 选一个稳定的默认
            let mut names: Vec<_> = self.profiles.keys().cloned().collect();
            names.sort();
            let fallback = names[0].clone();
            if self.default.is_empty() || !self.profiles.contains_key(&self.default) {
                if !self.default.is_empty() {
                    eprintln!(
                        "警告：[llm].default=\"{}\" 不存在，改用 \"{}\"",
                        self.default, fallback
                    );
                }
                self.default = fallback;
            }
        }
        Ok(())
    }

    /// 只补缺：schema / 默认 profiles / routing 键；已有值不覆盖。返回是否改过。
    pub fn merge_defaults(&mut self) -> bool {
        let mut changed = false;
        if self.schema_version < CURRENT_LLM_SCHEMA {
            self.schema_version = CURRENT_LLM_SCHEMA;
            changed = true;
        }
        let defaults = LlmSection::default();
        for (name, profile) in defaults.profiles {
            if let std::collections::hash_map::Entry::Vacant(e) = self.profiles.entry(name) {
                e.insert(profile);
                changed = true;
            }
        }
        for key in default_routing_keys() {
            if let std::collections::hash_map::Entry::Vacant(e) =
                self.routing.entry((*key).to_string())
            {
                e.insert(String::new());
                changed = true;
            }
        }
        changed
    }

    /// 解析用途对应的 profile 名（空路由 → default）。
    /// `drive_prose` 特殊：空时先跟 `drive`，再跟 default（便于只钉正文模型）。
    pub fn resolve_profile_name(&self, purpose: &str) -> &str {
        match self.routing.get(purpose) {
            Some(name) if !name.trim().is_empty() => name.trim(),
            _ if purpose == "drive_prose" => match self.routing.get("drive") {
                Some(name) if !name.trim().is_empty() => name.trim(),
                _ => self.default.as_str(),
            },
            _ => self.default.as_str(),
        }
    }

    /// 按用途取 profile；非法名警告并回退 default。
    pub fn resolve_profile(&self, purpose: &str) -> Result<&LlmProfile> {
        let name = self.resolve_profile_name(purpose);
        if let Some(p) = self.profiles.get(name) {
            return Ok(p);
        }
        eprintln!(
            "警告：[llm].routing.\"{purpose}\" → \"{name}\" 不存在，改用 default「{}」",
            self.default
        );
        self.active_profile()
    }

    /// 非空 routing 摘要（调试 / `/model` 列表）。
    pub fn routing_overrides_summary(&self) -> Vec<(String, String)> {
        let mut out: Vec<_> = self
            .routing
            .iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn profile(&self, name: &str) -> Option<&LlmProfile> {
        self.profiles.get(name)
    }

    pub fn active_profile(&self) -> Result<&LlmProfile> {
        self.profile(&self.default)
            .with_context(|| format!("缺少 profile「{}」", self.default))
    }
}

/// profile.api_key → 环境变量。
pub fn resolve_key(profile: &LlmProfile) -> Option<String> {
    if !profile.api_key.is_empty() {
        return Some(profile.api_key.clone());
    }
    std::env::var("XUJING_API_KEY")
        .or_else(|_| std::env::var("OPENAI_API_KEY"))
        .ok()
        .filter(|k| !k.is_empty())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecuritySection {
    #[serde(default)]
    pub db_sandbox: DbSandbox,
    #[serde(default)]
    pub approval_policy: ApprovalPolicy,
}

impl Default for SecuritySection {
    fn default() -> Self {
        Self {
            db_sandbox: DbSandbox::WorkspaceWrite,
            approval_policy: ApprovalPolicy::OnRequest,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSection {
    #[serde(default = "default_assembler")]
    pub assembler: String,
    #[serde(default = "default_window_tokens")]
    pub window_tokens: u32,
    #[serde(default = "default_budget_ratio")]
    pub budget_ratio: f64,
}

pub(super) fn default_assembler() -> String {
    "sql_template".into()
}
pub(super) fn default_window_tokens() -> u32 {
    128_000
}
pub(super) fn default_budget_ratio() -> f64 {
    0.55
}

impl Default for ContextSection {
    fn default() -> Self {
        Self {
            assembler: default_assembler(),
            window_tokens: default_window_tokens(),
            budget_ratio: default_budget_ratio(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSection {
    /// Tool Loop 最大轮数（模型可连续 tool_calls 的次数）；默认 12，clamp 1..=32。
    #[serde(default = "default_max_tool_rounds")]
    pub max_tool_rounds: u32,
}

pub(super) fn default_max_tool_rounds() -> u32 {
    12
}

impl Default for AgentSection {
    fn default() -> Self {
        Self {
            max_tool_rounds: default_max_tool_rounds(),
        }
    }
}

impl AgentSection {
    pub fn clamped_max_tool_rounds(&self) -> u32 {
        self.max_tool_rounds.clamp(1, 32)
    }
}

/// 正文写作：前文注入与世界状态包。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WritingSection {
    /// 注入当前章之前的已写正文章数；默认 10，clamp 1..=50。
    #[serde(default = "default_prev_chapters")]
    pub prev_chapters: u32,
    /// 是否注入全量世界增量块（人物/势力/物品/关系）。
    #[serde(default = "default_inject_full_world_delta")]
    pub inject_full_world_delta: bool,
}

pub(super) fn default_prev_chapters() -> u32 {
    10
}

pub(super) fn default_inject_full_world_delta() -> bool {
    true
}

impl Default for WritingSection {
    fn default() -> Self {
        Self {
            prev_chapters: default_prev_chapters(),
            inject_full_world_delta: default_inject_full_world_delta(),
        }
    }
}

impl WritingSection {
    pub fn clamped_prev_chapters(&self) -> u32 {
        self.prev_chapters.clamp(1, 50)
    }
}

/// Goal 跨域编排（`/goal`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalSection {
    #[serde(default = "default_goal_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub confirm: GoalConfirm,
    /// 单份计划最大项数。
    #[serde(default = "default_max_plan_items")]
    pub max_plan_items: u32,
    /// 主模型验收→重计划循环上限。
    #[serde(default = "default_max_verify_rounds")]
    pub max_verify_rounds: u32,
    /// 审计红灯后自动修补→再审的轮次上限（与 item_done 裁判轮次分开）。
    #[serde(default = "default_max_audit_fix_rounds")]
    pub max_audit_fix_rounds: u32,
    /// 修补轮次用尽仍红灯时：false=暂停请用户介入（默认）；true=默认采纳打勾。
    #[serde(default)]
    pub auto_accept_audit_exhaust: bool,
}

pub(super) fn default_goal_enabled() -> bool {
    true
}

pub(super) fn default_max_plan_items() -> u32 {
    12
}

pub(super) fn default_max_verify_rounds() -> u32 {
    5
}

pub(super) fn default_max_audit_fix_rounds() -> u32 {
    2
}

impl Default for GoalSection {
    fn default() -> Self {
        Self {
            enabled: default_goal_enabled(),
            confirm: GoalConfirm::Unattended,
            max_plan_items: default_max_plan_items(),
            max_verify_rounds: default_max_verify_rounds(),
            max_audit_fix_rounds: default_max_audit_fix_rounds(),
            auto_accept_audit_exhaust: false,
        }
    }
}

impl GoalSection {
    pub fn clamped_max_plan_items(&self) -> u32 {
        self.max_plan_items.clamp(1, 24)
    }

    pub fn clamped_max_verify_rounds(&self) -> u32 {
        self.max_verify_rounds.clamp(1, 20)
    }

    pub fn clamped_max_audit_fix_rounds(&self) -> u32 {
        self.max_audit_fix_rounds.clamp(1, 10)
    }
}

/// 技法研究：参考小说切段提取。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractorSection {
    /// 相对项目根的参考文本目录。
    #[serde(default = "default_extractor_dir")]
    pub dir: String,
    /// 按多少 tokens 拆分；粗估 chars/4。默认 100000，clamp 10000..=500000。
    #[serde(default = "default_chunk_tokens")]
    pub chunk_tokens: u32,
    /// 段间重叠 tokens。
    #[serde(default = "default_overlap_tokens")]
    pub overlap_tokens: u32,
    /// 切分优先对齐「第N章」标题。
    #[serde(default = "default_prefer_chapter_boundary")]
    pub prefer_chapter_boundary: bool,
    /// 全局技法（/gc cc|wv）单元内超过多少 token 再 soft_windows 切窗；
    /// 0=不切窗直接喂。粗估 chars/4。默认 80000。
    #[serde(default = "default_extractor_window_tokens")]
    pub window_tokens: u32,
    /// `/gc run all --parallel` 同时跑的域数上限；默认 4，clamp 1..=8。
    #[serde(default = "default_extractor_max_parallel")]
    pub max_parallel: u32,
}

pub(super) fn default_extractor_dir() -> String {
    "extractor".into()
}

pub(super) fn default_chunk_tokens() -> u32 {
    100_000
}

pub(super) fn default_overlap_tokens() -> u32 {
    2_000
}

pub(super) fn default_prefer_chapter_boundary() -> bool {
    true
}

pub(super) fn default_extractor_window_tokens() -> u32 {
    80_000
}

pub(super) fn default_extractor_max_parallel() -> u32 {
    4
}

impl Default for ExtractorSection {
    fn default() -> Self {
        Self {
            dir: default_extractor_dir(),
            chunk_tokens: default_chunk_tokens(),
            overlap_tokens: default_overlap_tokens(),
            prefer_chapter_boundary: default_prefer_chapter_boundary(),
            window_tokens: default_extractor_window_tokens(),
            max_parallel: default_extractor_max_parallel(),
        }
    }
}

impl ExtractorSection {
    pub fn clamped_chunk_tokens(&self) -> u32 {
        self.chunk_tokens.clamp(10_000, 500_000)
    }

    pub fn clamped_overlap_tokens(&self) -> u32 {
        let chunk = self.clamped_chunk_tokens();
        self.overlap_tokens.min(chunk / 4)
    }

    /// 单元内切窗阈值（token）：0=不切窗；其余至少 1000 token，防止误设过小切出碎窗。
    pub fn clamped_window_tokens(&self) -> u32 {
        if self.window_tokens == 0 {
            0
        } else {
            self.window_tokens.max(1_000)
        }
    }

    /// `/gc run all --parallel` 域级并发；至少 1，最多 8。
    pub fn clamped_max_parallel(&self) -> u32 {
        self.max_parallel.clamp(1, 8)
    }
}

impl Default for LlmSection {
    fn default() -> Self {
        let mut profiles = HashMap::new();
        profiles.insert(
            "stub".into(),
            LlmProfile {
                provider: "stub".into(),
                model: "stub-model".into(),
                base_url: String::new(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        profiles.insert(
            "openai".into(),
            LlmProfile {
                provider: "openai_compatible".into(),
                model: "gpt-4o-mini".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        profiles.insert(
            "compat".into(),
            LlmProfile {
                provider: "openai_compatible".into(),
                model: "your-model-id".into(),
                base_url: "https://your-openai-compatible-endpoint/v1".into(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        Self {
            schema_version: CURRENT_LLM_SCHEMA,
            default: "stub".into(),
            profiles,
            routing: empty_routing(),
            http_proxy: String::new(),
            provider: None,
            model: None,
            base_url: None,
            api_key: None,
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            project: ProjectSection {
                name: "untitled".into(),
            },
            security: SecuritySection::default(),
            context: ContextSection::default(),
            agent: AgentSection::default(),
            writing: WritingSection::default(),
            extractor: ExtractorSection::default(),
            usage: UsageSection::default(),
            goal: GoalSection::default(),
        }
    }
}

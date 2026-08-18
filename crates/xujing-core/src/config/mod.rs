//! 项目配置：`xujing.toml`；LLM profiles 全局：`~/.xujing/llm.toml`。

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{value, DocumentMut, InlineTable, Item, Table, Value as EditValue};
use crate::{ApprovalPolicy, DbSandbox, GoalConfirm};
mod app;
pub use app::*;
mod llm_types;
pub use llm_types::*;
mod llm_io;
pub use llm_io::*;
mod project_io;
pub use project_io::*;
mod extractor_dir;
pub use extractor_dir::*;
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn default_toml_roundtrip() {
        let cfg = AppConfig::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed.security.db_sandbox, DbSandbox::WorkspaceWrite);
        assert_eq!(parsed.security.approval_policy, ApprovalPolicy::OnRequest);
        assert_eq!(parsed.context.assembler, "sql_template");
        assert_eq!(parsed.context.window_tokens, 128_000);
        assert!((parsed.context.budget_ratio - 0.55).abs() < f64::EPSILON);
        assert_eq!(parsed.agent.max_tool_rounds, 12);
        assert_eq!(parsed.agent.clamped_max_tool_rounds(), 12);
        assert_eq!(parsed.writing.prev_chapters, 10);
        assert!(parsed.writing.inject_full_world_delta);
        assert_eq!(parsed.extractor.dir, "extractor");
        assert_eq!(parsed.extractor.chunk_tokens, 100_000);
        assert_eq!(parsed.extractor.overlap_tokens, 2_000);
        assert!(parsed.extractor.prefer_chapter_boundary);
        assert_eq!(parsed.extractor.window_tokens, 80_000);
        assert_eq!(parsed.extractor.clamped_chunk_tokens(), 100_000);
        assert!(text.contains("[agent]"));
        assert!(text.contains("[writing]"));
        assert!(text.contains("[extractor]"));
        assert!(text.contains("max_tool_rounds"));
        assert!(!text.contains("[llm]"));
    }

    #[test]
    fn extractor_chunk_tokens_clamps_to_500k() {
        let e = ExtractorSection {
            dir: "extractor".into(),
            chunk_tokens: 900_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
            window_tokens: 80_000,
            max_parallel: 4,
        };
        assert_eq!(e.clamped_chunk_tokens(), 500_000);
    }

    #[test]
    fn extractor_window_tokens_zero_passthrough_and_min_clamp() {
        let zero = ExtractorSection {
            dir: "extractor".into(),
            chunk_tokens: 100_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
            window_tokens: 0,
            max_parallel: 4,
        };
        assert_eq!(zero.clamped_window_tokens(), 0, "0 应透传=不切窗");

        let tiny = ExtractorSection {
            dir: "extractor".into(),
            chunk_tokens: 100_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
            window_tokens: 200,
            max_parallel: 4,
        };
        assert_eq!(tiny.clamped_window_tokens(), 1_000, "过小应抬到 1000");

        let normal = ExtractorSection {
            dir: "extractor".into(),
            chunk_tokens: 100_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
            window_tokens: 80_000,
            max_parallel: 4,
        };
        assert_eq!(normal.clamped_window_tokens(), 80_000);
    }

    #[test]
    fn extractor_max_parallel_clamps_1_to_8() {
        let mut e = ExtractorSection {
            dir: "extractor".into(),
            chunk_tokens: 100_000,
            overlap_tokens: 2_000,
            prefer_chapter_boundary: true,
            window_tokens: 80_000,
            max_parallel: 0,
        };
        assert_eq!(e.clamped_max_parallel(), 1);
        e.max_parallel = 99;
        assert_eq!(e.clamped_max_parallel(), 8);
        e.max_parallel = 4;
        assert_eq!(e.clamped_max_parallel(), 4);
    }

    #[test]
    fn agent_max_tool_rounds_clamps() {
        let mut a = AgentSection {
            max_tool_rounds: 0,
        };
        assert_eq!(a.clamped_max_tool_rounds(), 1);
        a.max_tool_rounds = 99;
        assert_eq!(a.clamped_max_tool_rounds(), 32);
    }

    #[test]
    fn parse_partial_toml_fills_defaults() {
        let text = r#"
[project]
name = "试作"
"#;
        let cfg: AppConfig = toml::from_str(text).unwrap();
        assert_eq!(cfg.project.name, "试作");
        assert_eq!(cfg.security.db_sandbox, DbSandbox::WorkspaceWrite);
        assert_eq!(cfg.context.assembler, "sql_template");
    }

    #[test]
    fn parse_profiles_llm_file() {
        let text = r#"
[llm]
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-test"

[llm.profiles.stub]
provider = "stub"
model = "stub-model"
base_url = ""
"#;
        let mut file: LlmConfigFile = toml::from_str(text).unwrap();
        file.llm.normalize().unwrap();
        assert_eq!(file.llm.default, "openai");
        assert_eq!(file.llm.profiles.len(), 2);
        let p = file.llm.active_profile().unwrap();
        assert_eq!(p.model, "gpt-4o-mini");
        assert_eq!(resolve_key(p).as_deref(), Some("sk-test"));
    }

    #[test]
    fn flat_llm_normalizes_to_default_profile() {
        let text = r#"
[llm]
provider = "stub"
model = "stub-model"
base_url = "https://api.openai.com/v1"
"#;
        let mut file: LlmConfigFile = toml::from_str(text).unwrap();
        file.llm.normalize().unwrap();
        assert_eq!(file.llm.default, "default");
        let p = file.llm.active_profile().unwrap();
        assert_eq!(p.provider, "stub");
        assert_eq!(p.model, "stub-model");
    }

    #[test]
    fn default_llm_serializes_api_key_fields() {
        let file = LlmConfigFile {
            llm: LlmSection::default(),
        };
        let text = toml::to_string_pretty(&file).unwrap();
        assert!(
            text.contains("api_key"),
            "default llm.toml must include api_key placeholders:\n{text}"
        );
        assert!(text.contains("[llm.profiles.openai]"));
        assert!(text.contains("[llm.profiles.compat]"));
    }

    #[test]
    fn save_and_load_llm_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        let mut llm = LlmSection::default();
        llm.default = "openai".into();
        if let Some(p) = llm.profiles.get_mut("openai") {
            p.api_key = "sk-roundtrip".into();
        }
        save_llm_config_at(&path, &llm).unwrap();
        let loaded = load_llm_config_at(&path, None).unwrap();
        assert_eq!(loaded.default, "openai");
        assert_eq!(
            loaded.profiles.get("openai").unwrap().api_key,
            "sk-roundtrip"
        );
    }

    #[test]
    fn load_missing_writes_default() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        assert!(!path.exists());
        let loaded = load_llm_config_at(&path, None).unwrap();
        assert!(path.exists());
        assert!(loaded.profiles.contains_key("stub"));
        assert_eq!(loaded.default, "stub");
        assert_eq!(loaded.schema_version, CURRENT_LLM_SCHEMA);
        assert!(loaded.routing.contains_key("body"));
        let disk = fs::read_to_string(&path).unwrap();
        assert!(disk.contains("reasoning_effort"));
        assert!(disk.contains("temperature"));
        assert!(disk.contains("# ---------- Agent"));
        assert!(disk.contains("extract_revise"));
        assert!(disk.contains("http_proxy"));
    }

    #[test]
    fn set_http_proxy_preserves_api_key_and_comments() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        let text = r#"
# keep this comment
[llm]
schema_version = 2
default = "openai"
# proxy note

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-keep-me"
"#;
        fs::write(&path, text).unwrap();
        set_llm_http_proxy_at(&path, "http://127.0.0.1:7890").unwrap();
        let disk = fs::read_to_string(&path).unwrap();
        assert!(disk.contains("keep this comment"));
        assert!(disk.contains("sk-keep-me"));
        assert!(disk.contains("http://127.0.0.1:7890"));
        let loaded = load_llm_config_at(&path, None).unwrap();
        assert_eq!(loaded.http_proxy, "http://127.0.0.1:7890");
        assert_eq!(
            loaded.profiles.get("openai").unwrap().api_key,
            "sk-keep-me"
        );
        set_llm_http_proxy_at(&path, "").unwrap();
        let loaded2 = load_llm_config_at(&path, None).unwrap();
        assert!(loaded2.http_proxy.is_empty());
    }

    #[test]
    fn set_profile_sampling_preserves_key_and_extra_body() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        let text = r#"
# keep sampling comment
[llm]
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-keep-me"
extra_body = { reasoning_effort = "medium" }
"#;
        fs::write(&path, text).unwrap();
        set_llm_profile_sampling_at(&path, "openai", Some(0.7), Some(0.9), Some(40.0)).unwrap();
        let disk = fs::read_to_string(&path).unwrap();
        assert!(disk.contains("keep sampling comment"));
        assert!(disk.contains("sk-keep-me"));
        assert!(disk.contains("reasoning_effort"));
        let loaded = load_llm_config_at(&path, None).unwrap();
        let p = loaded.profiles.get("openai").unwrap();
        assert_eq!(p.temperature, Some(0.7));
        assert_eq!(p.top_p(), Some(0.9));
        assert_eq!(p.top_k(), Some(40.0));
        assert_eq!(
            p.extra_body_json().unwrap()["reasoning_effort"],
            "medium"
        );

        set_llm_profile_sampling_at(&path, "openai", None, None, None).unwrap();
        let cleared = load_llm_config_at(&path, None).unwrap();
        let p2 = cleared.profiles.get("openai").unwrap();
        assert!(p2.temperature.is_none());
        assert!(p2.top_p().is_none());
        assert!(p2.top_k().is_none());
        assert_eq!(
            p2.extra_body_json().unwrap()["reasoning_effort"],
            "medium"
        );
    }

    #[test]
    fn merge_defaults_fills_routing_without_overwrite() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        let text = r#"
[llm]
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-keep"

[llm.profiles.strong]
provider = "openai_compatible"
model = "gpt-4o"
base_url = "https://api.openai.com/v1"
api_key = ""

[llm.routing]
body = "strong"
"#;
        fs::write(&path, text).unwrap();
        let loaded = load_llm_config_at(&path, None).unwrap();
        assert_eq!(loaded.profiles.get("openai").unwrap().api_key, "sk-keep");
        assert_eq!(loaded.routing.get("body").map(String::as_str), Some("strong"));
        assert_eq!(loaded.resolve_profile_name("body"), "strong");
        assert_eq!(loaded.resolve_profile_name("main"), "openai");
        assert!(loaded.routing.contains_key("extract_chunk"));
        assert_eq!(loaded.schema_version, CURRENT_LLM_SCHEMA);
        assert!(loaded.profiles.contains_key("stub"));
    }

    /// 对齐 Codex `write_value_preserves_comments_and_order`：补缺不毁掉注释与用户值。
    #[test]
    fn load_patch_preserves_comments_and_user_routing() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("llm.toml");
        let original = r#"# 虚静全局 LLM 配置（用户注释请保留）
# OpenAI / Codex:
#   extra_body = { reasoning_effort = "medium" }

[llm]
schema_version = 2
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-user"
# temperature = 0.7

[llm.profiles.glm52]
provider = "openai_compatible"
model = "glm-5.2"
base_url = "https://example.com/v1"
api_key = "sk-glm"

[llm.routing]
# ---------- Agent 线程（/agent 切换）----------
# body        正文写作
body = ""
# ---------- Audit ----------
# body_audit       正文 B3 审计
body_audit = "glm52"
"#;
        fs::write(&path, original).unwrap();
        let loaded = load_llm_config_at(&path, None).unwrap();
        assert_eq!(
            loaded.routing.get("body_audit").map(String::as_str),
            Some("glm52")
        );
        assert!(loaded.routing.contains_key("extract_chunk"));
        assert!(loaded.routing.contains_key("main"));
        assert!(loaded.profiles.contains_key("stub"));

        let disk = fs::read_to_string(&path).unwrap();
        assert!(
            disk.contains("虚静全局 LLM 配置（用户注释请保留）"),
            "file header comment lost:\n{disk}"
        );
        assert!(
            disk.contains("reasoning_effort"),
            "header thinking sample lost:\n{disk}"
        );
        assert!(
            disk.contains("# ---------- Agent 线程"),
            "routing section comment lost:\n{disk}"
        );
        assert!(
            disk.contains("# body_audit       正文 B3 审计"),
            "body_audit comment lost:\n{disk}"
        );
        assert!(
            disk.contains("body_audit = \"glm52\""),
            "user routing value lost:\n{disk}"
        );
        assert!(
            disk.contains("# temperature = 0.7"),
            "profile inline comment lost:\n{disk}"
        );
        // 用户原有 body 键应仍在 body_audit 之前（相对顺序）
        let body_pos = disk.find("\nbody = ").expect("body key");
        let audit_pos = disk.find("body_audit = \"glm52\"").expect("body_audit");
        assert!(body_pos < audit_pos, "key order scrambled:\n{disk}");
    }

    #[test]
    fn resolve_profile_falls_back_on_missing_name() {
        let mut llm = LlmSection::default();
        llm.routing.insert("body".into(), "nope".into());
        let p = llm.resolve_profile("body").unwrap();
        assert_eq!(p.model, "stub-model");
    }

    #[test]
    fn drive_prose_falls_back_to_drive_then_default() {
        let mut llm = LlmSection::default();
        llm.default = "openai".into();
        llm.profiles.insert(
            "openai".into(),
            LlmProfile {
                provider: "openai_compatible".into(),
                model: "gpt-default".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        llm.profiles.insert(
            "strong".into(),
            LlmProfile {
                provider: "openai_compatible".into(),
                model: "gpt-strong".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        llm.profiles.insert(
            "prose".into(),
            LlmProfile {
                provider: "openai_compatible".into(),
                model: "gpt-prose".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key: String::new(),
                temperature: None,
                extra_body: None,
            },
        );
        // 空 drive_prose + 空 drive → default
        assert_eq!(llm.resolve_profile_name("drive_prose"), "openai");
        // 仅钉 drive → drive_prose 跟 drive
        llm.routing.insert("drive".into(), "strong".into());
        llm.routing.insert("drive_prose".into(), String::new());
        assert_eq!(llm.resolve_profile_name("drive_prose"), "strong");
        assert_eq!(llm.resolve_profile("drive_prose").unwrap().model, "gpt-strong");
        // 钉死 drive_prose → 不跟 drive
        llm.routing.insert("drive_prose".into(), "prose".into());
        assert_eq!(llm.resolve_profile_name("drive_prose"), "prose");
        assert_eq!(llm.resolve_profile("drive_prose").unwrap().model, "gpt-prose");
    }

    #[test]
    fn parse_temperature_and_extra_body() {
        let text = r#"
[llm]
default = "openai"
schema_version = 2

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = ""
temperature = 0.3
extra_body = { reasoning_effort = "high" }
"#;
        let mut file: LlmConfigFile = toml::from_str(text).unwrap();
        file.llm.normalize().unwrap();
        let p = file.llm.active_profile().unwrap();
        assert_eq!(p.temperature, Some(0.3));
        let j = p.extra_body_json().unwrap();
        assert_eq!(j["reasoning_effort"], "high");
    }

    #[test]
    fn default_template_parses() {
        let mut file: LlmConfigFile = toml::from_str(DEFAULT_LLM_TOML).unwrap();
        file.llm.normalize().unwrap();
        assert!(file.llm.merge_defaults() == false || file.llm.schema_version == CURRENT_LLM_SCHEMA);
        assert_eq!(file.llm.default, "stub");
        assert!(file.llm.routing.contains_key("maintain_audit"));
    }

    #[test]
    fn migrate_from_project_toml() {
        let dir = tempdir().unwrap();
        let project = dir.path().join("proj");
        fs::create_dir_all(&project).unwrap();
        let project_toml = r#"
[project]
name = "旧项目"

[llm]
default = "openai"

[llm.profiles.openai]
provider = "openai_compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key = "sk-migrated"

[llm.profiles.stub]
provider = "stub"
model = "stub-model"
base_url = ""

[security]
db_sandbox = "workspace-write"
"#;
        fs::write(project.join("xujing.toml"), project_toml).unwrap();

        let llm_path = dir.path().join("global").join("llm.toml");
        let loaded = load_llm_config_at(&llm_path, Some(&project)).unwrap();
        assert!(llm_path.exists());
        assert_eq!(loaded.default, "openai");
        assert_eq!(
            loaded.profiles.get("openai").unwrap().api_key,
            "sk-migrated"
        );
        assert!(loaded.routing.contains_key("body"));

        // 项目 toml 已去掉 [llm]
        let project_text = fs::read_to_string(project.join("xujing.toml")).unwrap();
        assert!(!project_text.contains("[llm]"));
        assert!(project_text.contains("旧项目"));

        // 再次加载只读全局，不再依赖项目
        let again = load_llm_config_at(&llm_path, Some(&project)).unwrap();
        assert_eq!(again.profiles.get("openai").unwrap().api_key, "sk-migrated");
    }

    #[test]
    fn write_default_config_excludes_llm() {
        let dir = tempdir().unwrap();
        // 不调用会写真实 home 的 ensure_default_llm_config；只测项目文件内容
        let mut cfg = AppConfig::default();
        cfg.project.name = "demo".into();
        let text = toml::to_string_pretty(&cfg).unwrap();
        fs::write(dir.path().join("xujing.toml"), &text).unwrap();
        assert!(!text.contains("[llm]"));
        assert!(text.contains("name = \"demo\""));
    }

    #[test]
    fn load_config_ignores_legacy_llm_section() {
        let dir = tempdir().unwrap();
        let text = r#"
[project]
name = "仍有llm"

[llm]
default = "stub"

[llm.profiles.stub]
provider = "stub"
model = "stub-model"
"#;
        fs::write(dir.path().join("xujing.toml"), text).unwrap();
        let cfg = load_config(dir.path()).unwrap();
        assert_eq!(cfg.project.name, "仍有llm");
    }

    #[test]
    fn load_config_patches_missing_goal_keys() {
        let dir = tempdir().unwrap();
        let text = r#"
[project]
name = "旧goal"

[goal]
enabled = true
confirm = "unattended"
max_plan_items = 12
max_verify_rounds = 5
"#;
        fs::write(dir.path().join("xujing.toml"), text).unwrap();
        let cfg = load_config(dir.path()).unwrap();
        assert_eq!(cfg.goal.max_audit_fix_rounds, 2);
        assert!(!cfg.goal.auto_accept_audit_exhaust);
        let on_disk = fs::read_to_string(dir.path().join("xujing.toml")).unwrap();
        assert!(
            on_disk.contains("max_audit_fix_rounds"),
            "missing max_audit_fix_rounds: {on_disk}"
        );
        assert!(
            on_disk.contains("auto_accept_audit_exhaust"),
            "missing auto_accept_audit_exhaust: {on_disk}"
        );
        // 不覆盖已有值
        assert!(on_disk.contains("max_plan_items = 12"));
        assert!(on_disk.contains("confirm = \"unattended\""));
    }

    #[test]
    fn load_config_patches_missing_extractor_window_tokens() {
        let dir = tempdir().unwrap();
        // 模拟旧项目：[extractor] 有旧键但没有 window_tokens
        let text = r#"
[project]
name = "旧extractor"

[extractor]
dir = "extractor"
chunk_tokens = 60000
overlap_tokens = 1500
prefer_chapter_boundary = true
"#;
        fs::write(dir.path().join("xujing.toml"), text).unwrap();
        let cfg = load_config(dir.path()).unwrap();
        assert_eq!(cfg.extractor.window_tokens, 80_000);
        let on_disk = fs::read_to_string(dir.path().join("xujing.toml")).unwrap();
        assert!(
            on_disk.contains("window_tokens = 80000"),
            "missing window_tokens: {on_disk}"
        );
        // 不覆盖已有值
        assert!(on_disk.contains("chunk_tokens = 60000"));
        assert!(on_disk.contains("overlap_tokens = 1500"));
        assert!(on_disk.contains("prefer_chapter_boundary = true"));
    }

    #[test]
    fn load_config_adds_whole_extractor_section() {
        let dir = tempdir().unwrap();
        // 连 [extractor] 都没有的旧项目：整段补缺
        let text = r#"
[project]
name = "无extractor"
"#;
        fs::write(dir.path().join("xujing.toml"), text).unwrap();
        let cfg = load_config(dir.path()).unwrap();
        assert_eq!(cfg.extractor.window_tokens, 80_000);
        assert_eq!(cfg.extractor.chunk_tokens, 100_000);
        let on_disk = fs::read_to_string(dir.path().join("xujing.toml")).unwrap();
        assert!(on_disk.contains("[extractor]"), "missing [extractor]: {on_disk}");
        assert!(on_disk.contains("window_tokens = 80000"));
    }

    #[test]
    fn extractor_dir_rejects_traversal_and_absolute() {
        assert!(validate_extractor_dir("extractor").is_ok());
        assert!(validate_extractor_dir("extractor/novels").is_ok());
        assert!(validate_extractor_dir("../secret").is_err());
        assert!(validate_extractor_dir("foo/../bar").is_err());
        assert!(validate_extractor_dir("").is_err());
        assert!(validate_extractor_dir(".").is_err());
        #[cfg(windows)]
        assert!(validate_extractor_dir(r"C:\Windows").is_err());
        #[cfg(not(windows))]
        assert!(validate_extractor_dir("/etc").is_err());
    }

    #[test]
    fn resolve_extractor_root_stays_in_project() {
        let dir = tempdir().unwrap();
        let inside = dir.path().join("extractor");
        fs::create_dir_all(&inside).unwrap();
        let got = resolve_extractor_root(dir.path(), "extractor").unwrap();
        assert_eq!(got, inside.canonicalize().unwrap());
        assert!(resolve_extractor_root(dir.path(), "../outside").is_err());
    }

    #[test]
    fn load_config_rejects_dirty_extractor_dir() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("xujing.toml"),
            r#"
[project]
name = "脏"
[extractor]
dir = "../escape"
"#,
        )
        .unwrap();
        let err = load_config(dir.path()).unwrap_err();
        assert!(
            err.to_string().contains("穿越") || err.to_string().contains("extractor.dir"),
            "{err}"
        );
    }
}

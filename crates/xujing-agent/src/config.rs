use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub agent_id: String,
    #[serde(default = "default_role")]
    pub role_definition: String,
    #[serde(default = "default_assembler")]
    pub assembler: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default = "default_model")]
    pub model: String,
    /// 采样温度（由全局 llm.toml profile 注入；JSON agent 配置可省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// 厂商扩展（思考强度等）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<serde_json::Value>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default = "default_output_handler")]
    pub output_handler: String,
    #[serde(default = "default_system_prompt_template")]
    pub system_prompt_template: String,
}

fn default_role() -> String {
    "虚静叙事引擎：陶钧文思，贵在虚静。".into()
}
fn default_assembler() -> String {
    "sql_template".into()
}
fn default_provider() -> String {
    "stub".into()
}
fn default_model() -> String {
    "stub-model".into()
}
fn default_output_handler() -> String {
    "phase2_json".into()
}
fn default_system_prompt_template() -> String {
    "narrative_system.jinja".into()
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            agent_id: "narrative".into(),
            role_definition: default_role(),
            assembler: default_assembler(),
            provider: default_provider(),
            model: default_model(),
            temperature: None,
            extra_body: None,
            tools: vec!["db_query".into(), "craft_lookup".into()],
            output_handler: default_output_handler(),
            system_prompt_template: default_system_prompt_template(),
        }
    }
}

impl AgentConfig {
    /// 从 JSON 文件加载；失败返回 Default。
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// 依次尝试候选路径，返回第一个成功的。
    pub fn load_first(candidates: &[std::path::PathBuf]) -> Self {
        for p in candidates {
            if p.exists() {
                if let Ok(cfg) = Self::load_from_path(p) {
                    return cfg;
                }
            }
        }
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn load_json_with_template() {
        let mut f = NamedTempFile::new().unwrap();
        write!(
            f,
            r#"{{"agent_id":"narrative","system_prompt_template":"narrative_system.jinja","role_definition":"测试角色"}}"#
        )
        .unwrap();
        let cfg = AgentConfig::load_from_path(f.path()).unwrap();
        assert_eq!(cfg.role_definition, "测试角色");
        assert_eq!(cfg.system_prompt_template, "narrative_system.jinja");
    }
}

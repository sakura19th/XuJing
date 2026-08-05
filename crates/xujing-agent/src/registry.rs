use crate::{AgentConfig, NarrativeAgent};
use std::collections::HashMap;
use std::sync::Arc;

/// 按配置构造 Agent；业务侧不 match 具体 agent id 散落逻辑。
pub trait AgentFactory: Send + Sync {
    fn agent_id(&self) -> &str;
    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent>;
}

pub struct NarrativeAgentFactory;

impl AgentFactory for NarrativeAgentFactory {
    fn agent_id(&self) -> &str {
        "narrative"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct WorldbuildAgentFactory;

impl AgentFactory for WorldbuildAgentFactory {
    fn agent_id(&self) -> &str {
        "worldbuild"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct OutlineAgentFactory;

impl AgentFactory for OutlineAgentFactory {
    fn agent_id(&self) -> &str {
        "outline"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct BodyAgentFactory;

impl AgentFactory for BodyAgentFactory {
    fn agent_id(&self) -> &str {
        "body"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct MaintainAgentFactory;

impl AgentFactory for MaintainAgentFactory {
    fn agent_id(&self) -> &str {
        "maintain"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct CharacterAgentFactory;

impl AgentFactory for CharacterAgentFactory {
    fn agent_id(&self) -> &str {
        "character"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct ShuangdianAgentFactory;

impl AgentFactory for ShuangdianAgentFactory {
    fn agent_id(&self) -> &str {
        "shuangdian"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct EditorAgentFactory;

impl AgentFactory for EditorAgentFactory {
    fn agent_id(&self) -> &str {
        "editor"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct PolishAgentFactory;

impl AgentFactory for PolishAgentFactory {
    fn agent_id(&self) -> &str {
        "polish"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

pub struct DriveAgentFactory;

impl AgentFactory for DriveAgentFactory {
    fn agent_id(&self) -> &str {
        "drive"
    }

    fn create(&self, config: AgentConfig) -> Arc<NarrativeAgent> {
        Arc::new(NarrativeAgent::new(config))
    }
}

#[derive(Default)]
pub struct AgentRegistry {
    factories: HashMap<String, Arc<dyn AgentFactory>>,
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_factory(&mut self, factory: Arc<dyn AgentFactory>) {
        self.factories
            .insert(factory.agent_id().to_string(), factory);
    }

    pub fn create(&self, config: AgentConfig) -> Option<Arc<NarrativeAgent>> {
        self.factories
            .get(&config.agent_id)
            .map(|f| f.create(config))
    }

    pub fn ids(&self) -> Vec<String> {
        self.factories.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_creates_narrative() {
        let mut r = AgentRegistry::new();
        r.register_factory(Arc::new(NarrativeAgentFactory));
        let agent = r.create(AgentConfig::default()).expect("agent");
        assert_eq!(agent.config().agent_id, "narrative");
    }

    #[test]
    fn registry_creates_worldbuild() {
        let mut r = AgentRegistry::new();
        r.register_factory(Arc::new(WorldbuildAgentFactory));
        let mut cfg = AgentConfig::default();
        cfg.agent_id = "worldbuild".into();
        cfg.system_prompt_template = "worldbuild_system.jinja".into();
        let agent = r.create(cfg).expect("agent");
        assert_eq!(agent.config().agent_id, "worldbuild");
    }

    #[test]
    fn registry_creates_outline() {
        let mut r = AgentRegistry::new();
        r.register_factory(Arc::new(OutlineAgentFactory));
        let mut cfg = AgentConfig::default();
        cfg.agent_id = "outline".into();
        cfg.system_prompt_template = "outline_system.jinja".into();
        let agent = r.create(cfg).expect("agent");
        assert_eq!(agent.config().agent_id, "outline");
    }
}

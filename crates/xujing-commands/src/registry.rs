use crate::SlashCommand;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct CommandRegistry {
    commands: HashMap<String, Arc<dyn SlashCommand>>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, cmd: Arc<dyn SlashCommand>) {
        self.commands.insert(cmd.name().to_string(), cmd);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn SlashCommand>> {
        self.commands.get(name).cloned()
    }

    pub fn list(&self) -> Vec<(String, String)> {
        let mut v: Vec<_> = self
            .commands
            .values()
            .map(|c| (c.name().to_string(), c.description().to_string()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<_> = self.commands.keys().cloned().collect();
        v.sort();
        v
    }

    /// 按前缀匹配命令名（不含前导 `/`）。
    pub fn completions(&self, prefix: &str) -> Vec<String> {
        let prefix = prefix.trim_start_matches('/').to_lowercase();
        self.names()
            .into_iter()
            .filter(|n| n.to_lowercase().starts_with(&prefix))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HelpCommand, StatusCommand};

    #[test]
    fn register_builtins() {
        let mut r = CommandRegistry::new();
        r.register(Arc::new(HelpCommand));
        r.register(Arc::new(StatusCommand));
        assert!(r.get("help").is_some());
        assert!(r.get("status").is_some());
        assert_eq!(r.list().len(), 2);
    }

    #[test]
    fn completions_prefix() {
        let mut r = CommandRegistry::new();
        r.register(Arc::new(HelpCommand));
        r.register(Arc::new(StatusCommand));
        let c = r.completions("he");
        assert_eq!(c, vec!["help".to_string()]);
        let c2 = r.completions("s");
        assert!(c2.contains(&"status".to_string()));
    }
}

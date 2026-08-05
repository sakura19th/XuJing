use crate::EvolutionStrategy;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct EvolutionRegistry {
    items: HashMap<String, Arc<dyn EvolutionStrategy>>,
}

impl EvolutionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, strategy: Arc<dyn EvolutionStrategy>) {
        self.items.insert(strategy.name().to_string(), strategy);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn EvolutionStrategy>> {
        self.items.get(name).cloned()
    }

    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<_> = self.items.keys().cloned().collect();
        names.sort();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoopEvolution;

    #[test]
    fn register_noop() {
        let mut r = EvolutionRegistry::new();
        r.register(Arc::new(NoopEvolution));
        assert!(r.get("noop").is_some());
    }
}

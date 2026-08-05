use crate::ContextAssembler;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct AssemblerRegistry {
    items: HashMap<String, Arc<dyn ContextAssembler>>,
}

impl AssemblerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, assembler: Arc<dyn ContextAssembler>) {
        self.items
            .insert(assembler.name().to_string(), assembler);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn ContextAssembler>> {
        self.items.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StubAssembler;

    #[test]
    fn register_stub() {
        let mut r = AssemblerRegistry::new();
        r.register(Arc::new(StubAssembler));
        assert!(r.get("stub").is_some());
    }
}

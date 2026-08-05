//! 评估系统预留（noop stub）。

use async_trait::async_trait;

#[derive(Debug, Clone)]
pub struct EvaluationResult {
    pub score: f64,
    pub notes: String,
}

#[async_trait]
pub trait Evaluator: Send + Sync {
    fn name(&self) -> &str;
    async fn evaluate(&self, _narrative: &str) -> EvaluationResult;
}

pub struct NoopEvaluator;

#[async_trait]
impl Evaluator for NoopEvaluator {
    fn name(&self) -> &str {
        "noop"
    }

    async fn evaluate(&self, _narrative: &str) -> EvaluationResult {
        EvaluationResult {
            score: 0.0,
            notes: "evaluator reserved".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn noop_evaluator() {
        let e = NoopEvaluator;
        let r = e.evaluate("text").await;
        assert_eq!(e.name(), "noop");
        assert_eq!(r.score, 0.0);
    }
}

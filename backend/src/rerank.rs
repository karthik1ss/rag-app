use anyhow::Context;
use fastembed::{RerankInitOptions, RerankerModel, TextRerank};

pub struct Reranker {
    inner: Option<TextRerank>,
}

impl Reranker {
    pub fn new() -> Self {
        match TextRerank::try_new(RerankInitOptions::new(RerankerModel::BGERerankerBase)) {
            Ok(model) => Self { inner: Some(model) },
            Err(err) => {
                tracing::warn!("reranker unavailable, falling back to fusion order: {err}");
                Self { inner: None }
            }
        }
    }

    pub fn rerank(&mut self, query: &str, documents: Vec<String>, top_k: usize) -> anyhow::Result<Vec<(usize, f32)>> {
        if documents.is_empty() {
            return Ok(vec![]);
        }
        let Some(model) = self.inner.as_mut() else {
            return Ok(documents
                .iter()
                .enumerate()
                .take(top_k)
                .map(|(i, _)| (i, 1.0 - (i as f32 * 0.01)))
                .collect());
        };
        let doc_refs: Vec<&str> = documents.iter().map(String::as_str).collect();
        let results = model
            .rerank(query, doc_refs, true, Some(top_k))
            .context("rerank failed")?;
        Ok(results
            .into_iter()
            .map(|r| (r.index, r.score))
            .collect())
    }
}

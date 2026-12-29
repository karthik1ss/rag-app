use std::collections::HashMap;

use pgvector::Vector;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::llm;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RetrievedChunk {
    pub id: Uuid,
    pub document_id: Uuid,
    pub filename: String,
    pub content: String,
    pub score: f32,
}

pub async fn ingest_document(state: &AppState, document_id: Uuid, project_id: Uuid, text: &str) -> anyhow::Result<()> {
    let chunks = crate::ingest::chunk_text(text, 180, 30);
    sqlx::query("DELETE FROM chunks WHERE document_id = $1")
        .bind(document_id)
        .execute(&state.pool)
        .await?;

    for (batch_start, batch) in chunks.chunks(8).enumerate() {
        let embeddings = llm::embed_texts(&state.http, &state.config, batch).await?;
        for (offset, (content, embedding)) in batch.iter().zip(embeddings.into_iter()).enumerate() {
            let chunk_index = (batch_start * 8 + offset) as i32;
            sqlx::query(
                "INSERT INTO chunks (document_id, project_id, chunk_index, content, embedding)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(document_id)
            .bind(project_id)
            .bind(chunk_index)
            .bind(content)
            .bind(Vector::from(embedding))
            .execute(&state.pool)
            .await?;
        }
    }

    sqlx::query("UPDATE documents SET status = 'ready', error = NULL WHERE id = $1")
        .bind(document_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

pub async fn hybrid_search(state: &AppState, project_id: Uuid, query: &str, top_k: usize) -> anyhow::Result<Vec<RetrievedChunk>> {
    let query_embedding = llm::embed_texts(
        &state.http,
        &state.config,
        &[format!("search_query: {query}")],
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();

    let vector_hits = vector_search(&state.pool, project_id, &query_embedding, 12).await?;
    let lexical_hits = lexical_search(&state.pool, project_id, query, 12).await?;
    let fused = rrf_fuse(&vector_hits, &lexical_hits, 60);

    let candidates: Vec<RetrievedChunk> = fused.into_iter().take(12).collect();
    if candidates.is_empty() {
        return Ok(vec![]);
    }

    let docs: Vec<String> = candidates.iter().map(|c| c.content.clone()).collect();
    let reranked = {
        let mut reranker = state.reranker.lock();
        reranker.rerank(query, docs, top_k)?
    };

    let mut out = Vec::new();
    for (idx, score) in reranked {
        if let Some(mut chunk) = candidates.get(idx).cloned() {
            chunk.score = score;
            out.push(chunk);
        }
    }
    if out.is_empty() {
        let mut fallback = candidates;
        fallback.truncate(top_k);
        return Ok(fallback);
    }
    Ok(out)
}

async fn vector_search(pool: &PgPool, project_id: Uuid, embedding: &[f32], limit: i64) -> anyhow::Result<Vec<RetrievedChunk>> {
    if embedding.is_empty() {
        return Ok(vec![]);
    }
    let rows = sqlx::query_as::<_, RetrievedChunk>(
        "SELECT c.id, c.document_id, d.filename, c.content,
                (1 - (c.embedding <=> $1))::float4 AS score
         FROM chunks c
         JOIN documents d ON d.id = c.document_id
         WHERE c.project_id = $2 AND c.embedding IS NOT NULL
         ORDER BY c.embedding <=> $1
         LIMIT $3",
    )
    .bind(Vector::from(embedding.to_vec()))
    .bind(project_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

async fn lexical_search(pool: &PgPool, project_id: Uuid, query: &str, limit: i64) -> anyhow::Result<Vec<RetrievedChunk>> {
    let rows = sqlx::query_as::<_, RetrievedChunk>(
        "SELECT c.id, c.document_id, d.filename, c.content,
                ts_rank_cd(c.tsv, plainto_tsquery('english', $1))::float4 AS score
         FROM chunks c
         JOIN documents d ON d.id = c.document_id
         WHERE c.project_id = $2 AND c.tsv @@ plainto_tsquery('english', $1)
         ORDER BY score DESC
         LIMIT $3",
    )
    .bind(query)
    .bind(project_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

fn rrf_fuse(vector_hits: &[RetrievedChunk], lexical_hits: &[RetrievedChunk], k: usize) -> Vec<RetrievedChunk> {
    let mut scores: HashMap<Uuid, (RetrievedChunk, f32)> = HashMap::new();
    for (rank, hit) in vector_hits.iter().enumerate() {
        let add = 1.0 / (k as f32 + rank as f32 + 1.0);
        scores
            .entry(hit.id)
            .and_modify(|(_, s)| *s += add)
            .or_insert((hit.clone(), add));
    }
    for (rank, hit) in lexical_hits.iter().enumerate() {
        let add = 1.0 / (k as f32 + rank as f32 + 1.0);
        scores
            .entry(hit.id)
            .and_modify(|(_, s)| *s += add)
            .or_insert((hit.clone(), add));
    }
    let mut fused: Vec<RetrievedChunk> = scores
        .into_values()
        .map(|(mut chunk, score)| {
            chunk.score = score;
            chunk
        })
        .collect();
    fused.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    fused
}

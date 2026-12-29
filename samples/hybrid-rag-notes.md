# Hybrid RAG notes

This sample app stores project files in PostgreSQL with pgvector.

Retrieval uses three stages:
1. Vector search over chunk embeddings
2. Lexical TF-IDF style ranking with Postgres full text search
3. A local reranker that reorders the fused candidates

Projects group chats and documents. Tools can search the web or call MCP servers.

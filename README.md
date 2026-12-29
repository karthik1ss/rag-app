# Hybrid RAG

Sample project-scoped RAG app with a Rust API, Next.js UI, PostgreSQL/pgvector, local models, hybrid retrieval, tools, and MCP connectors.

This app runs locally. It is not hosted on a vendor VM. Later deploy path: Next.js on Vercel, Rust + Postgres + Ollama on a VM or container host you own.

## What it does

- Google OAuth login when credentials exist; local login is available for sample use
- Projects group chats and uploaded files
- Hybrid retrieval: pgvector search + Postgres lexical/TF-IDF ranking + local reranker
- Tools: keyless web search, Google Search and Drive when credentials exist, MCP servers
- Chat and embedding providers can later switch from Ollama to OpenAI or Anthropic

## Local run

```bash
cp .env.example .env
docker compose up -d
ollama pull nomic-embed-text
ollama pull llama3.2

cd backend
cargo run

cd ../frontend
npm install
npm run dev
```

Open http://127.0.0.1:3000

Postgres is published on port 5433.

## Google credentials

Google login, Drive, and Search stay disabled until you add:

- `GOOGLE_CLIENT_ID`
- `GOOGLE_CLIENT_SECRET`
- `GOOGLE_CSE_API_KEY`
- `GOOGLE_CSE_CX`

Keyless web search works without those keys.

## Switch models later

```bash
CHAT_PROVIDER=openai
CHAT_MODEL=gpt-4o-mini
EMBED_PROVIDER=openai
EMBED_MODEL=text-embedding-3-small
OPENAI_API_KEY=...
```

or

```bash
CHAT_PROVIDER=anthropic
CHAT_MODEL=claude-sonnet-5-5
ANTHROPIC_API_KEY=...
```

"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { api, getToken, setSession } from "@/lib/api";

export default function Home() {
  const router = useRouter();
  const [status, setStatus] = useState<{
    google_oauth: boolean;
    google_search: boolean;
    dev_bypass: boolean;
    chat_model: string;
    embed_model: string;
  } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (getToken()) {
      router.replace("/projects");
      return;
    }
    api.status().then(setStatus).catch((err: Error) => setError(err.message));
  }, [router]);

  async function localLogin() {
    setBusy(true);
    setError("");
    try {
      const session = await api.devLogin();
      setSession(session.token, session.user);
      router.push("/projects");
    } catch (err) {
      setError(err instanceof Error ? err.message : "login failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="mx-auto flex min-h-screen max-w-xl flex-col justify-center px-6">
      <p className="text-sm uppercase tracking-[0.2em] text-[var(--muted)]">Sample app</p>
      <h1 className="mt-3 text-4xl font-semibold">Hybrid RAG</h1>
      <p className="mt-4 text-[var(--muted)]">
        Projects group chats and files. Retrieval combines vector search, lexical search, and a
        reranker. Tools include web search, optional Google connectors, and MCP servers.
      </p>
      <div className="mt-8 rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-6">
        {status && (
          <ul className="mb-6 space-y-2 text-sm text-[var(--muted)]">
            <li>Chat model: {status.chat_model}</li>
            <li>Embeddings: {status.embed_model}</li>
            <li>Google login: {status.google_oauth ? "enabled" : "disabled until credentials are set"}</li>
            <li>Google Search: {status.google_search ? "enabled" : "disabled until credentials are set"}</li>
          </ul>
        )}
        {(status?.dev_bypass ?? true) && (
          <button
            onClick={localLogin}
            disabled={busy}
            className="w-full rounded-xl bg-[var(--accent)] px-4 py-3 font-medium text-[#081018] disabled:opacity-60"
          >
            {busy ? "Signing in..." : "Continue as local user"}
          </button>
        )}
        {!status?.google_oauth && (
          <p className="mt-4 text-sm text-[var(--muted)]">
            Google login and Drive stay off until GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET are set.
          </p>
        )}
        {error && <p className="mt-4 text-sm text-red-300">{error}</p>}
      </div>
    </main>
  );
}

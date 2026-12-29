"use client";

import { FormEvent, useEffect, useState } from "react";
import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import { api, getToken, streamChat, type Chat, type Message } from "@/lib/api";

export default function ChatPage() {
  const params = useParams<{ id: string; chatId: string }>();
  const router = useRouter();
  const [chat, setChat] = useState<Chat | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [live, setLive] = useState("");

  useEffect(() => {
    if (!getToken()) {
      router.replace("/");
      return;
    }
    Promise.all([api.chat(params.chatId), api.messages(params.chatId)])
      .then(([c, m]) => {
        setChat(c);
        setMessages(m);
      })
      .catch((err: Error) => setError(err.message));
  }, [params.chatId, router]);

  async function onSend(event: FormEvent) {
    event.preventDefault();
    if (!input.trim() || busy) return;
    const content = input.trim();
    setInput("");
    setBusy(true);
    setLive("");
    setError("");
    setMessages((prev) => [
      ...prev,
      {
        id: "pending-user",
        role: "user",
        content,
        citations: [],
        tool_traces: [],
        created_at: new Date().toISOString(),
      },
    ]);
    try {
      await streamChat(params.chatId, content, (eventName, data) => {
        if (eventName === "token") {
          const parsed = JSON.parse(data) as { text: string };
          setLive(parsed.text);
        }
      });
      const next = await api.messages(params.chatId);
      setMessages(next);
      setLive("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "chat failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="mx-auto flex min-h-screen max-w-3xl flex-col px-6 py-8">
      <Link href={`/projects/${params.id}`} className="text-sm text-[var(--muted)]">
        Back to project
      </Link>
      <h1 className="mt-3 text-2xl font-semibold">{chat?.title || "Chat"}</h1>
      <div className="mt-6 flex-1 space-y-4">
        {messages.map((message) => (
          <article
            key={message.id}
            className="rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-4"
          >
            <div className="mb-2 text-xs uppercase tracking-wide text-[var(--muted)]">
              {message.role}
            </div>
            <p className="whitespace-pre-wrap">{message.content}</p>
            {message.citations?.length > 0 && (
              <div className="mt-3 text-sm text-[var(--muted)]">
                Sources: {message.citations.map((c) => c.filename).join(", ")}
              </div>
            )}
            {message.tool_traces?.length > 0 && (
              <div className="mt-2 text-sm text-[var(--muted)]">
                Tools: {message.tool_traces.map((t) => t.name).join(", ")}
              </div>
            )}
          </article>
        ))}
        {live && (
          <article className="rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-4">
            <div className="mb-2 text-xs uppercase tracking-wide text-[var(--muted)]">assistant</div>
            <p className="whitespace-pre-wrap">{live}</p>
          </article>
        )}
      </div>
      {error && <p className="mt-3 text-sm text-red-300">{error}</p>}
      <form onSubmit={onSend} className="mt-6 flex gap-2">
        <input
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="Ask about this project's files, or use tools"
          className="flex-1 rounded-xl border border-[var(--line)] bg-[var(--panel)] px-4 py-3"
        />
        <button
          disabled={busy}
          className="rounded-xl bg-[var(--accent)] px-4 py-3 font-medium text-[#081018] disabled:opacity-60"
        >
          {busy ? "Thinking..." : "Send"}
        </button>
      </form>
    </main>
  );
}

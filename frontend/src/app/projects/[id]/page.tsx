"use client";

import { FormEvent, useEffect, useState } from "react";
import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import {
  api,
  getToken,
  type Chat,
  type Connector,
  type DocumentRow,
  type Project,
} from "@/lib/api";

export default function ProjectPage() {
  const params = useParams<{ id: string }>();
  const router = useRouter();
  const [project, setProject] = useState<Project | null>(null);
  const [chats, setChats] = useState<Chat[]>([]);
  const [docs, setDocs] = useState<DocumentRow[]>([]);
  const [connectors, setConnectors] = useState<Connector[]>([]);
  const [chatTitle, setChatTitle] = useState("");
  const [connectorName, setConnectorName] = useState("");
  const [connectorCommand, setConnectorCommand] = useState("npx");
  const [connectorArgs, setConnectorArgs] = useState("-y @modelcontextprotocol/server-everything");
  const [error, setError] = useState("");
  const [uploading, setUploading] = useState(false);

  async function refresh() {
    const [p, c, d, m] = await Promise.all([
      api.project(params.id),
      api.chats(params.id),
      api.documents(params.id),
      api.connectors(),
    ]);
    setProject(p);
    setChats(c);
    setDocs(d);
    setConnectors(m);
  }

  useEffect(() => {
    if (!getToken()) {
      router.replace("/");
      return;
    }
    refresh().catch((err: Error) => setError(err.message));
  }, [params.id, router]);

  async function createChat(event: FormEvent) {
    event.preventDefault();
    const chat = await api.createChat(params.id, chatTitle || "New chat");
    router.push(`/projects/${params.id}/chats/${chat.id}`);
  }

  async function onUpload(files: FileList | null) {
    if (!files?.length) return;
    setUploading(true);
    try {
      await api.upload(params.id, files);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "upload failed");
    } finally {
      setUploading(false);
    }
  }

  async function addConnector(event: FormEvent) {
    event.preventDefault();
    await api.createConnector({
      name: connectorName || "MCP server",
      transport: "stdio",
      command: connectorCommand,
      args: connectorArgs.split(" ").filter(Boolean),
    });
    setConnectorName("");
    await refresh();
  }

  return (
    <main className="mx-auto min-h-screen max-w-5xl px-6 py-10">
      <Link href="/projects" className="text-sm text-[var(--muted)]">
        Back to projects
      </Link>
      <h1 className="mt-3 text-3xl font-semibold">{project?.name || "Project"}</h1>
      {error && <p className="mt-3 text-sm text-red-300">{error}</p>}

      <section className="mt-8 grid gap-6 md:grid-cols-2">
        <div className="rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-5">
          <h2 className="text-lg font-medium">Files</h2>
          <label className="mt-4 block cursor-pointer rounded-xl border border-dashed border-[var(--line)] px-4 py-8 text-center text-sm text-[var(--muted)]">
            {uploading ? "Uploading and indexing..." : "Drop or choose one or more files"}
            <input
              type="file"
              multiple
              className="hidden"
              onChange={(e) => onUpload(e.target.files)}
            />
          </label>
          <ul className="mt-4 space-y-2 text-sm">
            {docs.map((doc) => (
              <li key={doc.id} className="flex justify-between gap-3">
                <span>{doc.filename}</span>
                <span className="text-[var(--muted)]">{doc.status}</span>
              </li>
            ))}
          </ul>
        </div>

        <div className="rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-5">
          <h2 className="text-lg font-medium">Chats</h2>
          <form onSubmit={createChat} className="mt-4 flex gap-2">
            <input
              value={chatTitle}
              onChange={(e) => setChatTitle(e.target.value)}
              placeholder="Chat title"
              className="flex-1 rounded-xl border border-[var(--line)] bg-transparent px-3 py-2"
            />
            <button className="rounded-xl bg-[var(--accent)] px-3 py-2 text-[#081018]">New</button>
          </form>
          <ul className="mt-4 space-y-2">
            {chats.map((chat) => (
              <li key={chat.id}>
                <Link href={`/projects/${params.id}/chats/${chat.id}`}>{chat.title}</Link>
              </li>
            ))}
          </ul>
        </div>
      </section>

      <section className="mt-6 rounded-2xl border border-[var(--line)] bg-[var(--panel)] p-5">
        <h2 className="text-lg font-medium">MCP connectors</h2>
        <p className="mt-2 text-sm text-[var(--muted)]">
          Add a stdio MCP server. Tools become available to chats in this account.
        </p>
        <form onSubmit={addConnector} className="mt-4 grid gap-2 md:grid-cols-3">
          <input
            value={connectorName}
            onChange={(e) => setConnectorName(e.target.value)}
            placeholder="Name"
            className="rounded-xl border border-[var(--line)] bg-transparent px-3 py-2"
          />
          <input
            value={connectorCommand}
            onChange={(e) => setConnectorCommand(e.target.value)}
            placeholder="Command"
            className="rounded-xl border border-[var(--line)] bg-transparent px-3 py-2"
          />
          <input
            value={connectorArgs}
            onChange={(e) => setConnectorArgs(e.target.value)}
            placeholder="Args"
            className="rounded-xl border border-[var(--line)] bg-transparent px-3 py-2"
          />
          <button className="rounded-xl bg-[var(--accent)] px-3 py-2 text-[#081018] md:col-span-3">
            Add connector
          </button>
        </form>
        <ul className="mt-4 space-y-2 text-sm">
          {connectors.map((connector) => (
            <li key={connector.id} className="flex items-center justify-between">
              <span>
                {connector.name} · {connector.transport}
              </span>
              <button
                className="text-[var(--muted)]"
                onClick={async () => {
                  await api.deleteConnector(connector.id);
                  await refresh();
                }}
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}

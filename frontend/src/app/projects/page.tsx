"use client";

import { FormEvent, useEffect, useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { api, clearSession, getToken, getUser, type Project } from "@/lib/api";

export default function ProjectsPage() {
  const router = useRouter();
  const [projects, setProjects] = useState<Project[]>([]);
  const [name, setName] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    if (!getToken()) {
      router.replace("/");
      return;
    }
    api.projects().then(setProjects).catch((err: Error) => setError(err.message));
  }, [router]);

  async function onCreate(event: FormEvent) {
    event.preventDefault();
    if (!name.trim()) return;
    const project = await api.createProject(name.trim());
    setName("");
    router.push(`/projects/${project.id}`);
  }

  return (
    <main className="mx-auto min-h-screen max-w-4xl px-6 py-10">
      <header className="mb-8 flex items-center justify-between">
        <div>
          <p className="text-sm text-[var(--muted)]">{getUser()?.email}</p>
          <h1 className="text-3xl font-semibold">Projects</h1>
        </div>
        <button
          className="text-sm text-[var(--muted)]"
          onClick={() => {
            clearSession();
            router.push("/");
          }}
        >
          Sign out
        </button>
      </header>
      <form onSubmit={onCreate} className="mb-8 flex gap-3">
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="New project name"
          className="flex-1 rounded-xl border border-[var(--line)] bg-[var(--panel)] px-4 py-3"
        />
        <button className="rounded-xl bg-[var(--accent)] px-4 py-3 font-medium text-[#081018]">
          Create
        </button>
      </form>
      {error && <p className="mb-4 text-sm text-red-300">{error}</p>}
      <div className="grid gap-3">
        {projects.map((project) => (
          <Link
            key={project.id}
            href={`/projects/${project.id}`}
            className="rounded-2xl border border-[var(--line)] bg-[var(--panel)] px-5 py-4"
          >
            <div className="font-medium">{project.name}</div>
            <div className="text-sm text-[var(--muted)]">
              {new Date(project.created_at).toLocaleString()}
            </div>
          </Link>
        ))}
        {projects.length === 0 && (
          <p className="text-[var(--muted)]">Create a project to upload files and start chats.</p>
        )}
      </div>
    </main>
  );
}

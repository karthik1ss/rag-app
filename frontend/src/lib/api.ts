const BACKEND = process.env.NEXT_PUBLIC_BACKEND_URL || "http://127.0.0.1:8080";

export type User = { id: string; email: string; name: string };
export type Project = { id: string; name: string; created_at: string };
export type Chat = { id: string; project_id: string; title: string; created_at: string };
export type DocumentRow = {
  id: string;
  filename: string;
  mime_type: string;
  status: string;
  error?: string | null;
  created_at: string;
};
export type Message = {
  id: string;
  role: string;
  content: string;
  citations: Array<{ filename: string; content: string; score: number }>;
  tool_traces: Array<{ name: string; result: string }>;
  created_at: string;
};
export type Connector = {
  id: string;
  name: string;
  transport: string;
  command?: string | null;
  args: string[];
  url?: string | null;
  enabled: boolean;
};

export function getToken(): string | null {
  if (typeof window === "undefined") return null;
  return localStorage.getItem("rag_token");
}

export function setSession(token: string, user: User) {
  localStorage.setItem("rag_token", token);
  localStorage.setItem("rag_user", JSON.stringify(user));
}

export function clearSession() {
  localStorage.removeItem("rag_token");
  localStorage.removeItem("rag_user");
}

export function getUser(): User | null {
  if (typeof window === "undefined") return null;
  const raw = localStorage.getItem("rag_user");
  return raw ? (JSON.parse(raw) as User) : null;
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  const token = getToken();
  if (token) headers.set("Authorization", `Bearer ${token}`);
  if (!(init.body instanceof FormData) && !headers.has("Content-Type") && init.body) {
    headers.set("Content-Type", "application/json");
  }
  const res = await fetch(`${BACKEND}${path}`, { ...init, headers });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error || "request failed");
  }
  if (res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

export const api = {
  status: () => request<{
    google_oauth: boolean;
    google_search: boolean;
    dev_bypass: boolean;
    chat_model: string;
    embed_model: string;
  }>("/auth/status"),
  devLogin: () =>
    request<{ token: string; user: User }>("/auth/dev", {
      method: "POST",
      body: JSON.stringify({}),
    }),
  googleLogin: (access_token: string) =>
    request<{ token: string; user: User }>("/auth/google", {
      method: "POST",
      body: JSON.stringify({ access_token }),
    }),
  projects: () => request<Project[]>("/projects"),
  createProject: (name: string) =>
    request<Project>("/projects", { method: "POST", body: JSON.stringify({ name }) }),
  project: (id: string) => request<Project>(`/projects/${id}`),
  chats: (projectId: string) => request<Chat[]>(`/projects/${projectId}/chats`),
  createChat: (projectId: string, name: string) =>
    request<Chat>(`/projects/${projectId}/chats`, {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  chat: (id: string) => request<Chat>(`/chats/${id}`),
  documents: (projectId: string) => request<DocumentRow[]>(`/projects/${projectId}/documents`),
  upload: (projectId: string, files: FileList | File[]) => {
    const form = new FormData();
    Array.from(files).forEach((file) => form.append("files", file));
    return request<DocumentRow[]>(`/projects/${projectId}/documents`, {
      method: "POST",
      body: form,
    });
  },
  messages: (chatId: string) => request<Message[]>(`/chats/${chatId}/messages`),
  connectors: () => request<Connector[]>("/connectors"),
  createConnector: (body: {
    name: string;
    transport: string;
    command?: string;
    args?: string[];
    url?: string;
  }) => request<Connector>("/connectors", { method: "POST", body: JSON.stringify(body) }),
  deleteConnector: (id: string) => request<void>(`/connectors/${id}`, { method: "DELETE" }),
  tools: () =>
    request<{ google_search_enabled: boolean; google_drive_enabled: boolean; tools: Array<{ name: string }> }>(
      "/tools",
    ),
};

export async function streamChat(
  chatId: string,
  content: string,
  onEvent: (event: string, data: string) => void,
) {
  const token = getToken();
  const res = await fetch(`${BACKEND}/chats/${chatId}/messages`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token}`,
    },
    body: JSON.stringify({ content }),
  });
  if (!res.ok || !res.body) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error || "chat failed");
  }
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    const parts = buffer.split("\n\n");
    buffer = parts.pop() || "";
    for (const part of parts) {
      const event = part.match(/^event: (.+)$/m)?.[1] || "message";
      const data = part.match(/^data: (.+)$/m)?.[1] || "";
      onEvent(event, data);
    }
  }
}

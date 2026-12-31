import { apiFetch } from '../../lib/api';

export type GithubLoginSnapshot = {
  id: string;
  status: 'pending' | 'succeeded' | 'failed' | 'missing' | string;
  host: string;
  userCode?: string | null;
  verificationUri?: string | null;
  ghInstalled: boolean;
  message?: string | null;
};

export async function startGithubLogin(host: string): Promise<GithubLoginSnapshot> {
  const res = await apiFetch('/api/github/login', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ host }),
  });
  return res.json() as Promise<GithubLoginSnapshot>;
}

export async function pollGithubLogin(id: string): Promise<GithubLoginSnapshot> {
  const res = await apiFetch(`/api/github/login/${id}`);
  return res.json() as Promise<GithubLoginSnapshot>;
}

export async function cancelGithubLogin(id: string): Promise<void> {
  await apiFetch(`/api/github/login/${id}`, { method: 'DELETE' });
}

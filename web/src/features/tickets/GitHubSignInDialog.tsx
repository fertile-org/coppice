import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '../../components/ui/dialog';
import {
  cancelGithubLogin,
  pollGithubLogin,
  startGithubLogin,
  type GithubLoginSnapshot,
} from './githubSignIn';

export function GitHubSignInDialog({
  open,
  repoId,
  host,
  ghInstalled,
  onClose,
  onSignedIn,
}: {
  open: boolean;
  repoId: string;
  host: string;
  ghInstalled: boolean;
  onClose: () => void;
  onSignedIn: () => void;
}) {
  const navigate = useNavigate();
  const [login, setLogin] = useState<GithubLoginSnapshot | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const loginIdRef = useRef<string | null>(null);
  const signedInRef = useRef(onSignedIn);
  const [wasOpen, setWasOpen] = useState(open);

  useEffect(() => {
    signedInRef.current = onSignedIn;
  }, [onSignedIn]);

  if (open !== wasOpen) {
    setWasOpen(open);
    if (!open) {
      setLogin(null);
      setBusy(false);
      setError(null);
    }
  }

  useEffect(() => {
    if (!open) {
      const id = loginIdRef.current;
      loginIdRef.current = null;
      if (id) {
        void cancelGithubLogin(id);
      }
    }
  }, [open]);

  useEffect(() => {
    if (!open || !login?.id || login.status !== 'pending') {
      return;
    }
    const timer = window.setInterval(() => {
      void pollGithubLogin(login.id)
        .then((next) => {
          setLogin(next);
          if (next.status === 'succeeded') {
            signedInRef.current();
          }
        })
        .catch(() => {
          setError('Could not check GitHub sign-in. Try again.');
        });
    }, 1500);
    return () => window.clearInterval(timer);
  }, [open, login?.id, login?.status]);

  async function handleCliSignIn() {
    setError(null);
    setBusy(true);
    try {
      const started = await startGithubLogin(host || 'github.com');
      loginIdRef.current = started.id || null;
      setLogin(started);
      if (started.status === 'succeeded') {
        onSignedIn();
      }
    } catch {
      setError('Could not start GitHub sign-in. Try again.');
    } finally {
      setBusy(false);
    }
  }

  function handleUseToken() {
    onClose();
    navigate(`/settings/repositories?edit=${encodeURIComponent(repoId)}&focus=token`);
  }

  const missing = !ghInstalled || login?.status === 'missing';
  const pending = login?.status === 'pending';

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="z-[60] max-w-md" overlayClassName="z-[60]">
        <DialogTitle>Sign in to GitHub</DialogTitle>
        <DialogDescription className="mt-1">
          Coppice needs GitHub access to open a pull request.
        </DialogDescription>

        <div className="mt-5 space-y-3">
          {missing ? (
            <p className="font-body text-sm text-text-secondary">
              Install GitHub CLI, then try again.{' '}
              <a
                href="https://cli.github.com"
                target="_blank"
                rel="noopener noreferrer"
                className="text-moss-700 underline-offset-2 hover:underline"
              >
                cli.github.com
              </a>
            </p>
          ) : pending ? (
            <div className="space-y-2">
              <p className="font-body text-sm text-text-secondary">
                Finish signing in with GitHub CLI. This window continues when
                sign-in succeeds.
              </p>
              {login?.userCode && (
                <p className="font-mono text-sm text-text-primary">
                  Code: {login.userCode}
                </p>
              )}
              {login?.verificationUri && (
                <a
                  href={login.verificationUri}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="font-body text-sm text-moss-700 underline-offset-2 hover:underline"
                >
                  Open GitHub sign-in
                </a>
              )}
            </div>
          ) : (
            <p className="font-body text-sm text-text-secondary">
              Sign in with GitHub CLI, or save a token for this repository.
            </p>
          )}

          {error && (
            <p className="font-body text-sm text-danger" role="alert">
              {error}
            </p>
          )}
          {login?.status === 'failed' && (
            <p className="font-body text-sm text-danger" role="alert">
              GitHub sign-in did not finish. Try again.
            </p>
          )}

          <div className="flex flex-col gap-2">
            <Button
              type="button"
              onClick={() => void handleCliSignIn()}
              disabled={busy || pending}
            >
              {pending ? 'Waiting for sign-in…' : 'Sign in with GitHub CLI'}
            </Button>
            <Button type="button" variant="secondary" onClick={handleUseToken}>
              Use a GitHub token
            </Button>
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

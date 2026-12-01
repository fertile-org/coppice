import { Check, Copy } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Button } from '../../components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '../../components/ui/dialog';
import type { Connector } from '../../lib/schemas/connector';
import {
  AGENTS_QUERY_KEY,
  CONNECTORS_QUERY_KEY,
} from '../agents/useAgents';
import {
  recheckConnector,
  TOOL_CONNECTORS_QUERY_KEY,
} from '../tools/useConnectorDiagnostics';
import {
  signInDialogBody,
  signInDialogChecking,
  signInDialogReady,
  signInDialogStillOut,
  signInDialogTitle,
  signInDialogWaiting,
} from './signInHelp';

interface SignInHelpDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  connectorId: string;
  displayName: string;
  command: string;
  /** Called when Check again finds the connector ready. */
  onSignedIn?: () => void;
}

export function SignInHelpDialog({
  open,
  onOpenChange,
  connectorId,
  displayName,
  command,
  onSignedIn,
}: SignInHelpDialogProps) {
  const queryClient = useQueryClient();
  const [copied, setCopied] = useState(false);
  const [checking, setChecking] = useState(false);
  const [status, setStatus] = useState<'idle' | 'ready' | 'still_out'>('idle');

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  useEffect(() => {
    if (!open) {
      setChecking(false);
      setStatus('idle');
      setCopied(false);
    }
  }, [open]);

  const copy = () => {
    void navigator.clipboard
      ?.writeText(command)
      .then(() => setCopied(true))
      .catch(() => {
        /* command stays selectable */
      });
  };

  const checkAgain = async () => {
    setChecking(true);
    setStatus('idle');
    try {
      const fresh = await recheckConnector(connectorId);
      if (fresh.readiness === 'ready') {
        // Patch before invalidate so TicketDrawer drops a stale health banner now.
        queryClient.setQueryData<Connector[]>(CONNECTORS_QUERY_KEY, (list) =>
          list?.map((item) =>
            item.id === connectorId
              ? { ...item, enabled: true, readiness: 'ready' }
              : item,
          ),
        );
        setStatus('ready');
        onSignedIn?.();
      } else {
        setStatus('still_out');
      }
      void queryClient.invalidateQueries({ queryKey: AGENTS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: CONNECTORS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: TOOL_CONNECTORS_QUERY_KEY });
    } catch {
      setStatus('still_out');
    } finally {
      setChecking(false);
    }
  };

  const statusText = checking
    ? signInDialogChecking(displayName)
    : status === 'ready'
      ? signInDialogReady(displayName)
      : status === 'still_out'
        ? signInDialogStillOut(displayName)
        : signInDialogWaiting();

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        showCloseButton
        className="max-w-md"
        overlayClassName="z-[60]"
      >
        <DialogTitle>{signInDialogTitle(displayName)}</DialogTitle>
        <DialogDescription className="mt-2">
          {signInDialogBody(displayName)}
        </DialogDescription>
        <div className="mt-4 flex items-start gap-2 rounded-md border border-border bg-surface p-3">
          <pre className="min-w-0 flex-1 overflow-x-auto whitespace-pre-wrap break-all font-mono text-sm text-text-primary">
            <code>
              <span className="select-none text-text-secondary">$ </span>
              {command}
            </code>
          </pre>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={copy}
            aria-label={copied ? 'Copied' : 'Copy command'}
            className="shrink-0"
          >
            {copied ? (
              <Check className="size-4" aria-hidden="true" />
            ) : (
              <Copy className="size-4" aria-hidden="true" />
            )}
          </Button>
        </div>
        <p
          className={`mt-3 font-body text-sm ${
            status === 'ready' ? 'text-moss-700' : 'text-text-secondary'
          }`}
        >
          {status === 'ready' ? `✓ ${statusText}` : statusText}
        </p>
        <div className="mt-4 flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
            Close
          </Button>
          <Button
            type="button"
            onClick={() => void checkAgain()}
            disabled={checking}
          >
            {checking ? 'Checking…' : 'Check again'}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

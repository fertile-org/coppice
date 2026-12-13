import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { apiFetch } from '../../lib/api';
import {
  reviewCapacityQueryKey,
  reviewCapacitySchema,
  type ReviewCapacity,
} from './useReviewCapacity';

const SAVE_ERROR = "Couldn't save the default repository. Try again.";

export interface BoardDefaultRepoState {
  draft: string;
  setDraft: (repoId: string) => void;
  error: string | null;
  isPending: boolean;
  commit: (repoId: string) => Promise<void>;
}

function normalize(repoId: string | null | undefined): string | null {
  return repoId ? repoId : null;
}

async function saveDefaultRepo(
  boardId: string,
  defaultRepoId: string | null,
): Promise<ReviewCapacity> {
  const response = await apiFetch(`/api/boards/${boardId}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ defaultRepoId }),
  });
  return reviewCapacitySchema.parse(await response.json());
}

export function useBoardDefaultRepo(
  boardId: string,
  savedRepoId: string | null | undefined,
): BoardDefaultRepoState {
  const queryClient = useQueryClient();
  const [draftState, setDraftState] = useState<{
    boardId: string;
    repoId: string;
  } | null>(null);
  const [errorState, setErrorState] = useState<{
    boardId: string;
    message: string;
  } | null>(null);
  const inFlight = useRef<{ boardId: string; promise: Promise<void> } | null>(
    null,
  );

  const draft =
    draftState?.boardId === boardId
      ? draftState.repoId
      : (savedRepoId ?? '');
  const error = errorState?.boardId === boardId ? errorState.message : null;

  const save = useMutation({
    mutationFn: (repoId: string | null) => saveDefaultRepo(boardId, repoId),
    onSuccess: (next) => {
      queryClient.setQueryData(reviewCapacityQueryKey(boardId), next);
      setDraftState({ boardId, repoId: next.defaultRepoId ?? '' });
      setErrorState(null);
    },
    onError: () => {
      setErrorState({ boardId, message: SAVE_ERROR });
    },
  });

  async function commit(repoId: string): Promise<void> {
    if (inFlight.current?.boardId === boardId) {
      return inFlight.current.promise;
    }
    if (savedRepoId === undefined) return;
    if (normalize(repoId) === normalize(savedRepoId)) {
      setErrorState(null);
      return;
    }
    const pending = save
      .mutateAsync(normalize(repoId))
      .then(() => undefined)
      .finally(() => {
        if (inFlight.current?.boardId === boardId) {
          inFlight.current = null;
        }
      });
    inFlight.current = { boardId, promise: pending };
    return pending;
  }

  return {
    draft,
    setDraft: (repoId: string) => setDraftState({ boardId, repoId }),
    error,
    isPending: save.isPending,
    commit,
  };
}

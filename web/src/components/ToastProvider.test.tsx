import '@testing-library/jest-dom/vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider, useToast } from './ToastProvider';

function ToastHarness({
  onMount,
}: {
  onMount: (toast: ReturnType<typeof useToast>) => void;
}) {
  const toast = useToast();
  onMount(toast);
  return null;
}

function renderWithToast(onMount: (toast: ReturnType<typeof useToast>) => void) {
  return render(
    <ToastProvider>
      <ToastHarness onMount={onMount} />
    </ToastProvider>,
  );
}

describe('ToastProvider', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('dismisses persistent toasts without firing onClick unless the body is clicked', () => {
    const onClick = vi.fn();
    let api: ReturnType<typeof useToast> | null = null;

    renderWithToast((toast) => {
      api = toast;
    });

    act(() => {
      api!.error('Agent run failed', { persistent: true, onClick });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(onClick).not.toHaveBeenCalled();

    act(() => {
      api!.error('Open ticket', { persistent: true, onClick });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open ticket' }));
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it('auto-dismisses transient toasts and skips progress on persistent ones', () => {
    let api: ReturnType<typeof useToast> | null = null;

    renderWithToast((toast) => {
      api = toast;
    });

    act(() => {
      api!.success('Done');
    });
    expect(screen.getByTestId('toast-progress')).toBeInTheDocument();
    act(() => vi.advanceTimersByTime(3000));
    expect(screen.queryByText('Done')).not.toBeInTheDocument();

    act(() => {
      api!.error('Still failing', { persistent: true });
    });
    expect(screen.queryByTestId('toast-progress')).not.toBeInTheDocument();
  });

  it('shows detail and status pill, and success/warning clicks open the ticket', () => {
    const onClick = vi.fn();
    let api: ReturnType<typeof useToast> | null = null;

    renderWithToast((toast) => {
      api = toast;
    });

    act(() => {
      api!.success('Frontend Engineer run succeeded', {
        detail: 'Improve the notification content',
        detailTitle: 'Improve the notification content',
        statusPill: 'In Review',
        onClick,
      });
    });

    expect(screen.getByText('Frontend Engineer run succeeded')).toBeInTheDocument();
    expect(screen.getByText('In Review')).toBeInTheDocument();
    expect(
      screen.getByText('Improve the notification content'),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Open ticket Improve the notification content',
      }),
    );
    expect(onClick).toHaveBeenCalledTimes(1);

    act(() => {
      api!.warning('QC run blocked', {
        detail: 'CI build',
        statusPill: 'In QA',
        onClick,
      });
    });
    expect(screen.getByText('QC run blocked')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open ticket CI build' }));
    expect(onClick).toHaveBeenCalledTimes(2);
  });

  it('renders warning variant distinctly from success', () => {
    let api: ReturnType<typeof useToast> | null = null;

    renderWithToast((toast) => {
      api = toast;
    });

    act(() => {
      api!.warning('Agent run blocked', { detail: 'Needs human' });
    });

    const status = screen.getByRole('status');
    expect(status.className).toContain('text-warning');
    expect(status.className).not.toContain('text-success');
  });
});

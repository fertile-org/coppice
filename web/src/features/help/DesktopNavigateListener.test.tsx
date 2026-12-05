import '@testing-library/jest-dom/vitest';
import { act, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DesktopNavigateListener } from './DesktopNavigateListener';

function LocationProbe() {
  const location = useLocation();
  return <div data-testid="location">{location.pathname}</div>;
}

describe('DesktopNavigateListener', () => {
  afterEach(() => {
    delete window.coppiceDesktop;
  });

  it('navigates to allowed Help routes from the desktop bridge', () => {
    let listener: ((path: string) => void) | undefined;
    window.coppiceDesktop = {
      pickDirectory: vi.fn(async () => null),
      onNavigate: (next) => {
        listener = next;
        return () => {
          listener = undefined;
        };
      },
    };

    render(
      <MemoryRouter initialEntries={['/boards']}>
        <DesktopNavigateListener />
        <Routes>
          <Route path="*" element={<LocationProbe />} />
        </Routes>
      </MemoryRouter>,
    );

    expect(screen.getByTestId('location')).toHaveTextContent('/boards');
    act(() => listener?.('/help/about'));
    expect(screen.getByTestId('location')).toHaveTextContent('/help/about');
    act(() => listener?.('/help/shortcuts'));
    expect(screen.getByTestId('location')).toHaveTextContent('/help/shortcuts');
    act(() => listener?.('/settings'));
    expect(screen.getByTestId('location')).toHaveTextContent('/help/shortcuts');
  });
});

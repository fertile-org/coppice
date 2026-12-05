import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';

const ALLOWED = new Set(['/help/about', '/help/shortcuts']);

/** Desktop Help menu → SPA navigate (no full reload). */
export function DesktopNavigateListener() {
  const navigate = useNavigate();

  useEffect(() => {
    const onNavigate = window.coppiceDesktop?.onNavigate;
    if (!onNavigate) return;
    return onNavigate((path) => {
      if (typeof path !== 'string' || !ALLOWED.has(path)) return;
      navigate(path);
    });
  }, [navigate]);

  return null;
}

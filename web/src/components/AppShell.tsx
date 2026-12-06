import type { LucideIcon } from 'lucide-react';
import {
  BookOpen,
  Bot,
  ChartColumn,
  ChevronDown,
  ChevronRight,
  CircleHelp,
  DatabaseBackup,
  FileText,
  FolderGit2,
  Globe,
  Info,
  Keyboard,
  LayoutGrid,
  LogOut,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  RefreshCw,
  Puzzle,
  ScrollText,
  Settings,
  Users,
  Wrench,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { NavLink, Outlet, useLocation, useNavigate } from 'react-router-dom';
import { useSession } from '../features/auth/useSession';
import { NotificationBell } from '../features/notifications/NotificationBell';
import { ThemeToggle } from '../features/theme/ThemeToggle';
import { useOpenTicket } from '../features/tickets/useOpenTicket';
import { isDesktopShell } from '../lib/desktop';
import { cn } from '../lib/utils';
import { LOGS_COPY } from '../features/logs/copy';
import { SYSTEM_LABEL, SYSTEM_PATHS } from '../features/system/paths';
import { SidebarSearch } from '../features/keyboard/SidebarSearch';
import { SkipToBoard } from '../features/keyboard/SkipToBoard';
import { DesktopNavigateListener } from '../features/help/DesktopNavigateListener';
import { DOCS_URL } from '../features/tools/connectorCopy';
import { BrandLogo } from './BrandLogo';
import { DesktopUpdateBanner } from './DesktopUpdateBanner';

const SIDEBAR_COLLAPSED_KEY = 'coppice.sidebar.collapsed';

type NavItem = {
  to: string;
  label: string;
  icon: LucideIcon;
  adminOnly?: boolean;
  /** Only inside the desktop app, which provides it. */
  desktopOnly?: boolean;
  end?: boolean;
};

/** Work areas stay in the top zone. */
const WORK_NAV_ITEMS: NavItem[] = [
  { to: '/boards', label: 'Boards', icon: LayoutGrid },
  { to: '/chat', label: 'Chat', icon: MessageSquare },
  { to: '/agents', label: 'Agents', icon: Bot },
  { to: '/knowledge', label: 'Knowledge', icon: BookOpen },
  { to: '/settings/repositories', label: 'Repositories', icon: FolderGit2 },
  { to: '/settings/plugins', label: 'Plugins', icon: Puzzle, adminOnly: true },
];

/**
 * Admin System group (bottom zone). Settings/Usage/Users keep their URLs;
 * open this group on those routes too (not on Repositories or Plugins).
 */
const SYSTEM_ITEMS: NavItem[] = [
  { to: '/settings', label: 'Settings', icon: Settings, adminOnly: true, end: true },
  { to: '/browser', label: 'Browser', icon: Globe, desktopOnly: true },
  { to: '/settings/usage', label: 'Usage', icon: ChartColumn, adminOnly: true },
  { to: '/settings/users', label: 'Users', icon: Users, adminOnly: true },
  { to: SYSTEM_PATHS.connectors, label: 'Connectors', icon: Plug, adminOnly: true },
  { to: SYSTEM_PATHS.backup, label: 'Backup', icon: DatabaseBackup, adminOnly: true },
  { to: SYSTEM_PATHS.logs, label: LOGS_COPY.nav, icon: ScrollText, adminOnly: true },
  { to: SYSTEM_PATHS.updates, label: 'Updates', icon: RefreshCw, adminOnly: true, desktopOnly: true },
];

function isSystemRoute(pathname: string): boolean {
  if (pathname === '/browser' || pathname.startsWith('/browser/')) return true;
  if (pathname === '/system' || pathname.startsWith('/system/')) return true;
  if (pathname === '/settings' || pathname === '/settings/') return true;
  if (pathname === '/settings/usage' || pathname.startsWith('/settings/usage/')) return true;
  if (pathname === '/settings/users' || pathname.startsWith('/settings/users/')) return true;
  return false;
}

function isHelpRoute(pathname: string): boolean {
  return pathname === '/help' || pathname.startsWith('/help/');
}

const HELP_DOCUMENTATION = { label: 'Documentation', icon: FileText };
const HELP_SHORTCUTS: NavItem = {
  to: '/help/shortcuts',
  label: 'Keyboard shortcuts',
  icon: Keyboard,
};
const HELP_ABOUT: NavItem = {
  to: '/help/about',
  label: 'About',
  icon: Info,
};

function readSidebarCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1';
  } catch {
    return false;
  }
}

function navLinkClass({
  isActive,
  collapsed,
}: {
  isActive: boolean;
  collapsed: boolean;
}) {
  return cn(
    'flex items-center rounded-md font-body text-sm transition-colors duration-fast',
    collapsed ? 'justify-center px-2 py-2.5' : 'gap-3 px-3 py-2',
    isActive
      ? 'bg-accent-muted text-accent'
      : 'text-text-secondary hover:bg-paper-200 hover:text-text-primary',
  );
}

function SidebarLink({ item, collapsed }: { item: NavItem; collapsed: boolean }) {
  const { to, label, icon: Icon, end } = item;
  return (
    <NavLink
      to={to}
      end={end}
      aria-label={collapsed ? label : undefined}
      title={collapsed ? label : undefined}
      className={({ isActive }) => navLinkClass({ isActive, collapsed })}
    >
      <Icon className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
      {!collapsed && <span>{label}</span>}
    </NavLink>
  );
}

function DocsSidebarLink({ collapsed }: { collapsed: boolean }) {
  const { label, icon: Icon } = HELP_DOCUMENTATION;
  return (
    <a
      href={DOCS_URL}
      target="_blank"
      rel="noreferrer"
      aria-label={collapsed ? label : undefined}
      title={collapsed ? label : undefined}
      className={navLinkClass({ isActive: false, collapsed })}
    >
      <Icon className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
      {!collapsed && <span>{label}</span>}
    </a>
  );
}

function isChatRoute(pathname: string): boolean {
  return pathname === '/chat' || pathname.startsWith('/chat/');
}

function isBrowserRoute(pathname: string): boolean {
  return pathname === '/browser' || pathname.startsWith('/browser/');
}

function isBoardRoute(pathname: string): boolean {
  return /^\/boards\/[^/]+\/?$/.test(pathname);
}

export function AppShell() {
  const { user, logout, desktopMode } = useSession();
  const openTicket = useOpenTicket();
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const chatLayout = isChatRoute(pathname);
  const browserLayout = isBrowserRoute(pathname);
  const boardLayout = isBoardRoute(pathname);
  const fillLayout = chatLayout || browserLayout;

  // The shell is viewport-height; `main` is the page scroller, so the
  // sidebar stays put and drawers' scroll lock has no window scrollbar to
  // remove (which used to shift the layout when a drawer opened).
  const mainRef = useRef<HTMLElement>(null);
  useEffect(() => {
    mainRef.current?.scrollTo?.({ top: 0 });
  }, [pathname]);

  const [sidebarCollapsed, setSidebarCollapsed] = useState(readSidebarCollapsed);
  const onSystemRoute = isSystemRoute(pathname);
  const onHelpRoute = isHelpRoute(pathname);
  const [systemOpen, setSystemOpen] = useState(onSystemRoute);
  const [helpOpen, setHelpOpen] = useState(onHelpRoute);
  useEffect(() => {
    if (onSystemRoute) setSystemOpen(true);
  }, [onSystemRoute]);
  useEffect(() => {
    if (onHelpRoute) setHelpOpen(true);
  }, [onHelpRoute]);

  useEffect(() => {
    try {
      localStorage.setItem(
        SIDEBAR_COLLAPSED_KEY,
        sidebarCollapsed ? '1' : '0',
      );
    } catch {
      /* ignore quota / private mode */
    }
  }, [sidebarCollapsed]);

  const toggleSidebar = useCallback(() => {
    setSidebarCollapsed((prev) => !prev);
  }, []);

  const isAdmin = user?.role === 'admin';
  const systemItems = SYSTEM_ITEMS.filter((item) => {
    if (item.desktopOnly && !isDesktopShell()) return false;
    if (desktopMode && item.to === '/settings/users') return false;
    return !item.adminOnly || isAdmin;
  });
  const showSystem = systemItems.length > 0;
  const workNavItems = WORK_NAV_ITEMS.filter((item) => {
    if (item.desktopOnly && !isDesktopShell()) return false;
    return !item.adminOnly || showSystem;
  });

  const expandWithGroup = useCallback((group: 'system' | 'help') => {
    setSidebarCollapsed(false);
    if (group === 'system') setSystemOpen(true);
    else setHelpOpen(true);
  }, []);

  return (
    <div
      data-testid="app-shell-root"
      className="coppice-grain flex h-svh overflow-hidden bg-background"
    >
      {boardLayout && <SkipToBoard />}
      <aside
        data-testid="app-shell-sidebar"
        data-collapsed={sidebarCollapsed ? 'true' : 'false'}
        className={cn(
          'flex shrink-0 flex-col border-r border-border bg-surface transition-[width] duration-200 ease-out',
          sidebarCollapsed ? 'w-[4.25rem]' : 'w-56',
        )}
        aria-label="Application sidebar"
      >
        <div
          data-testid="app-shell-sidebar-brand"
          className={cn(
            'flex h-14 shrink-0 items-center border-b border-border',
            sidebarCollapsed ? 'justify-center px-2' : 'gap-3 px-4',
          )}
        >
          <BrandLogo size={32} className="h-8 w-8 shrink-0" />
          {!sidebarCollapsed && (
            <span className="font-display text-lg font-semibold tracking-tight text-text-primary">
              Coppice
            </span>
          )}
        </div>

        <SidebarSearch collapsed={sidebarCollapsed} />

        <nav
          className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto p-2"
          aria-label="Main"
        >
          <div
            data-testid="nav-zone-work"
            className="flex flex-col gap-0.5"
          >
            {workNavItems.map((item) => (
              <SidebarLink key={item.to} item={item} collapsed={sidebarCollapsed} />
            ))}
          </div>

          <div className="min-h-2 flex-1" aria-hidden />

          <div
            data-testid="nav-zone-footer"
            className="flex flex-col gap-0.5 border-t border-border pt-2"
          >
            {showSystem ? (
              sidebarCollapsed ? (
                <button
                  type="button"
                  data-testid="nav-group-system-collapsed"
                  onClick={() => expandWithGroup('system')}
                  aria-label={SYSTEM_LABEL}
                  title={SYSTEM_LABEL}
                  className={cn(
                    navLinkClass({ isActive: onSystemRoute, collapsed: true }),
                    'w-full',
                  )}
                >
                  <Wrench className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
                </button>
              ) : (
                <div data-testid="nav-group-system">
                  <button
                    type="button"
                    onClick={() => setSystemOpen((open) => !open)}
                    aria-expanded={systemOpen}
                    aria-controls="nav-group-system-items"
                    className={cn(
                      navLinkClass({ isActive: false, collapsed: false }),
                      'w-full',
                      onSystemRoute && !systemOpen && 'text-accent',
                    )}
                  >
                    <Wrench className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
                    <span className="flex-1 text-left">{SYSTEM_LABEL}</span>
                    {systemOpen ? (
                      <ChevronDown className="h-4 w-4 shrink-0" aria-hidden />
                    ) : (
                      <ChevronRight className="h-4 w-4 shrink-0" aria-hidden />
                    )}
                  </button>
                  {systemOpen ? (
                    <div
                      id="nav-group-system-items"
                      className="mt-0.5 flex flex-col gap-0.5 pl-4"
                    >
                      {systemItems.map((child) => (
                        <SidebarLink key={child.to} item={child} collapsed={false} />
                      ))}
                    </div>
                  ) : null}
                </div>
              )
            ) : null}

            {sidebarCollapsed ? (
              <button
                type="button"
                data-testid="nav-group-help-collapsed"
                onClick={() => expandWithGroup('help')}
                aria-label="Help"
                title="Help"
                className={cn(
                  navLinkClass({ isActive: onHelpRoute, collapsed: true }),
                  'w-full',
                )}
              >
                <CircleHelp className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
              </button>
            ) : (
              <div data-testid="nav-group-help">
                <button
                  type="button"
                  onClick={() => setHelpOpen((open) => !open)}
                  aria-expanded={helpOpen}
                  aria-controls="nav-group-help-items"
                  className={cn(
                    navLinkClass({ isActive: false, collapsed: false }),
                    'w-full',
                    onHelpRoute && !helpOpen && 'text-accent',
                  )}
                >
                  <CircleHelp className="h-[1.125rem] w-[1.125rem] shrink-0" aria-hidden />
                  <span className="flex-1 text-left">Help</span>
                  {helpOpen ? (
                    <ChevronDown className="h-4 w-4 shrink-0" aria-hidden />
                  ) : (
                    <ChevronRight className="h-4 w-4 shrink-0" aria-hidden />
                  )}
                </button>
                {helpOpen ? (
                  <div
                    id="nav-group-help-items"
                    className="mt-0.5 flex flex-col gap-0.5 pl-4"
                  >
                    <DocsSidebarLink collapsed={false} />
                    <SidebarLink item={HELP_SHORTCUTS} collapsed={false} />
                    <SidebarLink item={HELP_ABOUT} collapsed={false} />
                  </div>
                ) : null}
              </div>
            )}
          </div>
        </nav>

        <div className="shrink-0 border-t border-border p-2">
          <button
            type="button"
            onClick={toggleSidebar}
            className={cn(
              'flex w-full items-center rounded-md font-body text-sm text-text-secondary transition-colors duration-fast hover:bg-paper-200 hover:text-text-primary',
              sidebarCollapsed ? 'justify-center px-2 py-2.5' : 'gap-3 px-3 py-2',
            )}
            aria-expanded={!sidebarCollapsed}
            aria-label={
              sidebarCollapsed ? 'Expand sidebar' : 'Collapse sidebar'
            }
          >
            {sidebarCollapsed ? (
              <PanelLeftOpen className="h-[1.125rem] w-[1.125rem] shrink-0" />
            ) : (
              <>
                <PanelLeftClose className="h-[1.125rem] w-[1.125rem] shrink-0" />
                <span>Collapse</span>
              </>
            )}
          </button>
        </div>
      </aside>

      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <DesktopNavigateListener />
        <DesktopUpdateBanner />
        <header
          data-testid="app-shell-topbar"
          className="flex h-14 shrink-0 items-center justify-end gap-2 border-b border-border bg-surface px-4 sm:gap-4 sm:px-6"
        >
          {chatLayout ? (
            <div className="mr-auto flex min-w-0 items-center gap-3">
              <h1 className="shrink-0 font-display text-lg font-semibold tracking-tight text-text-primary">
                Chat
              </h1>
              {!desktopMode && (
                <span className="hidden truncate font-body text-sm text-text-secondary sm:inline">
                  {user?.email}
                </span>
              )}
            </div>
          ) : browserLayout ? (
            <div className="mr-auto flex min-w-0 items-center gap-3">
              <h1 className="shrink-0 font-display text-lg font-semibold tracking-tight text-text-primary">
                Browser
              </h1>
            </div>
          ) : !desktopMode ? (
            <span className="mr-auto hidden truncate font-body text-sm text-text-secondary sm:inline">
              {user?.email}
            </span>
          ) : (
            <span className="mr-auto" />
          )}
          <ThemeToggle />
          {!desktopMode && (
            <button
              type="button"
              onClick={() => void logout()}
              className="inline-flex items-center gap-2 rounded-md border border-border px-3 py-1.5 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-border-strong hover:text-text-primary"
            >
              <LogOut className="h-4 w-4 shrink-0" aria-hidden />
              Sign out
            </button>
          )}
          {user && (
            <NotificationBell
              userId={user.id}
              onOpenTicket={openTicket}
              onOpenPath={(path) => void navigate(path)}
            />
          )}
        </header>

        <main
          ref={mainRef}
          className={cn(
            fillLayout
              ? 'flex min-h-0 flex-1 flex-col overflow-hidden px-4 py-3'
              : 'min-h-0 w-full flex-1 overflow-y-auto px-8 py-8',
          )}
          data-testid="app-shell-main"
          data-layout={
            browserLayout
              ? 'browser'
              : chatLayout
                ? 'chat'
                : boardLayout
                  ? 'board'
                  : 'default'
          }
        >
          <Outlet />
        </main>
      </div>
    </div>
  );
}

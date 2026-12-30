export type DesktopAppInfo = {
  version: string;
  platform: string;
  arch: string;
  /** True only for a signed macOS build that installs updates in place. */
  macInPlaceUpdates: boolean;
};

export type DesktopUpdateInfo =
  | { kind: 'linux'; version: string }
  | { kind: 'download'; version: string; url: string; reason?: string }
  | { kind: 'ready'; version: string }
  | { kind: 'move'; version: string };

export type DesktopUpdateSettings = {
  automaticUpdates: boolean;
};

export type DesktopUpdateCheck =
  | { status: 'up-to-date' }
  | { status: 'available'; version: string }
  | { status: 'downloading'; version: string }
  | { status: 'ready'; version: string }
  | { status: 'failed'; reason: string }
  | { status: 'error' };

export type AgentBrowserTab = {
  id: string;
  title: string;
  url: string;
  loading: boolean;
  error: string | null;
  canGoBack: boolean;
  canGoForward: boolean;
};

export type AgentBrowserHolder = {
  agentName: string;
  contextLabel: string;
  mode: string;
};

export type AgentBrowserState = {
  activeTabId: string | null;
  tabs: AgentBrowserTab[];
  holder: AgentBrowserHolder | null;
  paused: boolean;
};

export type AgentBrowserBounds = {
  x: number;
  y: number;
  width: number;
  height: number;
};

export type AgentBrowserBridge = {
  getState: () => Promise<AgentBrowserState>;
  createTab: (url?: string) => Promise<AgentBrowserTab>;
  closeTab: (tabId: string) => Promise<AgentBrowserState>;
  selectTab: (tabId: string) => Promise<AgentBrowserTab | null>;
  navigate: (tabId: string, url: string) => Promise<AgentBrowserTab | null>;
  goBack: (tabId: string) => Promise<AgentBrowserTab | null>;
  goForward: (tabId: string) => Promise<AgentBrowserTab | null>;
  reload: (tabId: string) => Promise<AgentBrowserTab | null>;
  setBounds: (bounds: AgentBrowserBounds) => Promise<AgentBrowserBounds>;
  show: () => Promise<void>;
  hide: () => Promise<void>;
  clearData: (options?: { origin?: string }) => Promise<{ cleared: boolean; origin: string | null }>;
  takeOver: () => Promise<AgentBrowserState>;
  handBack: () => Promise<AgentBrowserState>;
  onState: (listener: (state: AgentBrowserState) => void) => () => void;
};

export type CoppiceDesktopBridge = {
  pickDirectory: () => Promise<string | null>;
  appInfo?: () => Promise<DesktopAppInfo>;
  getUpdateInfo?: () => Promise<DesktopUpdateInfo | null>;
  onUpdateInfo?: (listener: (info: DesktopUpdateInfo | null) => void) => () => void;
  /** Help menu navigate events (in-window SPA routes only). */
  onNavigate?: (listener: (path: string) => void) => () => void;
  getUpdateSettings?: () => Promise<DesktopUpdateSettings>;
  setUpdateSettings?: (settings: DesktopUpdateSettings) => Promise<DesktopUpdateSettings>;
  checkForUpdates?: () => Promise<DesktopUpdateCheck>;
  restartToUpdate?: () => Promise<void>;
  moveToApplications?: () => Promise<{ moved: boolean }>;
  /** `process.platform` from the Electron shell (`darwin`, `linux`, …). */
  platform?: string;
  showItemInFolder?: (filePath: string) => Promise<void>;
  agentBrowser?: AgentBrowserBridge;
};

declare global {
  interface Window {
    coppiceDesktop?: CoppiceDesktopBridge;
  }
}

export function isDesktopShell(): boolean {
  return typeof window !== 'undefined' && window.coppiceDesktop != null;
}

export async function pickDirectory(): Promise<string | null> {
  if (!window.coppiceDesktop?.pickDirectory) {
    return null;
  }
  return window.coppiceDesktop.pickDirectory();
}

export function revealFileLabel(platform: string | undefined): string {
  return platform === 'darwin' ? 'Reveal in Finder' : 'Reveal in file manager';
}

export async function revealFileInFolder(filePath: string): Promise<void> {
  await window.coppiceDesktop?.showItemInFolder?.(filePath);
}

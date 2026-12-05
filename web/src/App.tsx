import { useCallback } from 'react';
import {
  BrowserRouter,
  Navigate,
  Route,
  Routes,
} from 'react-router-dom';
import { QueryClientProvider } from '@tanstack/react-query';
import { AppShell } from './components/AppShell';
import { ConfirmProvider } from './components/ui/confirm-dialog';
import { ToastProvider, useToast } from './components/ToastProvider';
import { ProtectedRoute } from './components/ProtectedRoute';
import { AgentsPage } from './features/agents/AgentsPage';
import { AuthProvider } from './features/auth/AuthProvider';
import { useSession } from './features/auth/useSession';
import { LoginPage } from './features/auth/LoginPage';
import { BoardPage } from './features/board/BoardPage';
import { BoardEntryRedirect } from './features/boards/BoardEntryRedirect';
import { BoardPickerPage } from './features/boards/BoardPickerPage';
import { PluginBuilderPage } from './features/plugins/PluginBuilderPage';
import { PluginsPage } from './features/plugins/PluginsPage';
import { RepositoriesPage } from './features/repos/RepositoriesPage';
import { UsersPage } from './features/users/UsersPage';
import { CodeReviewPage } from './features/code/CodeReviewPage';
import { ChatPage } from './features/chat/ChatPage';
import { KnowledgePage } from './features/knowledge/KnowledgePage';
import { LogsPage } from './features/logs/LogsPage';
import { BrowserPage } from './features/browser/BrowserPage';
import { SettingsPage } from './features/settings/SettingsPage';
import { UsagePage } from './features/usage/UsagePage';
import {
  BackupPage,
  ConnectorsPage,
  LegacyLogsRedirect,
  LegacyToolsRedirect,
  UpdatesPage,
} from './features/system/SystemPages';
import { KeyboardProvider } from './features/keyboard/KeyboardProvider';
import { AboutPage } from './features/help/AboutPage';
import { KeyboardShortcutsPage } from './features/keyboard/KeyboardShortcutsPage';
import { TicketDeepLinkPage } from './features/tickets/TicketDeepLinkPage';
import { useOpenTicket } from './features/tickets/useOpenTicket';
import {
  useEventSocket,
  type AgentRunFinishedPayload,
} from './features/ws/useEventSocket';
import { queryClient } from './lib/query-client';

function EventSocketBridge() {
  const { user } = useSession();
  const toast = useToast();
  const openTicket = useOpenTicket();

  const handleRunFinished = useCallback(
    (payload: AgentRunFinishedPayload) => {
      if (payload.status === 'succeeded' || payload.status === 'blocked') {
        toast.success(`Agent run ${payload.status}`);
        return;
      }

      toast.error(`Agent run ${payload.status}`, {
        persistent: true,
        onClick: () => {
          void openTicket(payload.ticket_id);
        },
      });
    },
    [openTicket, toast],
  );

  useEventSocket({
    enabled: Boolean(user),
    onRunFinished: handleRunFinished,
  });

  return null;
}

function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
      <ConfirmProvider>
      <BrowserRouter>
        <AuthProvider>
          <KeyboardProvider>
            <EventSocketBridge />
            <Routes>
            <Route path="/login" element={<LoginPage />} />
            <Route element={<ProtectedRoute />}>
              <Route element={<AppShell />}>
                <Route path="/" element={<BoardEntryRedirect />} />
                <Route path="/boards" element={<BoardPickerPage />} />
                <Route
                  path="/boards/:boardId"
                  element={<BoardPage />}
                />
                <Route
                  path="/tickets/:ticketId"
                  element={<TicketDeepLinkPage />}
                />
                <Route path="/agents" element={<AgentsPage />} />
                <Route path="/chat" element={<ChatPage />} />
                <Route path="/chat/new/:agentId" element={<ChatPage />} />
                <Route path="/chat/:sessionId" element={<ChatPage />} />
                <Route path="/knowledge" element={<KnowledgePage />} />
                <Route path="/browser" element={<BrowserPage />} />
                <Route
                  path="/settings/repositories"
                  element={<RepositoriesPage />}
                />
                <Route path="/settings/plugins" element={<PluginsPage />} />
                <Route path="/settings/plugins/build" element={<PluginBuilderPage />} />
                <Route path="/settings/users" element={<UsersPage />} />
                <Route path="/settings/usage" element={<UsagePage />} />
                <Route path="/system" element={<Navigate to="/system/backup" replace />} />
                <Route path="/system/backup" element={<BackupPage />} />
                <Route path="/system/connectors" element={<ConnectorsPage />} />
                <Route path="/system/logs" element={<LogsPage />} />
                <Route path="/system/updates" element={<UpdatesPage />} />
                <Route path="/logs" element={<LegacyLogsRedirect />} />
                <Route path="/settings" element={<SettingsPage />} />
                <Route path="/help/shortcuts" element={<KeyboardShortcutsPage />} />
                <Route path="/help/about" element={<AboutPage />} />
                <Route path="/tools" element={<LegacyToolsRedirect />} />
              </Route>
              <Route path="/code" element={<CodeReviewPage />} />
            </Route>
            <Route path="*" element={<Navigate to="/" replace />} />
            </Routes>
          </KeyboardProvider>
        </AuthProvider>
      </BrowserRouter>
      </ConfirmProvider>
      </ToastProvider>
    </QueryClientProvider>
  );
}

export default App;

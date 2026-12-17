import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { IntlProvider } from 'react-intl';
import { AppEvents } from '../../constants/events';
import type { SessionListItem } from '../../acp/sessions';

const renameMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const archiveMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const unarchiveMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const deleteMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const handleNavClickMock = vi.hoisted(() => vi.fn());
const handleSessionClickMock = vi.hoisted(() => vi.fn());
const fetchSessionsMock = vi.hoisted(() => vi.fn());

const navState = vi.hoisted(() => ({
  recentSessions: [] as SessionListItem[],
  archivedSessions: [] as SessionListItem[],
  activeSessionId: 'sess-1' as string | undefined,
}));

vi.mock('react-router', () => ({
  useLocation: () => ({ pathname: '/pair' }),
}));

vi.mock('./NavigationContext', () => ({
  useNavigationContext: () => ({ isNavExpanded: true }),
}));

vi.mock('../ConfigContext', () => ({
  useConfig: () => ({ extensionsList: [] }),
}));

vi.mock('../ui/Tooltip', () => ({
  Tooltip: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  TooltipTrigger: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  TooltipContent: () => null,
}));

vi.mock('../../acp/sessions', () => ({
  acpRenameSession: renameMock,
  acpArchiveSession: archiveMock,
  acpUnarchiveSession: unarchiveMock,
  acpDeleteSession: deleteMock,
}));

vi.mock('../../hooks/useNavigationSessions', () => ({
  useNavigationSessions: () => ({
    recentSessions: navState.recentSessions,
    archivedSessions: navState.archivedSessions,
    recentSessionsByProject: [],
    isLoadingSessions: false,
    activeSessionId: navState.activeSessionId,
    fetchSessions: fetchSessionsMock,
    handleNavClick: handleNavClickMock,
    handleSessionClick: handleSessionClickMock,
  }),
}));

import { Navigation } from './NavigationPanel';

function renderNavigation() {
  return render(
    <IntlProvider locale="en" messages={{}}>
      <Navigation activeLiveVoiceSessionId={null} />
    </IntlProvider>
  );
}

describe('Navigation sidebar chat context menu', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    navState.activeSessionId = 'sess-1';
    navState.recentSessions = [
      {
        id: 'sess-1',
        name: 'Research Thread',
        workingDir: '/work',
        updatedAt: '2026-12-17T00:00:00Z',
        createdAt: '2026-12-17T00:00:00Z',
        messageCount: 4,
      },
    ];
    navState.archivedSessions = [
      {
        id: 'sess-arch',
        name: 'Old Thread',
        workingDir: '/work',
        updatedAt: '2026-12-16T00:00:00Z',
        createdAt: '2026-12-16T00:00:00Z',
        archivedAt: '2026-12-16T12:00:00Z',
        messageCount: 2,
      },
    ];
  });

  it('opens right-click menu with Rename, Archive, and Delete and renames inline', async () => {
    const renamedEvents: CustomEvent[] = [];
    const listener = (e: Event) => renamedEvents.push(e as CustomEvent);
    window.addEventListener(AppEvents.SESSION_RENAMED, listener);

    renderNavigation();

    fireEvent.contextMenu(screen.getByText('Research Thread'), { clientX: 80, clientY: 120 });

    expect(screen.getByRole('menu')).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Rename' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Archive' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Delete' })).toBeTruthy();

    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));

    const input = screen.getByLabelText('Rename') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'Renamed Thread' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(renameMock).toHaveBeenCalledWith('sess-1', 'Renamed Thread');
    });
    expect(renamedEvents.length).toBe(1);
    expect(renamedEvents[0].detail).toMatchObject({
      sessionId: 'sess-1',
      newName: 'Renamed Thread',
    });

    window.removeEventListener(AppEvents.SESSION_RENAMED, listener);
  });

  it('archives an active chat via right-click and navigates home', async () => {
    const archivedEvents: CustomEvent[] = [];
    const listener = (e: Event) => archivedEvents.push(e as CustomEvent);
    window.addEventListener(AppEvents.SESSION_ARCHIVED, listener);

    renderNavigation();

    fireEvent.contextMenu(screen.getByText('Research Thread'), { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive' }));

    await waitFor(() => {
      expect(archiveMock).toHaveBeenCalledWith('sess-1');
    });
    expect(archivedEvents.length).toBe(1);
    expect(archivedEvents[0].detail).toEqual({ sessionId: 'sess-1', archived: true });
    expect(handleNavClickMock).toHaveBeenCalledWith('/');

    window.removeEventListener(AppEvents.SESSION_ARCHIVED, listener);
  });

  it('requires delete confirmation before deleting a chat via right-click', async () => {
    const deletedEvents: CustomEvent[] = [];
    const listener = (e: Event) => deletedEvents.push(e as CustomEvent);
    window.addEventListener(AppEvents.SESSION_DELETED, listener);

    renderNavigation();

    fireEvent.contextMenu(screen.getByText('Research Thread'), { clientX: 80, clientY: 120 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(deleteMock).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('menuitem', { name: 'Confirm delete' }));

    await waitFor(() => {
      expect(deleteMock).toHaveBeenCalledWith('sess-1');
    });
    expect(deletedEvents.length).toBe(1);
    expect(deletedEvents[0].detail).toEqual({ sessionId: 'sess-1' });
    expect(handleNavClickMock).toHaveBeenCalledWith('/');

    window.removeEventListener(AppEvents.SESSION_DELETED, listener);
  });

  it('shows Unarchive on archived chats in the collapsible Archived section', async () => {
    renderNavigation();

    fireEvent.click(screen.getByText('Archived (1)'));
    fireEvent.contextMenu(screen.getByText('Old Thread'), { clientX: 80, clientY: 200 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Unarchive' }));

    await waitFor(() => {
      expect(unarchiveMock).toHaveBeenCalledWith('sess-arch');
    });
  });
});

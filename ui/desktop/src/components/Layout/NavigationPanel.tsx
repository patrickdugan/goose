import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useLocation } from 'react-router';
import {
  Archive,
  ArchiveRestore,
  AudioLines,
  Check,
  ChevronDown,
  ChevronRight,
  MoreHorizontal,
  Pencil,
  Trash2,
  X,
} from 'lucide-react';
import { motion } from 'framer-motion';
import { useNavigationContext } from './NavigationContext';
import { useConfig } from '../ConfigContext';
import { useNavigationSessions } from '../../hooks/useNavigationSessions';
import {
  NAV_ITEMS,
  SETTINGS_NAV_ITEM,
  getNavItemLabel,
  type NavItem,
} from '../../hooks/useNavigationItems';
import { AppEvents } from '../../constants/events';
import { InlineEditText } from '../common/InlineEditText';
import { SessionIndicators } from '../SessionIndicators';
import {
  acpArchiveSession,
  acpDeleteSession,
  acpRenameSession,
  acpUnarchiveSession,
  type SessionListItem,
} from '../../acp/sessions';
import { Tooltip, TooltipContent, TooltipTrigger } from '../ui/Tooltip';
import { formatMessageTimestamp } from '../../utils/timeUtils';
import { cn } from '../../utils';
import type { ProjectGroup } from '../../utils/projectSessions';
import { defineMessages, useIntl } from '../../i18n';

type StreamState = 'idle' | 'loading' | 'streaming' | 'error';

interface SessionStatus {
  streamState: StreamState;
  hasUnreadActivity: boolean;
}

interface ContextMenuState {
  session: SessionListItem;
  x: number;
  y: number;
  isStreaming: boolean;
}

const MENU_WIDTH_PX = 196;
const MENU_HEIGHT_PX = 148;
const VIEWPORT_PADDING_PX = 8;

const i18n = defineMessages({
  chats: {
    id: 'navigationPanel.chats',
    defaultMessage: 'Chats',
  },
  archivedChats: {
    id: 'navigationPanel.archivedChats',
    defaultMessage: 'Archived ({count})',
  },
  noChats: {
    id: 'navigationPanel.noChats',
    defaultMessage: 'No recent chats',
  },
  loadingChats: {
    id: 'navigationPanel.loadingChats',
    defaultMessage: 'Loading chats…',
  },
  untitledSession: {
    id: 'navigationPanel.untitledSession',
    defaultMessage: 'Untitled session',
  },
  metaModel: {
    id: 'navigationPanel.metaModel',
    defaultMessage: 'Model',
  },
  metaDirectory: {
    id: 'navigationPanel.metaDirectory',
    defaultMessage: 'Directory',
  },
  metaStatus: {
    id: 'navigationPanel.metaStatus',
    defaultMessage: 'Status',
  },
  metaCreated: {
    id: 'navigationPanel.metaCreated',
    defaultMessage: 'Created',
  },
  metaUpdated: {
    id: 'navigationPanel.metaUpdated',
    defaultMessage: 'Updated',
  },
  statusStreaming: {
    id: 'navigationPanel.statusStreaming',
    defaultMessage: 'Streaming',
  },
  statusError: {
    id: 'navigationPanel.statusError',
    defaultMessage: 'Error',
  },
  statusUnread: {
    id: 'navigationPanel.statusUnread',
    defaultMessage: 'Unread activity',
  },
  statusIdle: {
    id: 'navigationPanel.statusIdle',
    defaultMessage: 'Idle',
  },
  returnToActiveLiveVoice: {
    id: 'liveVoice.returnToActive',
    defaultMessage: 'Return to active Live voice',
  },
  chatActions: {
    id: 'navigationPanel.chatActions',
    defaultMessage: 'Chat actions',
  },
  renameChat: {
    id: 'navigationPanel.renameChat',
    defaultMessage: 'Rename',
  },
  archiveChat: {
    id: 'navigationPanel.archiveChat',
    defaultMessage: 'Archive',
  },
  unarchiveChat: {
    id: 'navigationPanel.unarchiveChat',
    defaultMessage: 'Unarchive',
  },
  deleteChat: {
    id: 'navigationPanel.deleteChat',
    defaultMessage: 'Delete',
  },
  confirmDeleteChat: {
    id: 'navigationPanel.confirmDeleteChat',
    defaultMessage: 'Confirm delete',
  },
  cancelDeleteChat: {
    id: 'navigationPanel.cancelDeleteChat',
    defaultMessage: 'Cancel',
  },
  streamingDisabledHint: {
    id: 'navigationPanel.streamingDisabledHint',
    defaultMessage: 'Wait for active response to finish',
  },
});

const navItemClass = (active: boolean) =>
  cn(
    'flex flex-row items-center gap-3 outline-none no-drag w-full',
    'rounded-full px-3 py-2 text-sm font-medium transition-colors',
    active
      ? 'bg-background-tertiary text-text-primary'
      : 'text-text-primary hover:bg-background-tertiary/60'
  );

interface NavRowProps {
  item: NavItem;
  active: boolean;
  onClick: () => void;
}

const NavRow: React.FC<NavRowProps> = ({ item, active, onClick }) => {
  const intl = useIntl();
  const Icon = item.icon;
  return (
    <button onClick={onClick} className={navItemClass(active)}>
      <Icon className="w-5 h-5 flex-shrink-0 text-text-secondary" />
      <span className="text-left flex-1 truncate">{getNavItemLabel(item, intl)}</span>
    </button>
  );
};

interface SessionRowProps {
  session: SessionListItem;
  active: boolean;
  isLiveVoiceActive: boolean;
  status: SessionStatus | undefined;
  forceEdit: boolean;
  onForceEditHandled: () => void;
  onClick: () => void;
  onOpenContextMenu: (session: SessionListItem, x: number, y: number, isStreaming: boolean) => void;
  onRenamed: () => void;
}

const formatTimestamp = (value?: string): string | null => {
  if (!value) return null;
  const parsed = Date.parse(value);
  if (Number.isNaN(parsed)) return null;
  return formatMessageTimestamp(parsed / 1000);
};

const MetaRow: React.FC<{ label: string; value: string }> = ({ label, value }) => (
  <div className="flex gap-2">
    <span className="text-text-inverse/60 flex-shrink-0">{label}</span>
    <span className="text-right ml-auto break-all">{value}</span>
  </div>
);

interface SessionTooltipContentProps {
  session: SessionListItem;
  statusLabel: string;
}

const SessionTooltipContent: React.FC<SessionTooltipContentProps> = ({ session, statusLabel }) => {
  const intl = useIntl();
  const model = session.modelId
    ? session.providerId
      ? `${session.modelId} (${session.providerId})`
      : session.modelId
    : session.providerId;
  const created = formatTimestamp(session.createdAt);
  const updated = formatTimestamp(session.lastMessageAt ?? session.updatedAt);

  return (
    <div className="flex flex-col gap-1 text-xs">
      <div className="font-medium break-words">
        {session.name || intl.formatMessage(i18n.untitledSession)}
      </div>
      <div className="flex flex-col gap-0.5">
        {model && <MetaRow label={intl.formatMessage(i18n.metaModel)} value={model} />}
        {session.workingDir && (
          <MetaRow label={intl.formatMessage(i18n.metaDirectory)} value={session.workingDir} />
        )}
        <MetaRow label={intl.formatMessage(i18n.metaStatus)} value={statusLabel} />
        {created && <MetaRow label={intl.formatMessage(i18n.metaCreated)} value={created} />}
        {updated && <MetaRow label={intl.formatMessage(i18n.metaUpdated)} value={updated} />}
      </div>
    </div>
  );
};

const SessionRow: React.FC<SessionRowProps> = ({
  session,
  active,
  isLiveVoiceActive,
  status,
  forceEdit,
  onForceEditHandled,
  onClick,
  onOpenContextMenu,
  onRenamed,
}) => {
  const intl = useIntl();
  const [isEditing, setIsEditing] = useState(false);
  const [inlineDraft, setInlineDraft] = useState(session.name);
  const [isManualRename, setIsManualRename] = useState(false);
  const [isSavingRename, setIsSavingRename] = useState(false);
  const [tooltipOpen, setTooltipOpen] = useState(false);
  const isStreaming = status?.streamState === 'streaming';
  const hasError = status?.streamState === 'error';
  const hasUnread = status?.hasUnreadActivity ?? false;

  useEffect(() => {
    if (forceEdit && !isStreaming) {
      setInlineDraft(session.name);
      setIsManualRename(true);
      setIsEditing(true);
      setTooltipOpen(false);
      onForceEditHandled();
    }
  }, [forceEdit, isStreaming, session.name, onForceEditHandled]);

  const statusLabel = isStreaming
    ? intl.formatMessage(i18n.statusStreaming)
    : hasError
      ? intl.formatMessage(i18n.statusError)
      : hasUnread
        ? intl.formatMessage(i18n.statusUnread)
        : intl.formatMessage(i18n.statusIdle);

  const commitManualRename = useCallback(async () => {
    if (isSavingRename) return;
    const trimmed = inlineDraft.trim();
    if (!trimmed || trimmed === session.name) {
      setIsManualRename(false);
      setIsEditing(false);
      return;
    }
    setIsSavingRename(true);
    try {
      await acpRenameSession(session.id, trimmed);
      window.dispatchEvent(
        new CustomEvent(AppEvents.SESSION_RENAMED, {
          detail: { sessionId: session.id, newName: trimmed, userInitiated: true },
        })
      );
      onRenamed();
    } catch (error) {
      console.error('Failed to rename session:', error);
    } finally {
      setIsSavingRename(false);
      setIsManualRename(false);
      setIsEditing(false);
    }
  }, [inlineDraft, isSavingRename, onRenamed, session.id, session.name]);

  const handleContextMenu = (event: React.MouseEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    setTooltipOpen(false);
    onOpenContextMenu(session, event.clientX, event.clientY, isStreaming);
  };

  return (
    <Tooltip open={tooltipOpen && !isEditing} onOpenChange={setTooltipOpen} delayDuration={400}>
      <TooltipTrigger asChild>
        <div
          onClick={() => !isEditing && onClick()}
          onContextMenu={handleContextMenu}
          className={cn(
            'group flex items-center gap-1.5 px-3 py-1.5 rounded-full cursor-pointer text-sm',
            'hover:bg-background-tertiary/60 transition-colors',
            active && 'bg-background-tertiary'
          )}
        >
          {isManualRename ? (
            <input
              type="text"
              autoFocus
              disabled={isSavingRename}
              value={inlineDraft}
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => setInlineDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void commitManualRename();
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  setIsManualRename(false);
                  setIsEditing(false);
                }
              }}
              onBlur={() => void commitManualRename()}
              aria-label={intl.formatMessage(i18n.renameChat)}
              className="flex-1 min-w-0 bg-background-primary border border-border-secondary rounded px-1.5 py-0.5 text-sm text-text-primary outline-none"
            />
          ) : (
            <InlineEditText
              value={session.name}
              onSave={async (newName) => {
                await acpRenameSession(session.id, newName);
                window.dispatchEvent(
                  new CustomEvent(AppEvents.SESSION_RENAMED, {
                    detail: { sessionId: session.id, newName, userInitiated: true },
                  })
                );
                onRenamed();
              }}
              placeholder={intl.formatMessage(i18n.untitledSession)}
              disabled={isStreaming}
              singleClickEdit={false}
              className="truncate text-text-primary flex-1 !px-0 !py-0 hover:bg-transparent"
              editClassName="!text-sm"
              onEditStart={() => setIsEditing(true)}
              onEditEnd={() => setIsEditing(false)}
            />
          )}
          {!isEditing && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                const rect = e.currentTarget.getBoundingClientRect();
                setTooltipOpen(false);
                onOpenContextMenu(session, rect.right, rect.bottom + 4, isStreaming);
              }}
              className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-0.5 rounded hover:bg-background-primary text-text-secondary hover:text-text-primary transition-opacity flex-shrink-0"
              aria-label={intl.formatMessage(i18n.chatActions)}
              title={intl.formatMessage(i18n.chatActions)}
            >
              <MoreHorizontal className="w-3.5 h-3.5" />
            </button>
          )}
          {isLiveVoiceActive && (
            <AudioLines
              className="w-3.5 h-3.5 flex-shrink-0 text-blue-500"
              aria-label={intl.formatMessage(i18n.returnToActiveLiveVoice)}
            />
          )}
          <SessionIndicators isStreaming={isStreaming} hasUnread={hasUnread} hasError={hasError} />
        </div>
      </TooltipTrigger>
      <TooltipContent side="right" align="start" className="max-w-xs text-left">
        <SessionTooltipContent session={session} statusLabel={statusLabel} />
      </TooltipContent>
    </Tooltip>
  );
};

interface ChatContextMenuProps {
  menu: ContextMenuState;
  onClose: () => void;
  onRename: (session: SessionListItem) => void;
  onToggleArchive: (session: SessionListItem) => Promise<void>;
  onDelete: (session: SessionListItem) => Promise<void>;
}

const ChatContextMenu: React.FC<ChatContextMenuProps> = ({
  menu,
  onClose,
  onRename,
  onToggleArchive,
  onDelete,
}) => {
  const intl = useIntl();
  const menuRef = useRef<HTMLDivElement>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const isArchived = Boolean(menu.session.archivedAt);

  useEffect(() => {
    setConfirmDelete(false);
    setBusy(false);
  }, [menu.session.id, menu.x, menu.y]);

  useEffect(() => {
    const handlePointerDown = (event: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        onClose();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        onClose();
      }
    };
    const handleDismiss = () => onClose();

    window.addEventListener('mousedown', handlePointerDown);
    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('blur', handleDismiss);
    window.addEventListener('scroll', handleDismiss, true);
    return () => {
      window.removeEventListener('mousedown', handlePointerDown);
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('blur', handleDismiss);
      window.removeEventListener('scroll', handleDismiss, true);
    };
  }, [onClose]);

  const clampedX = Math.max(
    VIEWPORT_PADDING_PX,
    Math.min(menu.x, window.innerWidth - MENU_WIDTH_PX - VIEWPORT_PADDING_PX)
  );
  const clampedY = Math.max(
    VIEWPORT_PADDING_PX,
    Math.min(menu.y, window.innerHeight - MENU_HEIGHT_PX - VIEWPORT_PADDING_PX)
  );

  const disabledReason = menu.isStreaming
    ? intl.formatMessage(i18n.streamingDisabledHint)
    : undefined;

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label={intl.formatMessage(i18n.chatActions)}
      style={{ top: clampedY, left: clampedX, width: MENU_WIDTH_PX }}
      onContextMenu={(e) => e.preventDefault()}
      className="fixed z-50 rounded-lg border border-border-secondary bg-background-primary p-1 shadow-lg text-xs text-text-primary"
    >
      <button
        type="button"
        role="menuitem"
        disabled={menu.isStreaming || busy}
        title={disabledReason}
        onClick={() => {
          onClose();
          onRename(menu.session);
        }}
        className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left hover:bg-background-tertiary disabled:opacity-45 disabled:pointer-events-none transition-colors"
      >
        <Pencil className="h-3.5 w-3.5 text-text-secondary" />
        <span>{intl.formatMessage(i18n.renameChat)}</span>
      </button>

      <button
        type="button"
        role="menuitem"
        disabled={menu.isStreaming || busy}
        title={disabledReason}
        onClick={async () => {
          setBusy(true);
          try {
            await onToggleArchive(menu.session);
            onClose();
          } finally {
            setBusy(false);
          }
        }}
        className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left hover:bg-background-tertiary disabled:opacity-45 disabled:pointer-events-none transition-colors"
      >
        {isArchived ? (
          <ArchiveRestore className="h-3.5 w-3.5 text-text-secondary" />
        ) : (
          <Archive className="h-3.5 w-3.5 text-text-secondary" />
        )}
        <span>
          {intl.formatMessage(isArchived ? i18n.unarchiveChat : i18n.archiveChat)}
        </span>
      </button>

      <div className="my-1 border-t border-border-subtle" />

      {confirmDelete ? (
        <div className="flex items-center gap-1 px-1 py-0.5">
          <button
            type="button"
            role="menuitem"
            disabled={menu.isStreaming || busy}
            onClick={async () => {
              setBusy(true);
              try {
                await onDelete(menu.session);
                onClose();
              } finally {
                setBusy(false);
              }
            }}
            className="flex flex-1 items-center justify-center gap-1 rounded-md bg-red-500/15 px-2 py-1.5 font-medium text-red-500 hover:bg-red-500/25 disabled:opacity-45 transition-colors"
          >
            <Check className="h-3.5 w-3.5" />
            <span>{intl.formatMessage(i18n.confirmDeleteChat)}</span>
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={busy}
            onClick={() => setConfirmDelete(false)}
            aria-label={intl.formatMessage(i18n.cancelDeleteChat)}
            title={intl.formatMessage(i18n.cancelDeleteChat)}
            className="rounded-md p-1.5 text-text-secondary hover:bg-background-tertiary hover:text-text-primary transition-colors"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      ) : (
        <button
          type="button"
          role="menuitem"
          disabled={menu.isStreaming || busy}
          title={disabledReason}
          onClick={() => setConfirmDelete(true)}
          className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-red-500 hover:bg-red-500/15 disabled:opacity-45 disabled:pointer-events-none transition-colors"
        >
          <Trash2 className="h-3.5 w-3.5" />
          <span>{intl.formatMessage(i18n.deleteChat)}</span>
        </button>
      )}
    </div>,
    document.body
  );
};

export const Navigation: React.FC<{
  activeLiveVoiceSessionId: string | null;
}> = ({ activeLiveVoiceSessionId }) => {
  const intl = useIntl();
  const { isNavExpanded } = useNavigationContext();
  const location = useLocation();
  const { extensionsList } = useConfig();

  const appsExtensionEnabled = !!extensionsList.find((ext) => ext.name === 'apps')?.enabled;

  const visibleItems = useMemo<NavItem[]>(() => {
    return NAV_ITEMS.filter((item) => {
      if (item.path === '/apps') return appsExtensionEnabled;
      return true;
    });
  }, [appsExtensionEnabled]);

  const isActive = useCallback((path: string) => location.pathname === path, [location.pathname]);

  const {
    recentSessions,
    archivedSessions,
    recentSessionsByProject,
    isLoadingSessions,
    activeSessionId,
    fetchSessions,
    handleNavClick,
    handleSessionClick,
  } = useNavigationSessions();

  const [sessionStatuses, setSessionStatuses] = useState<Map<string, SessionStatus>>(new Map());
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [renamingSessionId, setRenamingSessionId] = useState<string | null>(null);
  const [isArchivedExpanded, setIsArchivedExpanded] = useState(false);

  useEffect(() => {
    const handleStatusUpdate = (event: Event) => {
      const { sessionId, streamState } = (event as CustomEvent).detail;
      setSessionStatuses((prev) => {
        const existing = prev.get(sessionId);
        const shouldMarkUnread = existing?.streamState === 'streaming' && streamState === 'idle';
        const next = new Map(prev);
        next.set(sessionId, {
          streamState,
          hasUnreadActivity: existing?.hasUnreadActivity || shouldMarkUnread,
        });
        return next;
      });
    };

    window.addEventListener(AppEvents.SESSION_STATUS_UPDATE, handleStatusUpdate);
    return () => window.removeEventListener(AppEvents.SESSION_STATUS_UPDATE, handleStatusUpdate);
  }, []);

  const clearUnread = useCallback((sessionId: string) => {
    setSessionStatuses((prev) => {
      const status = prev.get(sessionId);
      if (status?.hasUnreadActivity) {
        const next = new Map(prev);
        next.set(sessionId, { ...status, hasUnreadActivity: false });
        return next;
      }
      return prev;
    });
  }, []);

  const navFocusRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isNavExpanded) {
      fetchSessions();
      requestAnimationFrame(() => navFocusRef.current?.focus());
    }
  }, [isNavExpanded, fetchSessions]);

  const [isChatsExpanded, setIsChatsExpanded] = useState(true);
  const [collapsedProjects, setCollapsedProjects] = useState<Set<string>>(new Set());

  const toggleProjectCollapsed = useCallback((path: string) => {
    setCollapsedProjects((prev) => {
      const next = new Set(prev);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }, []);

  const handleOpenContextMenu = useCallback(
    (session: SessionListItem, x: number, y: number, isStreaming: boolean) => {
      setContextMenu({ session, x, y, isStreaming });
    },
    []
  );

  const handleCloseContextMenu = useCallback(() => {
    setContextMenu(null);
  }, []);

  const handleToggleArchive = useCallback(
    async (session: SessionListItem) => {
      const willArchive = !session.archivedAt;
      if (willArchive) {
        await acpArchiveSession(session.id);
      } else {
        await acpUnarchiveSession(session.id);
      }
      window.dispatchEvent(
        new CustomEvent(AppEvents.SESSION_ARCHIVED, {
          detail: { sessionId: session.id, archived: willArchive },
        })
      );
      if (willArchive && session.id === activeSessionId) {
        handleNavClick('/');
      }
    },
    [activeSessionId, handleNavClick]
  );

  const handleDeleteSession = useCallback(
    async (session: SessionListItem) => {
      await acpDeleteSession(session.id);
      window.dispatchEvent(
        new CustomEvent(AppEvents.SESSION_DELETED, {
          detail: { sessionId: session.id },
        })
      );
      if (session.id === activeSessionId) {
        handleNavClick('/');
      }
    },
    [activeSessionId, handleNavClick]
  );

  const clearForceEdit = useCallback(() => {
    setRenamingSessionId(null);
  }, []);

  if (!isNavExpanded) return null;

  return (
    <motion.div
      ref={navFocusRef}
      tabIndex={-1}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.15 }}
      className="bg-background-primary outline-none flex flex-col h-full"
    >
      <div className="h-[48px] no-drag" />

      <div className="px-2 flex flex-col gap-0.5">
        {visibleItems.map((item) => (
          <NavRow
            key={item.id}
            item={item}
            active={isActive(item.path)}
            onClick={() => handleNavClick(item.path)}
          />
        ))}
      </div>

      <div className="flex-1 min-h-0 flex flex-col mt-3">
        <button
          onClick={() => setIsChatsExpanded((v) => !v)}
          className="flex items-center gap-1 px-4 py-1 text-xs font-semibold uppercase tracking-wider text-text-secondary hover:text-text-primary transition-colors self-start"
        >
          {isChatsExpanded ? (
            <ChevronDown className="w-3 h-3" />
          ) : (
            <ChevronRight className="w-3 h-3" />
          )}
          <span>{intl.formatMessage(i18n.chats)}</span>
        </button>
        {isChatsExpanded && (
          <div className="flex-1 min-h-0 overflow-y-auto px-2 pb-2 mt-1">
            {recentSessions.length === 0 ? (
              <div className="px-3 py-2 text-xs text-text-secondary">
                {intl.formatMessage(isLoadingSessions ? i18n.loadingChats : i18n.noChats)}
              </div>
            ) : recentSessionsByProject.length > 1 ? (
              recentSessionsByProject.map((group: ProjectGroup) => {
                const isCollapsed = collapsedProjects.has(group.path);
                return (
                  <React.Fragment key={group.path}>
                    <button
                      onClick={() => toggleProjectCollapsed(group.path)}
                      aria-expanded={!isCollapsed}
                      className="flex items-center gap-1 w-full px-3 pt-2 pb-0.5 text-[10px] uppercase tracking-wider text-text-tertiary hover:text-text-secondary transition-colors"
                      title={group.path}
                    >
                      {isCollapsed ? (
                        <ChevronRight className="w-3 h-3 flex-shrink-0" />
                      ) : (
                        <ChevronDown className="w-3 h-3 flex-shrink-0" />
                      )}
                      <span className="truncate">{group.label}</span>
                    </button>
                    {!isCollapsed &&
                      group.sessions.map((session) => (
                        <SessionRow
                          key={session.id}
                          session={session}
                          active={session.id === activeSessionId}
                          isLiveVoiceActive={session.id === activeLiveVoiceSessionId}
                          status={sessionStatuses.get(session.id)}
                          forceEdit={renamingSessionId === session.id}
                          onForceEditHandled={clearForceEdit}
                          onClick={() => {
                            clearUnread(session.id);
                            handleSessionClick(session.id);
                          }}
                          onOpenContextMenu={handleOpenContextMenu}
                          onRenamed={fetchSessions}
                        />
                      ))}
                  </React.Fragment>
                );
              })
            ) : (
              recentSessions.map((session) => (
                <SessionRow
                  key={session.id}
                  session={session}
                  active={session.id === activeSessionId}
                  isLiveVoiceActive={session.id === activeLiveVoiceSessionId}
                  status={sessionStatuses.get(session.id)}
                  forceEdit={renamingSessionId === session.id}
                  onForceEditHandled={clearForceEdit}
                  onClick={() => {
                    clearUnread(session.id);
                    handleSessionClick(session.id);
                  }}
                  onOpenContextMenu={handleOpenContextMenu}
                  onRenamed={fetchSessions}
                />
              ))
            )}

            {archivedSessions.length > 0 && (
              <div className="mt-2 pt-1 border-t border-border-subtle/60">
                <button
                  type="button"
                  onClick={() => setIsArchivedExpanded((v) => !v)}
                  aria-expanded={isArchivedExpanded}
                  className="flex items-center gap-1 w-full px-3 py-1 text-[10px] uppercase tracking-wider text-text-tertiary hover:text-text-secondary transition-colors"
                >
                  {isArchivedExpanded ? (
                    <ChevronDown className="w-3 h-3 flex-shrink-0" />
                  ) : (
                    <ChevronRight className="w-3 h-3 flex-shrink-0" />
                  )}
                  <span className="truncate">
                    {intl.formatMessage(i18n.archivedChats, { count: archivedSessions.length })}
                  </span>
                </button>
                {isArchivedExpanded &&
                  archivedSessions.map((session) => (
                    <SessionRow
                      key={session.id}
                      session={session}
                      active={session.id === activeSessionId}
                      isLiveVoiceActive={session.id === activeLiveVoiceSessionId}
                      status={sessionStatuses.get(session.id)}
                      forceEdit={renamingSessionId === session.id}
                      onForceEditHandled={clearForceEdit}
                      onClick={() => {
                        clearUnread(session.id);
                        handleSessionClick(session.id);
                      }}
                      onOpenContextMenu={handleOpenContextMenu}
                      onRenamed={fetchSessions}
                    />
                  ))}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="px-2 pt-2 pb-2 border-t border-border-secondary">
        <NavRow
          item={SETTINGS_NAV_ITEM}
          active={isActive(SETTINGS_NAV_ITEM.path)}
          onClick={() => handleNavClick(SETTINGS_NAV_ITEM.path)}
        />
      </div>

      {contextMenu && (
        <ChatContextMenu
          menu={contextMenu}
          onClose={handleCloseContextMenu}
          onRename={(session) => setRenamingSessionId(session.id)}
          onToggleArchive={handleToggleArchive}
          onDelete={handleDeleteSession}
        />
      )}
    </motion.div>
  );
};

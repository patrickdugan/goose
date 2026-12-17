import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  Check,
  Clock,
  ExternalLink,
  Pause,
  Play,
  RotateCcw,
  Target,
  X,
} from 'lucide-react';
import { useNavigate } from 'react-router';
import { cn } from '../utils';
import {
  getSessionGoal,
  runSessionGoalAction,
  upsertSessionGoal,
  type SessionGoal,
} from '../acp/goals';

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

const BUDGET_OPTIONS: Array<{ label: string; minutes: number | null }> = [
  { label: 'No limit', minutes: null },
  { label: '15m', minutes: 15 },
  { label: '30m', minutes: 30 },
  { label: '1h', minutes: 60 },
  { label: '2h', minutes: 120 },
  { label: '4h', minutes: 240 },
  { label: '8h', minutes: 480 },
];

export interface GoalStatusBarProps {
  sessionId: string;
  isStreaming: boolean;
  onStop: () => void;
  onResumeGoal: (prompt: string) => void;
  /** Optional latest user message text so `/goal ...` changes immediately re-sync state */
  latestUserText?: string;
}

export const GoalStatusBar: React.FC<GoalStatusBarProps> = ({
  sessionId,
  isStreaming,
  onStop,
  onResumeGoal,
  latestUserText,
}) => {
  const navigate = useNavigate();
  const [goal, setGoal] = useState<SessionGoal | null>(null);
  const [fetchedAtMs, setFetchedAtMs] = useState<number>(() => Date.now());
  const [now, setNow] = useState<number>(() => Date.now());
  const [editing, setEditing] = useState(false);
  const [draftText, setDraftText] = useState('');
  const [draftMode, setDraftMode] = useState<'goal' | 'grind'>('goal');
  const [draftBudget, setDraftBudget] = useState<number | null>(null);
  const [unblockHint, setUnblockHint] = useState('');
  const [busy, setBusy] = useState(false);

  const syncGoal = useCallback(async () => {
    if (!sessionId) return;
    try {
      const next = await getSessionGoal(sessionId);
      setGoal(next);
      setFetchedAtMs(Date.now());
      setNow(Date.now());
    } catch {
      // Session may not yet be persisted on first frame; keep current UI state.
    }
  }, [sessionId]);

  useEffect(() => {
    setEditing(false);
    setUnblockHint('');
    void syncGoal();
  }, [sessionId, syncGoal]);

  // Re-sync whenever streaming starts/finishes or a new slash command is sent.
  useEffect(() => {
    void syncGoal();
  }, [isStreaming, latestUserText, syncGoal]);

  // Live 1-second timer tick + client-side timer guard (backed by backend budget guard too).
  useEffect(() => {
    if (!goal?.active || goal.paused) return;
    const id = window.setInterval(() => {
      const current = Date.now();
      setNow(current);
      if (goal.budgetMinutes !== undefined && goal.budgetMinutes !== null) {
        const elapsed = goal.elapsedMs + Math.max(0, current - fetchedAtMs);
        if (elapsed >= goal.budgetMinutes * 60_000 && !goal.timerExpired) {
          void (async () => {
            try {
              const res = await runSessionGoalAction({ sessionId, action: 'pause' });
              setGoal({ ...res.goal, timerExpired: true });
              setFetchedAtMs(Date.now());
              if (isStreaming) {
                onStop();
              }
            } catch {
              // ignore transient sync error
            }
          })();
        }
      }
    }, 1000);
    return () => window.clearInterval(id);
  }, [goal, fetchedAtMs, sessionId, isStreaming, onStop]);

  const totalElapsedMs = goal?.active
    ? goal.elapsedMs + (!goal.paused ? Math.max(0, now - fetchedAtMs) : 0)
    : 0;
  const remainingMs =
    goal?.active && goal.budgetMinutes !== undefined && goal.budgetMinutes !== null
      ? Math.max(0, goal.budgetMinutes * 60_000 - totalElapsedMs)
      : null;

  const handleSaveGoal = useCallback(async () => {
    const clean = draftText.trim();
    if (!clean) {
      setEditing(false);
      return;
    }
    setBusy(true);
    try {
      const saved = await upsertSessionGoal({
        sessionId,
        text: clean.slice(0, 400),
        mode: draftMode,
        budgetMinutes: draftBudget,
      });
      setGoal(saved);
      setFetchedAtMs(Date.now());
      setEditing(false);
    } finally {
      setBusy(false);
    }
  }, [draftText, draftMode, draftBudget, sessionId]);

  const handlePause = useCallback(async () => {
    if (!goal?.active) return;
    setBusy(true);
    try {
      const res = await runSessionGoalAction({ sessionId, action: 'pause' });
      setGoal(res.goal);
      setFetchedAtMs(Date.now());
      if (isStreaming) {
        onStop();
      }
    } finally {
      setBusy(false);
    }
  }, [goal, sessionId, isStreaming, onStop]);

  const handleResume = useCallback(async () => {
    if (!goal?.active) return;
    setBusy(true);
    try {
      const res = await runSessionGoalAction({
        sessionId,
        action: 'resume',
        extendMinutes: 60,
      });
      setGoal(res.goal);
      setFetchedAtMs(Date.now());
      if (!isStreaming && res.resumePrompt) {
        onResumeGoal(res.resumePrompt);
      }
    } finally {
      setBusy(false);
    }
  }, [goal, sessionId, isStreaming, onResumeGoal]);

  const handleUnblock = useCallback(async () => {
    if (!goal?.active) return;
    setBusy(true);
    try {
      const res = await runSessionGoalAction({
        sessionId,
        action: 'unblock',
        hint: unblockHint.trim() || undefined,
        extendMinutes: 60,
      });
      setGoal(res.goal);
      setFetchedAtMs(Date.now());
      setUnblockHint('');
      if (!isStreaming && res.resumePrompt) {
        onResumeGoal(res.resumePrompt);
      }
    } finally {
      setBusy(false);
    }
  }, [goal, sessionId, unblockHint, isStreaming, onResumeGoal]);

  const handleTimerChange = useCallback(
    async (minutes: number | null) => {
      if (!goal?.active) return;
      setBusy(true);
      try {
        const res = await runSessionGoalAction({
          sessionId,
          action: 'set_timer',
          budgetMinutes: minutes,
        });
        setGoal(res.goal);
        setFetchedAtMs(Date.now());
      } finally {
        setBusy(false);
      }
    },
    [goal, sessionId]
  );

  const handleClear = useCallback(async () => {
    setBusy(true);
    try {
      const res = await runSessionGoalAction({ sessionId, action: 'clear' });
      setGoal(res.goal);
      setFetchedAtMs(Date.now());
      setEditing(false);
    } finally {
      setBusy(false);
    }
  }, [sessionId]);

  if (editing) {
    return (
      <div className="mx-6 mb-2 px-3 py-2 rounded-lg border border-border-secondary bg-background-secondary/70 flex flex-wrap items-center gap-2 text-xs">
        <Target className="w-3.5 h-3.5 text-text-secondary flex-shrink-0" />
        <input
          type="text"
          value={draftText}
          onChange={(e) => setDraftText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleSaveGoal();
            if (e.key === 'Escape') setEditing(false);
          }}
          placeholder="Persistent goal for this thread..."
          autoFocus
          className="flex-1 min-w-[180px] bg-background-primary border border-border-secondary rounded px-2 py-1 text-xs text-text-primary outline-none"
        />
        <select
          value={draftMode}
          onChange={(e) => setDraftMode(e.target.value === 'grind' ? 'grind' : 'goal')}
          className="bg-background-primary border border-border-secondary rounded px-1.5 py-1 text-xs text-text-primary outline-none"
          title="Goal mode"
        >
          <option value="goal">Goal</option>
          <option value="grind">Grind</option>
        </select>
        <select
          value={draftBudget === null ? '' : String(draftBudget)}
          onChange={(e) => setDraftBudget(e.target.value ? Number(e.target.value) : null)}
          className="bg-background-primary border border-border-secondary rounded px-1.5 py-1 text-xs text-text-primary outline-none"
          title="Optional timer budget"
        >
          {BUDGET_OPTIONS.map((opt) => (
            <option key={opt.label} value={opt.minutes === null ? '' : String(opt.minutes)}>
              {opt.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          disabled={busy}
          onClick={() => void handleSaveGoal()}
          className="inline-flex items-center gap-1 px-2 py-1 rounded bg-background-tertiary hover:bg-background-primary text-text-primary font-medium"
        >
          <Check className="w-3 h-3" /> Save
        </button>
        <button
          type="button"
          onClick={() => setEditing(false)}
          className="p-1 rounded hover:bg-background-tertiary text-text-secondary"
          title="Cancel"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    );
  }

  if (!goal?.active || !goal.text) {
    return (
      <div className="mx-6 mb-1 flex justify-end gap-2">
        <button
          type="button"
          onClick={() => navigate('/goals')}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] text-text-tertiary hover:text-text-primary hover:bg-background-tertiary/60 transition-colors"
          title="Open Goals dashboard (timers & blocker recovery)"
        >
          <ExternalLink className="w-3 h-3" />
          <span>Goals</span>
        </button>
        <button
          type="button"
          onClick={() => {
            setDraftText('');
            setDraftMode('goal');
            setDraftBudget(null);
            setEditing(true);
          }}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] text-text-tertiary hover:text-text-primary hover:bg-background-tertiary/60 transition-colors"
          title="Pin a persistent goal with pause/resume, timer & blocker recovery"
        >
          <Target className="w-3 h-3" />
          <span>Pin Goal</span>
        </button>
      </div>
    );
  }

  const blocker = goal.blocker;
  const needsUserUnblock = Boolean(blocker?.needsUserInput);

  return (
    <div className="mx-6 mb-2 space-y-1.5">
      <div
        className={cn(
          'px-3 py-1.5 rounded-lg border flex flex-wrap items-center gap-2 text-xs',
          needsUserUnblock
            ? 'border-red-500/40 bg-red-500/10'
            : goal.paused
              ? 'border-orange-500/40 bg-orange-500/10'
              : 'border-border-secondary bg-background-secondary/70'
        )}
      >
        <Target
          className={cn(
            'w-3.5 h-3.5 flex-shrink-0',
            needsUserUnblock
              ? 'text-red-500'
              : goal.paused
                ? 'text-orange-500'
                : 'text-green-500'
          )}
        />
        <span className="px-1.5 py-0.5 rounded bg-background-primary/80 text-[10px] font-mono uppercase text-text-secondary">
          {goal.mode}
        </span>
        <button
          type="button"
          onClick={() => {
            setDraftText(goal.text ?? '');
            setDraftMode(goal.mode === 'grind' ? 'grind' : 'goal');
            setDraftBudget(goal.budgetMinutes ?? null);
            setEditing(true);
          }}
          className="flex-1 min-w-[140px] text-left truncate text-text-primary font-medium hover:underline"
          title={`Goal: ${goal.text} (click to edit)`}
        >
          {goal.text}
        </button>
        <span
          className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-background-primary/80 text-text-secondary font-mono text-[11px] flex-shrink-0"
          title={
            remainingMs !== null
              ? `Elapsed ${formatDuration(totalElapsedMs)} · Remaining ${formatDuration(remainingMs)}`
              : `Elapsed ${formatDuration(totalElapsedMs)}`
          }
        >
          <Clock className="w-3 h-3" />
          {formatDuration(totalElapsedMs)}
          {remainingMs !== null && (
            <span className="text-text-tertiary"> / -{formatDuration(remainingMs)}</span>
          )}
        </span>
        <select
          value={goal.budgetMinutes === undefined || goal.budgetMinutes === null ? '' : String(goal.budgetMinutes)}
          disabled={busy}
          onChange={(e) => void handleTimerChange(e.target.value ? Number(e.target.value) : null)}
          className="bg-background-primary/80 border border-border-secondary rounded px-1.5 py-0.5 text-[11px] text-text-secondary outline-none"
          title="Adjust timer budget"
        >
          {BUDGET_OPTIONS.map((opt) => (
            <option key={opt.label} value={opt.minutes === null ? '' : String(opt.minutes)}>
              {opt.label}
            </option>
          ))}
        </select>
        {goal.timerExpired && (
          <span className="text-[11px] text-orange-500 font-medium flex-shrink-0">Time limit</span>
        )}
        {goal.paused ? (
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleResume()}
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-green-600/20 hover:bg-green-600/30 text-green-600 dark:text-green-400 font-medium flex-shrink-0"
            title="Resume goal and continue agent"
          >
            <Play className="w-3 h-3" /> Resume
          </button>
        ) : (
          <button
            type="button"
            disabled={busy}
            onClick={() => void handlePause()}
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-orange-500/20 hover:bg-orange-500/30 text-orange-600 dark:text-orange-400 font-medium flex-shrink-0"
            title="Pause goal timer and stop active stream"
          >
            <Pause className="w-3 h-3" /> Pause
          </button>
        )}
        <button
          type="button"
          onClick={() => navigate('/goals')}
          className="p-0.5 rounded hover:bg-background-tertiary text-text-secondary hover:text-text-primary flex-shrink-0"
          title="Open Goals tab"
        >
          <ExternalLink className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => void handleClear()}
          className="p-0.5 rounded hover:bg-background-tertiary text-text-secondary hover:text-text-primary flex-shrink-0"
          title="Clear goal"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      {blocker && (
        <div
          className={cn(
            'px-3 py-2 rounded-lg border flex flex-wrap items-center gap-2 text-xs',
            needsUserUnblock
              ? 'border-red-500/40 bg-red-500/10 text-red-700 dark:text-red-300'
              : 'border-amber-500/40 bg-amber-500/10 text-amber-800 dark:text-amber-300'
          )}
        >
          <AlertTriangle className="w-3.5 h-3.5 flex-shrink-0" />
          <span className="font-mono text-[10px] uppercase px-1.5 py-0.5 rounded bg-background-primary/60">
            {blocker.kind}
          </span>
          <span className="flex-1 min-w-[160px] truncate" title={blocker.summary}>
            {blocker.summary}
          </span>
          <span className="text-[11px] font-mono opacity-80 flex-shrink-0">
            recovery {goal.recoveryAttempts}/{goal.maxRecoveryAttempts}
          </span>
          {needsUserUnblock && (
            <div className="flex items-center gap-1.5 w-full sm:w-auto">
              <input
                type="text"
                value={unblockHint}
                onChange={(e) => setUnblockHint(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleUnblock();
                }}
                placeholder="Optional unblock guidance..."
                className="flex-1 sm:w-52 bg-background-primary border border-border-secondary rounded px-2 py-0.5 text-xs text-text-primary outline-none"
              />
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleUnblock()}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-600/20 hover:bg-emerald-600/30 text-emerald-700 dark:text-emerald-300 font-medium flex-shrink-0"
              >
                <RotateCcw className="w-3 h-3" /> Unblock &amp; Resume
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
};

import { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  Clock,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  Target,
  Trash2,
} from 'lucide-react';
import { useNavigate } from 'react-router';
import { MainPanelLayout } from '../Layout/MainPanelLayout';
import { Button } from '../ui/button';
import {
  listSessionGoals,
  runSessionGoalAction,
  type SessionGoal,
} from '../../acp/goals';

const BUDGET_OPTIONS: Array<{ label: string; minutes: number | null }> = [
  { label: 'No limit', minutes: null },
  { label: '15m', minutes: 15 },
  { label: '30m', minutes: 30 },
  { label: '1h', minutes: 60 },
  { label: '2h', minutes: 120 },
  { label: '4h', minutes: 240 },
  { label: '8h', minutes: 480 },
];

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function blockerLabel(kind: string): string {
  switch (kind) {
    case 'transient_error':
      return 'Transient / Stream Error';
    case 'empty_response':
      return 'CoT / Output Truncation';
    case 'tool_failure_loop':
      return 'Tool Failure Loop';
    case 'self_declared':
      return 'Needs User Input';
    case 'auth_or_billing':
      return 'Auth / Quota Blocker';
    case 'time_budget_expired':
      return 'Timer Budget Reached';
    default:
      return kind;
  }
}

export default function GoalsView() {
  const navigate = useNavigate();
  const [goals, setGoals] = useState<SessionGoal[]>([]);
  const [fetchedAtMs, setFetchedAtMs] = useState<number>(() => Date.now());
  const [now, setNow] = useState<number>(() => Date.now());
  const [loading, setLoading] = useState<boolean>(true);
  const [refreshing, setRefreshing] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [busySessionId, setBusySessionId] = useState<string | null>(null);
  const [hintsBySession, setHintsBySession] = useState<Record<string, string>>({});
  const [filter, setFilter] = useState<'all' | 'active' | 'paused' | 'blocked'>('all');
  const [newGoalText, setNewGoalText] = useState('');
  const [newGoalMode, setNewGoalMode] = useState<'goal' | 'grind'>('goal');

  const loadGoals = useCallback(async (initial = false) => {
    if (initial) {
      setLoading(true);
    } else {
      setRefreshing(true);
    }
    try {
      const list = await listSessionGoals();
      setGoals(list);
      setFetchedAtMs(Date.now());
      setNow(Date.now());
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadGoals(true);
    const poll = window.setInterval(() => {
      void loadGoals(false);
    }, 10_000);
    return () => window.clearInterval(poll);
  }, [loadGoals]);

  // 1-second local clock for smooth live elapsed/remaining counters.
  useEffect(() => {
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(tick);
  }, []);

  const handleOpenChat = (sessionId: string, initialPrompt?: string) => {
    navigate(`/pair?resumeSessionId=${encodeURIComponent(sessionId)}`, {
      state: initialPrompt
        ? {
            resumeSessionId: sessionId,
            initialMessage: { msg: initialPrompt, images: [] },
          }
        : { resumeSessionId: sessionId },
    });
  };

  const handleStartNewGoal = () => {
    const text = newGoalText.trim();
    if (!text) return;
    const prefix = newGoalMode === 'grind' ? '/grind' : '/goal';
    setNewGoalText('');
    navigate('/pair', {
      state: {
        initialMessage: { msg: `${prefix} ${text}`, images: [] },
      },
    });
  };

  const handleAction = async (
    goal: SessionGoal,
    action: 'pause' | 'resume' | 'unblock' | 'clear',
    openOnResume = false
  ) => {
    setBusySessionId(goal.sessionId);
    try {
      const hint = hintsBySession[goal.sessionId]?.trim() || undefined;
      const res = await runSessionGoalAction({
        sessionId: goal.sessionId,
        action,
        hint,
        extendMinutes: 60,
      });
      if (action === 'unblock') {
        setHintsBySession((prev) => {
          const copy = { ...prev };
          delete copy[goal.sessionId];
          return copy;
        });
      }
      await loadGoals(false);
      if (openOnResume && res.resumePrompt) {
        handleOpenChat(goal.sessionId, res.resumePrompt);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusySessionId(null);
    }
  };

  const handleTimerUpdate = async (sessionId: string, minutes: number | null) => {
    setBusySessionId(sessionId);
    try {
      await runSessionGoalAction({
        sessionId,
        action: 'set_timer',
        budgetMinutes: minutes,
      });
      await loadGoals(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusySessionId(null);
    }
  };

  const blockedCount = goals.filter((g) => g.blocker?.needsUserInput).length;
  const pausedCount = goals.filter((g) => g.paused).length;
  const activeCount = goals.filter((g) => g.active && !g.paused).length;

  const filteredGoals = goals.filter((g) => {
    if (filter === 'active') return g.active && !g.paused;
    if (filter === 'paused') return g.paused;
    if (filter === 'blocked') return Boolean(g.blocker);
    return true;
  });

  return (
    <MainPanelLayout>
      <div className="flex-1 flex flex-col min-h-0">
        <div className="bg-background-primary px-8 pb-6 pt-16">
          <div className="flex flex-wrap items-center justify-between gap-3 mb-2">
            <div className="flex items-center gap-3">
              <h1 className="text-4xl font-light">Goals</h1>
              {blockedCount > 0 && (
                <span className="inline-flex items-center gap-1 rounded-full bg-red-500/15 px-2.5 py-0.5 text-xs font-medium text-red-500">
                  <ShieldAlert className="h-3.5 w-3.5" />
                  {blockedCount} blocked
                </span>
              )}
            </div>
            <Button
              variant="outline"
              size="sm"
              onClick={() => void loadGoals(false)}
              disabled={refreshing}
              className="flex items-center gap-2"
            >
              <RefreshCw className={`h-4 w-4 ${refreshing ? 'animate-spin' : ''}`} />
              Refresh
            </Button>
          </div>
          <p className="text-sm text-text-secondary max-w-3xl">
            Manage persistent <code>/goal</code> and <code>/grind</code> sessions with pause/resume
            controls, timer budgets, and automatic blocker recovery.
          </p>

          {/* Quick launcher */}
          <div className="mt-4 flex flex-wrap items-center gap-2 rounded-lg border border-border-subtle bg-background-secondary/50 p-3">
            <Target className="h-4 w-4 text-text-secondary shrink-0" />
            <input
              type="text"
              value={newGoalText}
              onChange={(e) => setNewGoalText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') handleStartNewGoal();
              }}
              placeholder="Launch a new autonomous goal thread..."
              className="flex-1 min-w-[220px] rounded border border-border-secondary bg-background-primary px-2.5 py-1.5 text-xs text-text-primary outline-none"
            />
            <select
              value={newGoalMode}
              onChange={(e) => setNewGoalMode(e.target.value === 'grind' ? 'grind' : 'goal')}
              className="rounded border border-border-secondary bg-background-primary px-2 py-1.5 text-xs text-text-primary outline-none"
            >
              <option value="goal">/goal (verify &amp; finish)</option>
              <option value="grind">/grind (continuous)</option>
            </select>
            <Button
              size="sm"
              onClick={handleStartNewGoal}
              disabled={!newGoalText.trim()}
              className="h-8 gap-1.5 text-xs"
            >
              <Plus className="h-3.5 w-3.5" />
              Start Goal
            </Button>
          </div>

          {/* Filter tabs */}
          <div className="mt-4 flex flex-wrap gap-2 text-xs">
            {(
              [
                { id: 'all', label: `All (${goals.length})` },
                { id: 'active', label: `Running (${activeCount})` },
                { id: 'paused', label: `Paused (${pausedCount})` },
                { id: 'blocked', label: `Blockers (${goals.filter((g) => g.blocker).length})` },
              ] as const
            ).map((tab) => (
              <button
                key={tab.id}
                type="button"
                onClick={() => setFilter(tab.id)}
                className={`rounded-full px-3 py-1 transition-colors ${
                  filter === tab.id
                    ? 'bg-background-tertiary text-text-primary font-medium'
                    : 'bg-background-secondary/60 text-text-secondary hover:text-text-primary'
                }`}
              >
                {tab.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex-1 overflow-y-auto px-8 pb-8 space-y-3">
          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-2 text-xs text-red-500">
              {error}
            </div>
          )}

          {loading ? (
            <div className="py-12 text-center text-sm text-text-secondary">
              Loading persistent goals…
            </div>
          ) : filteredGoals.length === 0 ? (
            <div className="rounded-lg border border-dashed border-border-subtle py-14 text-center space-y-2">
              <Target className="h-8 w-8 mx-auto text-text-muted opacity-60" />
              <p className="text-sm font-medium text-text-primary">No goals in this view</p>
              <p className="text-xs text-text-secondary max-w-md mx-auto">
                Start a goal above, use <code>/goal &lt;objective&gt;</code> in any chat, or click{' '}
                <strong>Pin Goal</strong> inside a thread to enable timers, pause/resume, and
                blocker recovery.
              </p>
            </div>
          ) : (
            filteredGoals.map((goal) => {
              const elapsedMs =
                goal.elapsedMs + (!goal.paused ? Math.max(0, now - fetchedAtMs) : 0);
              const remainingMs =
                goal.budgetMinutes !== undefined && goal.budgetMinutes !== null
                  ? Math.max(0, goal.budgetMinutes * 60_000 - elapsedMs)
                  : null;
              const isBusy = busySessionId === goal.sessionId;
              const blocker = goal.blocker;

              return (
                <div
                  key={goal.sessionId}
                  className={`rounded-lg border p-4 space-y-3 transition-colors ${
                    blocker?.needsUserInput
                      ? 'border-red-500/40 bg-red-500/5'
                      : goal.paused
                        ? 'border-orange-500/40 bg-orange-500/5'
                        : 'border-border-subtle bg-background-default'
                  }`}
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span
                          className={`inline-block h-2 w-2 rounded-full ${
                            blocker?.needsUserInput
                              ? 'bg-red-500'
                              : goal.paused
                                ? 'bg-orange-500'
                                : 'bg-emerald-500'
                          }`}
                        />
                        <span className="rounded bg-background-secondary px-1.5 py-0.5 text-[10px] font-mono uppercase text-text-secondary">
                          {goal.mode}
                        </span>
                        <span className="text-xs font-medium text-text-secondary truncate">
                          {goal.sessionName || goal.sessionId}
                        </span>
                        {goal.paused && (
                          <span className="rounded bg-orange-500/15 px-1.5 py-0.5 text-[10px] font-medium text-orange-500">
                            {goal.timerExpired ? 'Timer Expired' : 'Paused'}
                          </span>
                        )}
                      </div>
                      <p className="text-sm font-medium text-text-primary break-words">
                        {goal.text || '(cleared)'}
                      </p>
                      <p className="text-[11px] font-mono text-text-muted truncate">
                        {goal.workingDir}
                      </p>
                    </div>

                    {/* Timer & Actions */}
                    <div className="flex flex-wrap items-center gap-2 shrink-0">
                      <span className="inline-flex items-center gap-1.5 rounded border border-border-subtle bg-background-secondary px-2.5 py-1 font-mono text-xs text-text-primary">
                        <Clock className="h-3.5 w-3.5 text-text-secondary" />
                        {formatDuration(elapsedMs)}
                        {remainingMs !== null && (
                          <span className="text-text-muted"> / -{formatDuration(remainingMs)}</span>
                        )}
                      </span>
                      <select
                        value={
                          goal.budgetMinutes === undefined || goal.budgetMinutes === null
                            ? ''
                            : String(goal.budgetMinutes)
                        }
                        disabled={isBusy}
                        onChange={(e) =>
                          void handleTimerUpdate(
                            goal.sessionId,
                            e.target.value ? Number(e.target.value) : null
                          )
                        }
                        className="rounded border border-border-secondary bg-background-primary px-2 py-1 text-xs text-text-primary outline-none"
                        title="Timer budget"
                      >
                        {BUDGET_OPTIONS.map((opt) => (
                          <option
                            key={opt.label}
                            value={opt.minutes === null ? '' : String(opt.minutes)}
                          >
                            {opt.label}
                          </option>
                        ))}
                      </select>

                      {goal.paused ? (
                        <Button
                          size="sm"
                          variant="default"
                          disabled={isBusy}
                          onClick={() => void handleAction(goal, 'resume', true)}
                          className="h-7 gap-1 text-xs"
                        >
                          <Play className="h-3.5 w-3.5" />
                          Resume
                        </Button>
                      ) : (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={isBusy}
                          onClick={() => void handleAction(goal, 'pause', false)}
                          className="h-7 gap-1 text-xs"
                        >
                          <Pause className="h-3.5 w-3.5" />
                          Pause
                        </Button>
                      )}

                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => handleOpenChat(goal.sessionId)}
                        className="h-7 gap-1 text-xs"
                      >
                        <ArrowUpRight className="h-3.5 w-3.5" />
                        Open
                      </Button>

                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={isBusy}
                        onClick={() => void handleAction(goal, 'clear', false)}
                        className="h-7 px-2 text-destructive hover:text-destructive"
                        title="Clear goal"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>

                  {/* Blocker Recovery Panel */}
                  {blocker && (
                    <div className="rounded-md border border-red-500/30 bg-red-500/10 p-3 space-y-2">
                      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                        <div className="flex items-center gap-2 font-medium text-red-600 dark:text-red-300">
                          <AlertTriangle className="h-4 w-4 shrink-0" />
                          <span>Blocker: {blockerLabel(blocker.kind)}</span>
                        </div>
                        <span className="font-mono text-[11px] text-text-secondary">
                          auto-recovery {goal.recoveryAttempts}/{goal.maxRecoveryAttempts}
                        </span>
                      </div>
                      <p className="text-xs text-text-primary break-words">{blocker.summary}</p>
                      <div className="flex flex-wrap items-center gap-2 pt-1">
                        <input
                          type="text"
                          value={hintsBySession[goal.sessionId] ?? ''}
                          onChange={(e) =>
                            setHintsBySession((prev) => ({
                              ...prev,
                              [goal.sessionId]: e.target.value,
                            }))
                          }
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                              void handleAction(goal, 'unblock', true);
                            }
                          }}
                          placeholder="Optional recovery hint (e.g., use smaller patch, token refreshed, switch tool)..."
                          className="flex-1 min-w-[220px] rounded border border-border-secondary bg-background-primary px-2.5 py-1 text-xs text-text-primary outline-none"
                        />
                        <Button
                          size="sm"
                          disabled={isBusy}
                          onClick={() => void handleAction(goal, 'unblock', true)}
                          className="h-7 gap-1.5 text-xs"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          Unblock &amp; Resume
                        </Button>
                      </div>
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
    </MainPanelLayout>
  );
}

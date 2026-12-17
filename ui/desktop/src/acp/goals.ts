import { getAcpClient } from './acpConnection';

export const METHOD_GOALS_LIST = '_goose/unstable/goals/list';
export const METHOD_GOALS_GET = '_goose/unstable/goals/get';
export const METHOD_GOALS_UPSERT = '_goose/unstable/goals/upsert';
export const METHOD_GOALS_ACTION = '_goose/unstable/goals/action';

export type GoalBlockerKind =
  | 'transient_error'
  | 'empty_response'
  | 'tool_failure_loop'
  | 'self_declared'
  | 'auth_or_billing'
  | 'time_budget_expired'
  | string;

export interface GoalBlocker {
  kind: GoalBlockerKind;
  summary: string;
  detectedAtMs: number;
  recoveryAttempts: number;
  needsUserInput: boolean;
}

export interface SessionGoal {
  sessionId: string;
  sessionName: string;
  workingDir: string;
  goal?: string;
  grind?: string;
  text?: string;
  mode: 'goal' | 'grind' | string;
  active: boolean;
  paused: boolean;
  elapsedMs: number;
  startedAtMs?: number;
  budgetMinutes?: number;
  timerExpired: boolean;
  remainingMs?: number;
  recoveryAttempts: number;
  maxRecoveryAttempts: number;
  blocker?: GoalBlocker;
  updatedAtMs?: number;
}

export interface UpsertSessionGoalParams {
  sessionId: string;
  text: string;
  mode?: 'goal' | 'grind';
  budgetMinutes?: number | null;
  maxRecoveryAttempts?: number;
}

export type SessionGoalAction = 'pause' | 'resume' | 'set_timer' | 'unblock' | 'clear';

export interface SessionGoalActionParams {
  sessionId: string;
  action: SessionGoalAction;
  budgetMinutes?: number | null;
  extendMinutes?: number;
  hint?: string;
}

export interface SessionGoalActionResult {
  goal: SessionGoal;
  resumePrompt?: string;
}

export async function listSessionGoals(): Promise<SessionGoal[]> {
  const client = await getAcpClient();
  const raw = (await client.connection.agent.request(METHOD_GOALS_LIST, {})) as {
    goals?: SessionGoal[];
  };
  return raw?.goals ?? [];
}

export async function getSessionGoal(sessionId: string): Promise<SessionGoal> {
  const client = await getAcpClient();
  const raw = (await client.connection.agent.request(METHOD_GOALS_GET, { sessionId })) as {
    goal: SessionGoal;
  };
  return raw.goal;
}

export async function upsertSessionGoal(params: UpsertSessionGoalParams): Promise<SessionGoal> {
  const client = await getAcpClient();
  const raw = (await client.connection.agent.request(METHOD_GOALS_UPSERT, params)) as {
    goal: SessionGoal;
  };
  return raw.goal;
}

export async function runSessionGoalAction(
  params: SessionGoalActionParams
): Promise<SessionGoalActionResult> {
  const client = await getAcpClient();
  const raw = (await client.connection.agent.request(
    METHOD_GOALS_ACTION,
    params
  )) as SessionGoalActionResult;
  return raw;
}

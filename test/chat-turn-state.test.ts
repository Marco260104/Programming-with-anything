import { expect, it } from 'vitest';
import type { SessionEvent } from '../contracts/session.js';
import { chatSelectionStartedAt, hasRecentTurnActivity, internalWarmupTurnIds, recordChatSelection } from '../frontend/features/chat/chat-turn-state.js';

const selectedAt = 50_000;
const now = selectedAt + 2_000;

function event(kind: SessionEvent['kind'], time: number, turnId = 'turn-1'): SessionEvent {
  return { kind, seq: time, time, turnId } as SessionEvent;
}

it('does not show Stop from a recent turn start restored with an old chat', () => {
  expect(hasRecentTurnActivity(
    [event('turn_start', now - 500)], 'turn-1', selectedAt, now,
  )).toBe(false);
});

it('keeps Stop available for a live tool call while switching chats', () => {
  expect(hasRecentTurnActivity(
    [event('tool_call', selectedAt + 1)], 'turn-1', selectedAt, now,
  )).toBe(true);
});

it('does not show Stop for recent activity from before opening a chat', () => {
  const question = { ...event('user_message', selectedAt - 2_000), message: { text: 'Earlier question', truncated: false } } as SessionEvent;
  expect(hasRecentTurnActivity(
    [question, event('tool_call', selectedAt - 1)], 'turn-1', selectedAt, now,
  )).toBe(false);
});

it('does not show Stop when a restored old chat reports late activity without a new question', () => {
  const question = { ...event('user_message', selectedAt - 2_000), message: { text: 'Earlier question', truncated: false } } as SessionEvent;
  expect(hasRecentTurnActivity(
    [question, event('tool_call', selectedAt + 1)], 'turn-1', selectedAt, now,
  )).toBe(false);
});

it('does not reuse recent activity that belongs to a question before the latest one', () => {
  const firstQuestion = { ...event('user_message', selectedAt - 2_000), message: { text: 'Earlier question', truncated: false } } as SessionEvent;
  const latestQuestion = { ...event('user_message', selectedAt + 100), message: { text: 'Latest question', truncated: false } } as SessionEvent;
  expect(hasRecentTurnActivity(
    [firstQuestion, event('tool_call', selectedAt - 100), latestQuestion], 'turn-1', selectedAt - 200, now,
  )).toBe(false);
});

it('shows Stop when a new question starts a turn after opening the selected chat', () => {
  const question = { ...event('user_message', selectedAt + 1), message: { text: 'A new question', truncated: false } } as SessionEvent;
  expect(hasRecentTurnActivity(
    [question, event('turn_start', selectedAt + 2)], 'turn-1', selectedAt, now,
  )).toBe(true);
});

it('does not show Stop for a provider turn started by hidden chat preparation', () => {
  const warmup = { ...event('user_message', selectedAt + 1), inputId: 'hidden-warmup',
    message: { text: 'PROGRAMMING_WITH_ANYTHING_WARMUP', truncated: false } } as SessionEvent;
  const providerObservedWarmup = { ...warmup, inputId: undefined } as Extract<SessionEvent, { kind: 'user_message' }>;
  expect(hasRecentTurnActivity(
    [providerObservedWarmup, event('turn_start', selectedAt + 2), event('page_tool', selectedAt + 3)],
    'turn-1', selectedAt, now, new Set(), 'PROGRAMMING_WITH_ANYTHING_WARMUP',
  )).toBe(false);
});

it('shows Stop after an authored question follows hidden chat preparation', () => {
  const warmup = { ...event('user_message', selectedAt + 1), inputId: 'hidden-warmup',
    message: { text: 'PROGRAMMING_WITH_ANYTHING_WARMUP', truncated: false } } as SessionEvent;
  const authored = { ...event('user_message', selectedAt + 10), inputId: 'user-input',
    message: { text: 'Continue my project task', truncated: false } } as SessionEvent;
  expect(hasRecentTurnActivity(
    [warmup, event('turn_start', selectedAt + 2), authored, event('page_tool', selectedAt + 11)],
    'turn-1', selectedAt, now, new Set(['hidden-warmup']), 'PROGRAMMING_WITH_ANYTHING_WARMUP',
  )).toBe(true);
});

it('associates provider warmup and later authored work when transcript user rows omit turn ids', () => {
  const warmup = { ...event('user_message', selectedAt + 1), turnId: undefined,
    message: { text: 'PROGRAMMING_WITH_ANYTHING_WARMUP', truncated: false } } as SessionEvent;
  const start = event('turn_start', selectedAt + 2);
  const progress = event('page_tool', selectedAt + 3);
  expect(internalWarmupTurnIds([warmup, start, progress], new Set(), 'PROGRAMMING_WITH_ANYTHING_WARMUP')).toEqual(new Set(['turn-1']));
  expect(hasRecentTurnActivity([warmup, start, progress], 'turn-1', selectedAt, now, new Set(), 'PROGRAMMING_WITH_ANYTHING_WARMUP')).toBe(false);

  const authored = { ...event('user_message', selectedAt + 10), turnId: undefined,
    message: { text: 'Continue the project task', truncated: false } } as SessionEvent;
  const authoredProgress = event('page_tool', selectedAt + 11);
  expect(internalWarmupTurnIds([warmup, start, progress, authored, authoredProgress], new Set(), 'PROGRAMMING_WITH_ANYTHING_WARMUP')).toEqual(new Set());
  expect(hasRecentTurnActivity([warmup, start, progress, authored, authoredProgress], 'turn-1', selectedAt, now,
    new Set(), 'PROGRAMMING_WITH_ANYTHING_WARMUP')).toBe(true);
});

it('does not restore Stop from a partial answer that predates opening the chat', () => {
  const partial = { ...event('assistant_message', selectedAt - 1), final: false, state: 'streaming' } as SessionEvent;
  expect(hasRecentTurnActivity(
    [partial], 'turn-1', selectedAt, now,
  )).toBe(false);
});

it('keeps Stop available when a partial answer progresses after opening the chat', () => {
  const partial = { ...event('assistant_message', selectedAt + 1), final: false, state: 'streaming' } as SessionEvent;
  expect(hasRecentTurnActivity(
    [partial], 'turn-1', selectedAt, now,
  )).toBe(true);
});

it('uses the navigation timestamp for exactly the selected chat and generation', () => {
  recordChatSelection('chat-a', 7, selectedAt);
  expect(chatSelectionStartedAt('chat-a', 7)).toBe(selectedAt);
  expect(chatSelectionStartedAt('chat-b', 7)).toBeNull();
  expect(chatSelectionStartedAt('chat-a', 8)).toBeNull();
});

it('keeps the initial active chat cancellable from its current turn start', () => {
  expect(hasRecentTurnActivity(
    [event('turn_start', now - 500)], 'turn-1', null, now,
  )).toBe(true);
});

it('shows Stop after the selected chat reports fresh, nonterminal work for its active turn', () => {
  expect(hasRecentTurnActivity(
    [event('page_tool', selectedAt + 1)], 'turn-1', selectedAt, now,
  )).toBe(true);
});

it('ignores final answers and activity older than the existing freshness window', () => {
  const final = { ...event('assistant_message', selectedAt + 1), final: true } as SessionEvent;
  expect(hasRecentTurnActivity([final], 'turn-1', selectedAt, now)).toBe(false);
  expect(hasRecentTurnActivity(
    [event('tool_call', now - 10_000)], 'turn-1', selectedAt, now,
  )).toBe(false);
});

import { randomUUID } from 'node:crypto';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { afterAll, afterEach, beforeAll, expect, it, vi } from 'vitest';
import sharp from 'sharp';

vi.mock('electron', () => ({ safeStorage: {
  isAsyncEncryptionAvailable: async () => true,
  getSelectedStorageBackend: () => 'unknown',
  encryptStringAsync: async (value: string) => Buffer.from(value),
  decryptStringAsync: async (value: Buffer) => ({ result: value.toString(), shouldReEncrypt: false })
}, clipboard: {}, shell: {} }));

import { defaultConfig, initConfigPath, saveConfig } from '../backend/infrastructure/settings/config.js';
import { initSecretsPath, setSecret } from '../backend/infrastructure/settings/secrets.js';
import { initDurableStore, flushDurable, resetDurableForTests } from '../backend/persistence/durable.js';
import { initSessionStore, getSession, readEvents, readProjectPlanState, sessionApiThreadPath, resetSessionStoreForTests } from '../backend/domains/sessions/history/store.js';
import { recordedInputImage } from '../backend/domains/sessions/input/input-history.js';
import { enqueueInput, listInputs, resetInputForTests } from '../backend/domains/sessions/input/input.js';
import { stageInputAttachment } from '../backend/domains/sessions/input/attachments/index.js';
import { flushRecorder } from '../backend/domains/sessions/history/recorder.js';
import { resetCorrelationRegistryForTests } from '../backend/domains/sessions/history/correlation.js';
import { isApiConversationId } from '../contracts/chat-protocol.js';
import { trimApiThread } from '../backend/domains/providers/api-chat-thread-store.js';
import type { ApiMessage } from '../backend/domains/providers/api-chat-protocol.js';
import { abortApiChatSession, apiChatFlightTurnId, resetApiChatForTests, runApiProviderInput } from '../backend/domains/providers/api-chat.js';
import { addProject } from '../backend/domains/workspace/projects.js';
import { makeTempDir, removeTempDir } from './helpers.js';

let directory: string;
let workspace: string;
let projectId: string;

it('keeps the active API request and complete recent tool rounds when long runs need thread compaction', () => {
  const messages: ApiMessage[] = [
    { role: 'system', content: 'workspace instructions' },
    { role: 'user', content: 'Finish the requested project change.' }
  ];
  for (let round = 0; round < 70; round++) {
    const id = `call_${round}`;
    messages.push({ role: 'assistant', content: null, tool_calls: [{
      id, type: 'function', function: { name: 'read', arguments: JSON.stringify({ paths: [`/workspace/file-${round}.ts`] }) }
    }] });
    messages.push({ role: 'tool', tool_call_id: id, content: `result ${round}` });
  }
  const compacted = trimApiThread(messages);
  expect(compacted.length).toBeLessThanOrEqual(120);
  expect(compacted[0]).toMatchObject({ role: 'system' });
  expect(compacted.some(row => row.role === 'user' && row.content === 'Finish the requested project change.')).toBe(true);
  expect(compacted.some(row => typeof row.content === 'string' && row.content.includes('Earlier tool results were omitted'))).toBe(true);
  for (let index = 0; index < compacted.length; index++) {
    const row = compacted[index];
    if (!row || row.role !== 'tool') continue;
    expect(compacted.slice(0, index).some(previous => previous.role === 'assistant' &&
      previous.tool_calls?.some(call => call.id === row.tool_call_id))).toBe(true);
  }
});

beforeAll(async () => {
  directory = await makeTempDir('programming-with-anything-api-chat-');
  workspace = path.join(directory, 'workspace');
  const appData = path.join(directory, 'data');
  await fs.mkdir(workspace, { recursive: true });
  await fs.mkdir(appData, { recursive: true });
  initConfigPath(appData);
  initSecretsPath(appData);
  initDurableStore(appData);
  initSessionStore(appData);
  resetInputForTests();
  const config = defaultConfig();
  await saveConfig({
    ...config,
    roots: [{ name: 'workspace', path: workspace }],
    ui: { ...config.ui, chatExecutor: 'api' },
    providers: { api: { kind: 'custom', baseUrl: 'http://localhost:1234/v1' } },
    goal: { ...config.goal, model: 'mock-model' }
  });
  projectId = (await addProject(workspace)).id;
});

afterEach(async () => {
  resetApiChatForTests();
  resetCorrelationRegistryForTests();
  resetInputForTests();
  await flushRecorder();
  vi.unstubAllGlobals();
});

afterAll(async () => {
  resetApiChatForTests();
  await flushRecorder();
  await flushDurable();
  resetInputForTests();
  resetSessionStoreForTests();
  resetDurableForTests();
  await removeTempDir(directory);
});

it('uses structured API tool calls, carries project files as bounded text context, and records a local session', async () => {
  await fs.writeFile(path.join(workspace, 'hello.txt'), 'hello from the workspace\n', 'utf8');
  const attachment = await stageInputAttachment({ name: 'notes.md', bytes: Buffer.from('Treat the sample as UTF-8 text.') }, new Set());
  const bodies: Array<{ model: string; messages: Array<{ role: string; content?: string | null | Array<unknown> }>; tools?: unknown[] }> = [];
  const replies = [
    { choices: [{ finish_reason: 'tool_calls', message: { role: 'assistant', content: null, tool_calls: [{
      id: 'call_read', type: 'function', function: { name: 'read', arguments: JSON.stringify({ paths: ['/workspace/hello.txt'] }) }
    }] } }] },
    { choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'The file says hello from the workspace.' } }] }
  ];
  vi.stubGlobal('fetch', vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
    bodies.push(JSON.parse(String(init?.body)) as typeof bodies[number]);
    return new Response(JSON.stringify(replies.shift()), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, projectId, text: 'Read the greeting and summarize it.', mode: 'auto', dueAt: 0,
    model: null, reasoningEffort: null, attachments: [attachment]
  });

  await runApiProviderInput(input);

  expect(isApiConversationId((await getSession(input.id))?.conversationId ?? '')).toBe(true);
  expect((await listInputs()).find(row => row.id === input.id)?.state).toBe('sent');
  expect(bodies).toHaveLength(2);
  expect(bodies[0]?.model).toBe('mock-model');
  expect(bodies[0]?.tools?.some(tool => JSON.stringify(tool).includes('read'))).toBe(true);
  expect(bodies[0]?.messages.at(-1)?.content).toContain('Treat the sample as UTF-8 text.');
  expect(bodies[1]?.messages.some(message => message.role === 'tool' && message.content?.includes('hello from the workspace'))).toBe(true);
  expect(JSON.parse(await fs.readFile(sessionApiThreadPath(input.id), 'utf8')).messages.some((row: { role: string }) => row.role === 'tool')).toBe(true);
  await flushRecorder();
  const events = await readEvents(input.id);
  expect(events.some(event => event.kind === 'user_message' && event.message.text === 'Read the greeting and summarize it.')).toBe(true);
  expect(events.some(event => event.kind === 'tool_call' && event.call.tool === 'read')).toBe(true);
  expect(events.some(event => event.kind === 'assistant_message' && event.message.text.includes('The file says hello'))).toBe(true);
  expect(events.some(event => event.kind === 'turn_end' && event.outcome === 'completed')).toBe(true);
});

it('uses the Anthropic Messages protocol for a direct Claude API chat', async () => {
  const config = defaultConfig();
  await saveConfig({
    ...config,
    ui: { ...config.ui, chatExecutor: 'api' },
    providers: { api: { kind: 'custom', baseUrl: 'https://api.anthropic.com/v1', protocol: 'anthropic-messages' } },
    goal: { ...config.goal, model: 'claude-test' }
  });
  await setSecret('customProviderApiKey', 'anthropic-chat-test-key');
  const requests: Array<{ url: string; headers: Record<string, string>; body: Record<string, any> }> = [];
  vi.stubGlobal('fetch', vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => {
    requests.push({ url: String(url), headers: init?.headers as Record<string, string>, body: JSON.parse(String(init?.body)) });
    return Response.json({
      role: 'assistant',
      content: [{ type: 'text', text: 'The greeting is ready.' }],
      stop_reason: 'end_turn'
    });
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Say hello.', mode: 'auto', dueAt: 0,
    model: null, reasoningEffort: null
  });

  await runApiProviderInput(input);

  expect(requests[0]?.url).toBe('https://api.anthropic.com/v1/messages');
  expect(requests[0]?.headers).toMatchObject({ 'x-api-key': 'anthropic-chat-test-key', 'anthropic-version': expect.any(String) });
  expect(requests[0]?.body).toMatchObject({ model: 'claude-test', max_tokens: expect.any(Number), messages: [{ role: 'user' }] });
  await flushRecorder();
  const events = await readEvents(input.id);
  expect(events.some(event => event.kind === 'assistant_message' && event.message.text === 'The greeting is ready.')).toBe(true);
  await saveConfig({
    ...config,
    roots: [{ name: 'workspace', path: workspace }],
    ui: { ...config.ui, chatExecutor: 'api' },
    providers: { api: { kind: 'custom', baseUrl: 'http://localhost:1234/v1' } },
    goal: { ...config.goal, model: 'mock-model' }
  });
});

it('continues an older API chat from the recorded history summary when its provider thread is unavailable', async () => {
  const bodies: Array<{ messages: Array<{ role: string; content?: string | null | Array<unknown> }> }> = [];
  vi.stubGlobal('fetch', vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
    bodies.push(JSON.parse(String(init?.body)) as typeof bodies[number]);
    const content = bodies.length === 1
      ? 'I recorded the project marker NF_API_HISTORY_42.'
      : 'I continued from the recorded marker.';
    return Response.json({ choices: [{ finish_reason: 'stop', message: { role: 'assistant', content } }] });
  }));
  const first = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Remember marker NF_API_HISTORY_42 for the next step.',
    mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(first);
  await flushRecorder();
  await fs.rm(sessionApiThreadPath(first.id), { force: true });

  const followup = await enqueueInput({
    id: randomUUID(), sessionId: first.id, text: 'Continue using the earlier marker.',
    mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(followup);

  const current = String(bodies[1]?.messages.at(-1)?.content ?? '');
  expect(current).toContain('RECENT CONVERSATION SUMMARY');
  expect(current).toContain('NF_API_HISTORY_42');
  expect(current).toContain('Answer the user naturally and directly');
  expect(current).toContain('Markdown is required: begin with a real Markdown heading using ##');
  expect(current).toContain('Never leave a plan title as plain text');
  expect(current).toContain('Keep greetings and short factual answers as concise prose');
  expect(current).toContain('Do not inspect files, mention paths, run commands');
  expect(current).not.toContain('Available local tools');
  expect(current).not.toContain('PROJECT FILE TREE');
  expect(bodies[1]?.messages.some(message => String(message.content ?? '').includes('Remember marker NF_API_HISTORY_42'))).toBe(true);
});

it('keeps API project Plan read-only until approval, then executes the approved change', async () => {
  const target = path.join(workspace, 'plan-target.txt');
  await fs.writeFile(target, 'before\n', 'utf8');
  const bodies: Array<{ messages: Array<{ role: string; content?: string | null }>; tools?: unknown[] }> = [];
  const patch = '*** Begin Patch\n*** Update File: /workspace/plan-target.txt\n@@\n-before\n+after\n*** End Patch';
  const toolCall = (id: string, name: string, args: unknown) => ({ choices: [{ finish_reason: 'tool_calls', message: {
    role: 'assistant', content: null, tool_calls: [{ id, type: 'function', function: { name, arguments: JSON.stringify(args) } }]
  } }] });
  const replies = [
    toolCall('plan_read', 'read', { paths: ['/workspace/plan-target.txt'] }),
    { choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'Plan: Update the one-line value and verify the file.' } }] },
    { choices: [{ finish_reason: 'tool_calls', message: {
      role: 'assistant', content: null, tool_calls: [
        { id: 'blocked_patch', type: 'function', function: { name: 'apply_patch', arguments: JSON.stringify({ patch }) } },
        { id: 'unapproved_signal', type: 'function', function: { name: 'approve_project_plan', arguments: '{}' } }
      ]
    } }] },
    toolCall('revise_plan', 'revise_project_plan', { plan: 'Read the file, include the alternate idea, update the one-line value, then verify it.' }),
    { choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'The revised plan now includes the alternate idea.' } }] },
    toolCall('plan_approval', 'approve_project_plan', {}),
    toolCall('approved_patch', 'apply_patch', { patch }),
    { choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'Updated the value and verified the file.' } }] }
  ];
  vi.stubGlobal('fetch', vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
    bodies.push(JSON.parse(String(init?.body)) as typeof bodies[number]);
    const reply = replies.shift();
    if (!reply) throw new Error('The plan workflow requested an unexpected provider response.');
    return Response.json(reply);
  }));

  const draft = await enqueueInput({
    id: randomUUID(), sessionId: null, projectId, projectPlanPhase: 'draft',
    text: 'Change the value after reviewing the file.', mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(draft);

  const planningToolNames = (bodies[0]?.tools ?? []).map(tool =>
    (tool as { function?: { name?: string } }).function?.name);
  expect(planningToolNames).toContain('read');
  expect(planningToolNames).not.toContain('apply_patch');
  expect(JSON.stringify(bodies[0]?.messages[0]?.content)).toContain('temporary Plan approval phase');
  expect(JSON.stringify(bodies[0]?.messages[0]?.content)).toContain('do not say that the app is globally in read-only mode');
  expect(bodies[1]?.messages.some(message => message.role === 'tool' && String(message.content).includes('before'))).toBe(true);
  expect(await readProjectPlanState(draft.id)).toMatchObject({ request: draft.text, plan: expect.stringContaining('Update the one-line value') });

  const unapproved = await enqueueInput({
    id: randomUUID(), sessionId: draft.id, text: 'Please include the alternate idea in your plan.',
    mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(unapproved);
  expect(await fs.readFile(target, 'utf8')).toBe('before\n');
  expect(await readProjectPlanState(draft.id)).toMatchObject({ plan: expect.stringContaining('alternate idea') });
  const reviewToolNames = (bodies[2]?.tools ?? []).map(tool =>
    (tool as { function?: { name?: string } }).function?.name);
  expect(reviewToolNames).not.toContain('apply_patch');
  expect(reviewToolNames).toContain('approve_project_plan');
  expect(reviewToolNames).toContain('cancel_project_plan');
  expect(reviewToolNames).toContain('revise_project_plan');
  expect(String(bodies[2]?.messages[0]?.content)).toContain('Judge only the latest user-authored message by its meaning');
  expect(JSON.stringify(bodies[3]?.messages)).toContain('No decision or project action was applied');

  const approved = await enqueueInput({
    id: randomUUID(), sessionId: draft.id, text: 'Hecho', mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(approved);
  const revisedPlanToolNames = (bodies[4]?.tools ?? []).map(tool =>
    (tool as { function?: { name?: string } }).function?.name);
  expect(revisedPlanToolNames).not.toContain('approve_project_plan');
  const decisionToolNames = (bodies[5]?.tools ?? []).map(tool =>
    (tool as { function?: { name?: string } }).function?.name);
  expect(decisionToolNames).toContain('approve_project_plan');
  expect(decisionToolNames).not.toContain('apply_patch');
  const workToolNames = (bodies[6]?.tools ?? []).map(tool =>
    (tool as { function?: { name?: string } }).function?.name);
  expect(workToolNames).toContain('apply_patch');
  expect(workToolNames).not.toContain('approve_project_plan');
  expect(await fs.readFile(target, 'utf8')).toBe('after\n');
  expect(await readProjectPlanState(draft.id)).toBeNull();
  await flushRecorder();
  const events = await readEvents(draft.id);
  expect(events.filter(event => event.kind === 'tool_call' && event.call.tool === 'apply_patch')).toHaveLength(1);
  expect(events.some(event => event.kind === 'assistant_message' && event.message.text === 'Updated the value and verified the file.')).toBe(true);
});

it('keeps a normal API chat plain even when a provider tries to call a file tool', async () => {
  const bodies: Array<{ messages: Array<{ role: string; content?: string | null }>; tools?: unknown[] }> = [];
  const replies = [
    { choices: [{ finish_reason: 'tool_calls', message: { role: 'assistant', content: null, tool_calls: [{
      id: 'normal_read', type: 'function', function: { name: 'read', arguments: JSON.stringify({ paths: ['/workspace/hello.txt'] }) }
    }] } }] },
    { choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'The short answer is ready.' } }] }
  ];
  vi.stubGlobal('fetch', vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
    bodies.push(JSON.parse(String(init?.body)) as typeof bodies[number]);
    const reply = replies.shift();
    if (!reply) throw new Error('The normal-chat retry requested an unexpected response.');
    return Response.json(reply);
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Answer one short question.',
    mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(input);

  expect(bodies).toHaveLength(2);
  expect(bodies[0]?.tools).toBeUndefined();
  expect(JSON.stringify(bodies[0]?.messages)).not.toMatch(/\/workspace|Available local tools|PROJECT FILE TREE/);
  expect(bodies[1]?.messages.at(-1)?.content).toContain('normal chat with no file or command tools');
  await flushRecorder();
  const events = await readEvents(input.id);
  expect(events.filter(event => event.kind === 'tool_call')).toHaveLength(0);
  expect(events.some(event => event.kind === 'assistant_message' && event.message.text === 'The short answer is ready.')).toBe(true);
});

it('stops the exact API generation through its request signal', async () => {
  let signal: AbortSignal | null | undefined;
  const urls: string[] = [];
  vi.stubGlobal('fetch', vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => {
    urls.push(String(url));
    signal = init?.signal;
    if (!signal) throw new Error('The API request did not include its cancellation signal.');
    return new Promise<Response>((_resolve, reject) => {
      signal!.addEventListener('abort', () => reject(signal!.reason), { once: true });
    });
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Stop this API request.', mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  const running = runApiProviderInput(input);
  await vi.waitFor(() => expect(signal).toBeDefined());
  const turnId = apiChatFlightTurnId(input.id);
  expect(turnId).toBeTruthy();
  expect(abortApiChatSession(input.id, 'stale-turn')).toBe(false);
  expect(abortApiChatSession(input.id, turnId!)).toBe(true);
  await expect(running).resolves.toBeNull();
  expect(signal?.aborted).toBe(true);
  expect(urls).toEqual(['http://localhost:1234/v1/chat/completions']);
  await flushRecorder();
  expect((await readEvents(input.id)).some(event => event.kind === 'turn_end' && event.outcome === 'stopped')).toBe(true);
});

it('records provider failures after local acceptance without replaying the user message', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: { message: 'temporary provider failure' } }), {
    status: 503, headers: { 'content-type': 'application/json' }
  })));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Please answer.', mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(input);
  expect((await listInputs()).find(row => row.id === input.id)?.state).toBe('sent');
  await flushRecorder();
  const events = await readEvents(input.id);
  expect(events.some(event => event.kind === 'chat_error' && event.message.text.includes('temporary provider failure'))).toBe(true);
  expect(events.some(event => event.kind === 'turn_end' && event.outcome === 'failed')).toBe(true);
});

it('rejects duplicate API tool-call ids before any local tool is invoked', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ choices: [{ finish_reason: 'tool_calls', message: {
    role: 'assistant', content: null, tool_calls: [
      { id: 'duplicate', type: 'function', function: { name: 'read', arguments: JSON.stringify({ paths: ['/workspace/hello.txt'] }) } },
      { id: 'duplicate', type: 'function', function: { name: 'read', arguments: JSON.stringify({ paths: ['/workspace/hello.txt'] }) } }
    ]
  } }] }), { status: 200, headers: { 'content-type': 'application/json' } })));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Read the file.', mode: 'auto', dueAt: 0,
    model: null, reasoningEffort: null
  });

  await runApiProviderInput(input);

  await flushRecorder();
  const events = await readEvents(input.id);
  expect(events.some(event => event.kind === 'tool_call' && event.call.tool === 'read')).toBe(false);
  expect(events.some(event => event.kind === 'chat_error' && event.message.text.includes('duplicate tool call ids'))).toBe(true);
  expect(events.filter(event => event.kind === 'user_message')).toHaveLength(1);
});

it('records the exact image payload in the local conversation history', async () => {
  const bytes = await sharp({ create: { width: 2, height: 2, channels: 3, background: '#88aacc' } }).webp().toBuffer();
  const dataUrl = `data:image/webp;base64,${bytes.toString('base64')}`;
  const bodies: Array<{ messages: Array<{ content?: string | null | Array<unknown> }> }> = [];
  vi.stubGlobal('fetch', vi.fn(async (_url: RequestInfo | URL, init?: RequestInit) => {
    bodies.push(JSON.parse(String(init?.body)) as typeof bodies[number]);
    return new Response(JSON.stringify({ choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'I can see the sample.' } }] }), {
      status: 200, headers: { 'content-type': 'application/json' }
    });
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Describe this image.', mode: 'auto', dueAt: 0,
    model: null, reasoningEffort: null, images: [{ name: 'sample.webp', dataUrl }]
  });

  await runApiProviderInput(input);

  expect(JSON.stringify(bodies[0]?.messages.at(-1)?.content)).toContain('image_url');
  await flushRecorder();
  const userMessage = (await readEvents(input.id)).find(event => event.kind === 'user_message');
  expect(userMessage?.kind).toBe('user_message');
  if (userMessage?.kind !== 'user_message') throw new Error('API user image was not recorded');
  expect(userMessage.assets).toHaveLength(1);
  expect(await recordedInputImage(input.id, userMessage.assets![0]!.id)).toBe(dataUrl);
});

it('sends a selected OpenAI model to its direct chat-completions endpoint', async () => {
  const config = defaultConfig();
  await saveConfig({
    ...config,
    ui: { ...config.ui, chatExecutor: 'api' },
    providers: { api: { kind: 'openai', baseUrl: '' } },
    goal: { ...config.goal, model: 'gpt-4.1-mini' }
  });
  await setSecret('openaiChatApiKey', 'sk-proj-direct-test');
  const requests: Array<{ url: string; auth: string; model: string }> = [];
  vi.stubGlobal('fetch', vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => {
    requests.push({
      url: String(url),
      auth: new Headers(init?.headers).get('authorization') ?? '',
      model: (JSON.parse(String(init?.body)) as { model: string }).model
    });
    return Response.json({ choices: [{ finish_reason: 'stop', message: { role: 'assistant', content: 'Ready.' } }] });
  }));
  const input = await enqueueInput({
    id: randomUUID(), sessionId: null, text: 'Say ready.', mode: 'auto', dueAt: 0, model: null, reasoningEffort: null
  });
  await runApiProviderInput(input);
  expect(requests[0]).toEqual({ url: 'https://api.openai.com/v1/chat/completions', auth: 'Bearer sk-proj-direct-test', model: 'gpt-4.1-mini' });
  expect(await getSession(input.id)).toMatchObject({ selectedModel: { model: 'gpt-4.1-mini', apiProvider: { kind: 'openai' } } });

  const nextConfig = defaultConfig();
  await saveConfig({
    ...nextConfig,
    ui: { ...nextConfig.ui, chatExecutor: 'api' },
    providers: { api: { kind: 'custom', baseUrl: 'http://localhost:1234/v1' } },
    goal: { ...nextConfig.goal, model: 'changed-model' }
  });
  const followUp = await enqueueInput({
    id: randomUUID(), sessionId: input.id, text: 'Continue with the same model.', mode: 'auto', dueAt: 0,
    model: null, reasoningEffort: null
  });
  await runApiProviderInput(followUp);
  expect(requests[1]).toEqual(requests[0]);
});

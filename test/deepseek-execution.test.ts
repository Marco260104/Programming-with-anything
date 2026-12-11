import { expect, it, vi } from 'vitest';
// @ts-expect-error Browser extension scripts are plain JavaScript and are exercised directly here.
import { createDeepseekPageExecutor } from '../browser-extension/src/background/providers/execution/deepseek.js';
// @ts-expect-error Browser extension scripts are plain JavaScript and are exercised directly here.
import { createDeepseekReplyWatcher } from '../browser-extension/src/background/providers/execution/deepseek-reply-watch.js';
// @ts-expect-error Browser extension scripts are plain JavaScript and are exercised directly here.
import { openFreshDeepseekChat } from '../browser-extension/src/background/providers/deepseek-new-chat.js';

const conversationId = 'ds-00000000-0000-4000-8000-000000000001';
const requestId = '00000000-0000-4000-8000-000000000002';

it('accepts an upload receipt only from the tab holding that exact DeepSeek send claim', async () => {
  const call = vi.fn(async () => ({ ok: true, data: { ok: true } }));
  const executor = createDeepseekPageExecutor({
    chrome: { tabs: { get: async () => null }, runtime: { getPlatformInfo: async () => ({ os: 'win' }) } },
    activeTabs: { set: async () => undefined },
    call,
    tabReply: async () => null,
    createBrowserTab: async () => null,
    queryProviderTabs: async () => [],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: () => true,
    usableProviderTab: () => true,
    state: {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => ({ id: requestId, conversationId, tab: 7, phase: 'claimed' }),
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: async () => null,
      writeProviderTab: vi.fn(async () => true)
    }
  });

  await expect(executor.reportAttachmentUploaded({ id: requestId, conversationId }, { tab: { id: 7 } })).resolves.toEqual({ ok: true });
  expect(call).toHaveBeenCalledWith('/provider/page/progress', expect.objectContaining({
    body: JSON.stringify({ id: requestId, provider: 'deepseek', conversationId, attachmentsUploaded: true, generating: false })
  }));
  await expect(executor.reportAttachmentUploaded({ id: requestId, conversationId }, { tab: { id: 8 } })).resolves.toEqual({ ok: false });
  expect(call).toHaveBeenCalledTimes(1);
});

it('settles a pre-upload offer only after the content page confirms it without returning a chat reply', async () => {
  const attachmentId = '00000000-0000-4000-8000-000000000003';
  let posted: Record<string, unknown> | undefined;
  let complete: Record<string, unknown> | undefined;
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload' })),
    writeProviderTab: vi.fn(async () => true)
  };
  const executor = createDeepseekPageExecutor({
    chrome: { tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload', status: 'complete' }) }, runtime: { getPlatformInfo: async () => ({ os: 'win' }) } },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      const body = JSON.parse(init.body || '{}');
      if (path === '/provider/page/attachment') return { ok: true, data: { chunk: Buffer.from('%PDF-').toString('base64') } };
      if (path === '/provider/page') posted = body;
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string; [key: string]: unknown }) => {
      if (message.type === 'programming-with-anything-deepseek-status' || message.type === 'programming-with-anything-deepseek-snapshot') {
        return { signedIn: true, generating: false, hasConversation: true, conversationId, before: '', beforeIdentity: '' };
      }
      if (message.type === 'programming-with-anything-deepseek-complete') {
        complete = message;
        return { uploaded: true };
      }
      return null;
    },
    createBrowserTab: async () => null,
    queryProviderTabs: async () => [],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: () => true,
    state
  });

  executor.inspect({
    id: requestId, provider: 'deepseek', conversationId, text: '', fresh: false, uploadOnly: true,
    stop: false, attachments: [{ id: attachmentId, name: 'sample.pdf', mimeType: 'application/pdf', size: 5 }]
  }, true);

  await vi.waitFor(() => expect(posted).toMatchObject({ id: requestId, conversationId, attachmentUploaded: true }));
  expect(complete).toMatchObject({ text: '', uploadOnly: true, attachments: [{ id: attachmentId, chunks: [Buffer.from('%PDF-').toString('base64')] }] });
  expect(posted).not.toHaveProperty('text');
});

it('stages DeepSeek image uploads in the page world before confirming the app attachment', async () => {
  const attachmentId = '00000000-0000-4000-8000-000000000031';
  let posted: Record<string, unknown> | undefined;
  let complete: Record<string, unknown> | undefined;
  const executeScript = vi.fn(async () => [{ result: { ok: true } }]);
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload' })),
    writeProviderTab: vi.fn(async () => true)
  };
  const executor = createDeepseekPageExecutor({
    chrome: {
      tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload', status: 'complete' }) },
      runtime: { getPlatformInfo: async () => ({ os: 'win' }) },
      scripting: { executeScript }
    },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      if (path === '/provider/page/attachment') return { ok: true, data: { chunk: Buffer.from([1, 2, 3, 4]).toString('base64') } };
      if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string; [key: string]: unknown }) => {
      if (message.type === 'programming-with-anything-deepseek-status' || message.type === 'programming-with-anything-deepseek-snapshot') {
        return { signedIn: true, generating: false, hasConversation: true, conversationId, before: '', beforeIdentity: '' };
      }
      if (message.type === 'programming-with-anything-deepseek-attachment-state') return { presentIds: [] };
      if (message.type === 'programming-with-anything-deepseek-complete') {
        complete = message;
        return { uploaded: true };
      }
      return null;
    },
    createBrowserTab: async () => null,
    queryProviderTabs: async () => [],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: () => true,
    state
  });

  executor.inspect({
    id: requestId, provider: 'deepseek', conversationId, text: '', fresh: false, uploadOnly: true,
    stop: false, attachments: [{ id: attachmentId, name: 'probe.png', mimeType: 'image/png', size: 4 }]
  }, true);

  await vi.waitFor(() => expect(posted).toMatchObject({ id: requestId, conversationId, attachmentUploaded: true }));
  expect(executeScript).toHaveBeenCalledWith(expect.objectContaining({
    target: { tabId: 7 }, world: 'MAIN', args: [[{
      id: attachmentId, name: 'probe.png', mimeType: 'image/png', size: 4,
      chunks: [Buffer.from([1, 2, 3, 4]).toString('base64')]
    }]]
  }));
  expect(complete).toMatchObject({ preStagedAttachments: true, attachments: [{ id: attachmentId, name: 'probe.png' }] });
  expect((complete?.attachments as Array<Record<string, unknown>>)[0]).not.toHaveProperty('chunks');
});

it('routes a remove-only offer to its bound DeepSeek chat without retransferring file bytes', async () => {
  const attachmentId = '00000000-0000-4000-8000-000000000004';
  let posted: Record<string, unknown> | undefined;
  let complete: Record<string, unknown> | undefined;
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload' })),
    writeProviderTab: vi.fn(async () => true)
  };
  const call = vi.fn(async (path: string, init: { body?: string }) => {
    if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
    return { ok: true, data: { ok: true } };
  });
  const executor = createDeepseekPageExecutor({
    chrome: { tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/saved-upload', status: 'complete' }) }, runtime: { getPlatformInfo: async () => ({ os: 'win' }) } },
    activeTabs: { set: async () => undefined },
    call,
    tabReply: async (_tabId: number, message: { type: string; [key: string]: unknown }) => {
      if (message.type === 'programming-with-anything-deepseek-status' || message.type === 'programming-with-anything-deepseek-snapshot') {
        return { signedIn: true, generating: false, hasConversation: true, conversationId, before: '', beforeIdentity: '' };
      }
      if (message.type === 'programming-with-anything-deepseek-complete') {
        complete = message;
        return { removed: true };
      }
      return null;
    },
    createBrowserTab: async () => null,
    queryProviderTabs: async () => [],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: () => true,
    state
  });

  executor.inspect({
    id: '00000000-0000-4000-8000-000000000005', provider: 'deepseek', conversationId,
    text: '', fresh: false, removeOnly: true, stop: false,
    attachments: [{ id: attachmentId, name: 'sample.pdf', mimeType: 'application/pdf', size: 5 }]
  }, true);

  await vi.waitFor(() => expect(posted).toMatchObject({ attachmentRemoved: true, conversationId }));
  expect(complete).toMatchObject({ removeOnly: true, attachments: [{ id: attachmentId, name: 'sample.pdf' }] });
  expect(call.mock.calls.some(([route]) => route === '/provider/page/attachment')).toBe(false);
});

it('sends into the exact fresh DeepSeek page that already confirmed a pre-uploaded attachment', async () => {
  const boundPage = { provider: 'deepseek', tab: 7 };
  const complete = vi.fn(async (_message: Record<string, unknown>) => ({ text: 'Synthetic attachment answer.', pending: false, generating: false }));
  const call = vi.fn(async (_route: string, _init?: Record<string, unknown>) => ({ ok: true, data: { ok: true } }));
  const tabReply = vi.fn(async (_tabId: number, message: { type: string; [key: string]: unknown }) => {
    if (message.type === 'programming-with-anything-deepseek-status') {
      return { signedIn: true, generating: false, hasConversation: false, conversationId };
    }
    if (message.type === 'programming-with-anything-deepseek-snapshot') {
      return { signedIn: true, generating: false, hasConversation: false, conversationId, before: '', beforeIdentity: '' };
    }
    if (message.type === 'programming-with-anything-deepseek-complete') return complete(message);
    return null;
  });
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => boundPage),
    writeProviderTab: vi.fn(async () => true)
  };
  const executor = createDeepseekPageExecutor({
    chrome: {
      tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/', status: 'complete' }) },
      runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
    },
    activeTabs: { set: async () => undefined },
    call,
    tabReply,
    createBrowserTab: async () => null,
    queryProviderTabs: async () => [],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: () => true,
    state
  });

  executor.inspect({
    id: '00000000-0000-4000-8000-000000000023', provider: 'deepseek', conversationId,
    text: 'Summarize the synthetic PDF.', fresh: false, preparedAttachmentPage: true, stop: false
  }, true);

  await vi.waitFor(() => expect(call).toHaveBeenCalledWith('/provider/page', expect.objectContaining({
    body: expect.stringContaining('Synthetic attachment answer.')
  })));
  expect(complete).toHaveBeenCalledWith(expect.objectContaining({
    conversationId, fresh: false, preparedAttachmentPage: true, text: 'Summarize the synthetic PDF.'
  }));
  expect(call.mock.calls.some(([route, init]) => route === '/provider/page' &&
    String((init as { body?: string }).body).includes('no longer contains this chat history'))).toBe(false);
});

it('waits for a fresh DeepSeek workspace to finish hydrating before reporting sign-in', async () => {
  vi.useFakeTimers();
  try {
    let snapshots = 0;
    let posted: Record<string, unknown> | undefined;
    let completed: Record<string, unknown> | undefined;
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => null,
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => null),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: {
        tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/', status: 'complete' }) },
        debugger: {
          attach: vi.fn(async () => undefined),
          sendCommand: vi.fn(async () => undefined),
          detach: vi.fn(async () => undefined)
        },
        runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
      },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-status') return { signedIn: false };
        if (message.type === 'programming-with-anything-deepseek-snapshot') {
          snapshots += 1;
          return snapshots < 3
            ? { signedIn: false, hasConversation: false }
            : { signedIn: true, hasConversation: false, before: '', beforeIdentity: '' };
        }
        if (message.type === 'programming-with-anything-deepseek-complete') {
          completed = message;
          return { text: 'NF_HYDRATED_OK', pending: false, generating: false };
        }
        return null;
      },
      createBrowserTab: async () => ({ id: 7, url: 'https://chat.deepseek.com/', status: 'complete' }),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(async () => true),
      waitForTabReady: vi.fn(async () => true),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Short hydration test', stop: false, fresh: true }, false);
    for (let tick = 0; tick < 20 && !posted; tick += 1) await vi.advanceTimersByTimeAsync(250);

    expect(snapshots).toBeGreaterThanOrEqual(6);
    expect(posted).toMatchObject({ id: requestId, text: 'NF_HYDRATED_OK' });
    expect(completed).toMatchObject({ fresh: true, freshPagePrepared: true });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('reuses the active-tabs debugger lease while opening a fresh DeepSeek page', async () => {
  const attach = vi.fn(async () => undefined);
  const detach = vi.fn(async () => undefined);
  const sendCommand = vi.fn(async () => undefined);
  const chrome = {
    debugger: { attach, detach, sendCommand, getTargets: async () => [{ tabId: 7, attached: true }] },
    tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/', status: 'complete' }) },
    runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
  };
  const snapshot = await openFreshDeepseekChat({
    chrome,
    tabId: 7,
    previousSnapshot: { url: 'https://chat.deepseek.com/a/chat/s/old' },
    conversationPageUrl: (url: string) => url,
    tabReply: async () => ({ signedIn: true, hasConversation: false }),
    pollMs: 1
  });

  expect(snapshot).toMatchObject({ signedIn: true, hasConversation: false });
  expect(attach).not.toHaveBeenCalled();
  expect(detach).not.toHaveBeenCalled();
  expect(sendCommand).toHaveBeenCalledTimes(4);
});

it('opens a clean DeepSeek page for fresh recovery even when the old page is bound to the same app chat', async () => {
  const oldUrl = 'https://chat.deepseek.com/a/chat/s/same-app-chat';
  let currentUrl = oldUrl;
  let newChatOpened = false;
  let posted: Record<string, unknown> | undefined;
  let completed: Record<string, unknown> | undefined;
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7, url: oldUrl })),
    writeProviderTab: vi.fn(async () => true)
  };
  const sendCommand = vi.fn(async (_target: { tabId: number }, method: string, params: Record<string, unknown>) => {
    if (method === 'Input.dispatchKeyEvent' && params.type === 'keyUp' && params.code === 'KeyJ') {
      newChatOpened = true;
      currentUrl = 'https://chat.deepseek.com/';
    }
  });
  const executor = createDeepseekPageExecutor({
    chrome: {
      tabs: { get: async () => ({ id: 7, url: currentUrl, status: 'complete' }) },
      debugger: { attach: vi.fn(async () => undefined), detach: vi.fn(async () => undefined), sendCommand,
        getTargets: async () => [{ tabId: 7, attached: true }] },
      runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
    },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-status')
        return { signedIn: true, generating: false, hasConversation: true, conversationId };
      if (message.type === 'programming-with-anything-deepseek-snapshot')
        return { signedIn: true, generating: false, hasConversation: !newChatOpened, conversationId,
          before: newChatOpened ? '' : 'Old project answer',
          beforeIdentity: newChatOpened ? '' : 'message:old-project-answer' };
      if (message.type === 'programming-with-anything-deepseek-complete') {
        completed = message;
        return {
          text: 'PROGRAMMING_WITH_ANYTHING_READY', before: 'Prior project answer', beforeThink: '',
          beforeIdentity: 'message:prior-project-answer', answerIdentity: 'message:fresh-ready',
          freshPagePrepared: true, pending: false, generating: false
        };
      }
      return null;
    },
    createBrowserTab: vi.fn(),
    queryProviderTabs: async () => [{ id: 7, url: oldUrl, status: 'complete', lastAccessed: 1 }],
    restoreDeepseekTab: vi.fn(async () => true),
    waitForTabReady: vi.fn(async () => true),
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: (tab: { id?: number; status?: string }) => Number.isInteger(tab.id) && tab.status === 'complete',
    state
  });

  executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Restore the old project context', stop: false, fresh: true }, true);
  await vi.waitFor(() => expect(posted).toMatchObject({ id: requestId, text: 'PROGRAMMING_WITH_ANYTHING_READY' }));

  expect(sendCommand).toHaveBeenCalledTimes(4);
  expect(completed).toMatchObject({ fresh: true, freshPagePrepared: true, conversationId });
  expect(state.writeDeepseekSent).toHaveBeenCalledTimes(1);
});

it('falls back to the provider page New chat control when the browser shortcut cannot prepare a fresh page', async () => {
  const oldUrl = 'https://chat.deepseek.com/a/chat/s/old-project-history';
  let completed: Record<string, unknown> | undefined;
  let posted: Record<string, unknown> | undefined;
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7, url: oldUrl })),
    writeProviderTab: vi.fn(async () => true)
  };
  const executor = createDeepseekPageExecutor({
    chrome: {
      tabs: { get: async () => ({ id: 7, url: oldUrl, status: 'complete' }) },
      debugger: {
        attach: vi.fn(async () => undefined),
        detach: vi.fn(async () => undefined),
        getTargets: async () => [],
        sendCommand: vi.fn(async () => { throw new Error('debugger shortcut unavailable'); })
      },
      runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
    },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-status')
        return { signedIn: true, generating: false, hasConversation: true, conversationId };
      if (message.type === 'programming-with-anything-deepseek-snapshot')
        return { signedIn: true, generating: false, hasConversation: true, conversationId,
          before: 'Prior project answer', beforeIdentity: 'message:prior-project-answer' };
      if (message.type === 'programming-with-anything-deepseek-complete') {
        completed = message;
        return {
          text: 'PROGRAMMING_WITH_ANYTHING_READY', before: 'Prior project answer', beforeThink: '',
          beforeIdentity: 'message:prior-project-answer', answerIdentity: 'message:fresh-ready',
          freshPagePrepared: true, pending: false, generating: false
        };
      }
      return null;
    },
    createBrowserTab: vi.fn(),
    queryProviderTabs: async () => [{ id: 7, url: oldUrl, status: 'complete', lastAccessed: 1 }],
    restoreDeepseekTab: vi.fn(async () => true),
    waitForTabReady: vi.fn(async () => true),
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: (tab: { id?: number; status?: string }) => Number.isInteger(tab.id) && tab.status === 'complete',
    state
  });

  executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Synthetic project context recovery', stop: false, fresh: true }, true);
  await vi.waitFor(() => expect(posted).toMatchObject({ id: requestId, text: 'PROGRAMMING_WITH_ANYTHING_READY' }));

  expect(completed).toMatchObject({ fresh: true, conversationId });
  expect(completed).not.toHaveProperty('freshPagePrepared');
  expect(state.writeDeepseekSent).toHaveBeenCalledTimes(1);
});

it('waits through a transient blank MCP snapshot until DeepSeek changes to the new chat route', async () => {
  const oldUrl = 'https://chat.deepseek.com/a/chat/s/old-context';
  let currentUrl = oldUrl;
  let snapshots = 0;
  const chrome = {
    debugger: {
      attach: vi.fn(async () => undefined),
      detach: vi.fn(async () => undefined),
      sendCommand: vi.fn(async () => undefined),
      getTargets: async () => [{ tabId: 7, attached: true }]
    },
    tabs: { get: async () => ({ id: 7, url: currentUrl, status: 'complete' }) },
    runtime: { getPlatformInfo: async () => ({ os: 'win' }) }
  };
  const snapshot = await openFreshDeepseekChat({
    chrome,
    tabId: 7,
    previousSnapshot: { url: oldUrl, hasConversation: true },
    conversationPageUrl: (url: string) => url === oldUrl ? oldUrl : null,
    tabReply: async () => {
      snapshots++;
      if (snapshots === 1) return { signedIn: true, hasConversation: false };
      if (snapshots === 2) return { signedIn: true, hasConversation: true };
      currentUrl = 'https://chat.deepseek.com/';
      return { signedIn: true, hasConversation: false };
    },
    pollMs: 1
  });

  expect(snapshots).toBe(4);
  expect(snapshot).toMatchObject({ signedIn: true, hasConversation: false });
  expect(currentUrl).toBe('https://chat.deepseek.com/');
});

it('reports an MCP page-detection failure instead of sign-out when DeepSeek reports an active session', async () => {
  vi.useFakeTimers();
  try {
    let posted: Record<string, unknown> | undefined;
    let snapshots = 0;
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => null,
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7,
        url: 'https://chat.deepseek.com/a/chat/s/old-context-chat' })),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: { tabs: { get: async () => ({ id: 7,
        url: 'https://chat.deepseek.com/a/chat/s/old-context-chat', status: 'complete' }) } },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-status') return { signedIn: true };
        if (message.type === 'programming-with-anything-deepseek-snapshot') {
          snapshots++;
          return { signedIn: false, hasConversation: false };
        }
        if (message.type === 'programming-with-anything-deepseek-complete') return { text: 'should not send', generating: false };
        return null;
      },
      createBrowserTab: vi.fn(),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(async () => true),
      waitForTabReady: vi.fn(async () => true),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Synthetic detection check', stop: false, fresh: false }, false);
    for (let tick = 0; tick < 90 && !posted; tick++) await vi.advanceTimersByTimeAsync(250);

    expect(snapshots).toBeGreaterThan(1);
    expect(posted?.error).toContain('still signed in');
    expect(posted?.error).toContain('could not detect its chat controls');
    expect(posted?.error).not.toMatch(/sign in/i);
    expect(state.writeDeepseekSent).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('does not claim DeepSeek signed out when the browser bridge cannot verify the page', async () => {
  vi.useFakeTimers();
  try {
    let posted: Record<string, unknown> | undefined;
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => null,
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => ({ provider: 'deepseek', tab: 7,
        url: 'https://chat.deepseek.com/a/chat/s/existing-context' })),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: { tabs: { get: async () => ({ id: 7,
        url: 'https://chat.deepseek.com/a/chat/s/existing-context', status: 'complete' }) } },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-status') return { signedIn: false };
        if (message.type === 'programming-with-anything-deepseek-snapshot') return { signedIn: false, hasConversation: false };
        return null;
      },
      createBrowserTab: vi.fn(),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(async () => true),
      waitForTabReady: vi.fn(async () => true),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Synthetic MCP detection check', stop: false, fresh: false }, false);
    for (let tick = 0; tick < 90 && !posted; tick++) await vi.advanceTimersByTimeAsync(250);

    expect(posted?.error).toContain('could not verify the active DeepSeek session');
    expect(posted?.error).not.toMatch(/^Sign in to DeepSeek/i);
    expect(posted?.error).toContain('no message was sent');
    expect(state.writeDeepseekSent).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('refreshes the page adapter before every follow-up on an already-bound DeepSeek tab', async () => {
  let posted: Record<string, unknown> | undefined;
  let restored = false;
  let statusSawRefresh = false;
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async () => ({
      provider: 'deepseek', tab: 7, url: 'https://chat.deepseek.com/a/chat/s/project-context'
    })),
    writeProviderTab: vi.fn(async () => true)
  };
  const executor = createDeepseekPageExecutor({
    chrome: { tabs: { get: async () => ({
      id: 7, url: 'https://chat.deepseek.com/a/chat/s/project-context', status: 'complete'
    }) } },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-status') statusSawRefresh = restored;
      if (message.type === 'programming-with-anything-deepseek-snapshot') {
        return { signedIn: true, conversationId, hasConversation: true, before: 'Earlier project answer' };
      }
      if (message.type === 'programming-with-anything-deepseek-complete') {
        return { text: 'NF_PROJECT_HISTORY_OK: NF_PROJECT_CTX_42', pending: false, generating: false };
      }
      return null;
    },
    createBrowserTab: vi.fn(),
    queryProviderTabs: vi.fn(),
    restoreDeepseekTab: vi.fn(async () => { restored = true; return true; }),
    waitForTabReady: vi.fn(),
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: vi.fn(),
    state
  });

  executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Continue from project history', stop: false, fresh: false }, false);
  await vi.waitFor(() => expect(posted).toMatchObject({
    id: requestId, text: 'NF_PROJECT_HISTORY_OK: NF_PROJECT_CTX_42'
  }));

  expect(statusSawRefresh).toBe(true);
  expect(state.readProviderTab).toHaveBeenCalledWith(conversationId);
});

it('continues a DeepSeek reply at its explicit Continue control before finishing the input', async () => {
  vi.useFakeTimers();
  try {
    const partial = 'The response reached its first output limit, but the task is still being completed. '.repeat(2);
    const final = `${partial} The remaining steps are finished.`;
    let continueCount = 0;
    let posted: Record<string, unknown> | undefined;
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => ({ id: requestId, conversationId, tab: 7, before: '', beforeThink: '' }),
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => null),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: { tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/abc', status: 'complete' }) } },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-continue') {
          continueCount++;
          return { continued: true };
        }
        return {
          answer: continueCount ? final : partial,
          text: continueCount ? final : partial,
          think: '',
          generating: false,
          ...(continueCount ? {} : { continueAvailable: true })
        };
      },
      createBrowserTab: vi.fn(),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(),
      waitForTabReady: vi.fn(),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Finish the task', stop: false, fresh: false }, false);
    for (let tick = 0; tick < 24 && !posted; tick++) await vi.advanceTimersByTimeAsync(2_000);

    expect(continueCount).toBe(1);
    expect(posted).toMatchObject({ id: requestId, provider: 'deepseek', conversationId, text: final });
    expect(state.writeDeepseekSent).toHaveBeenCalledWith(null);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('waits for a late Continue control before finalizing a code-heavy answer', async () => {
  vi.useFakeTimers();
  try {
    const partial = 'Here are the examples.\n\n```cpp\n#include <iostream>\n#include <vector>\nint main() {\n  std::vector<int> values{1, 2};\n  std::cout << values.size();';
    const final = partial + '\n  return 0;\n}\n```\n\nThis completes the example.';
    let reads = 0;
    let continues = 0;
    let posted: Record<string, unknown> | undefined;
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Show complete C++ examples', stop: false, fresh: false };
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-continue') {
          continues++;
          return { continued: true };
        }
        if (message.type !== 'programming-with-anything-deepseek-read') return null;
        reads++;
        const answer = continues ? final : partial;
        return {
          answer,
          text: answer,
          think: '',
          generating: false,
          continueAvailable: continues === 0 && reads >= 10
        };
      },
      postDeepseekPage: async (_offer: unknown, result: unknown) => { posted = result as Record<string, unknown>; return true; },
      timings: { readMs: 50, watchMs: 90_000, pollMs: 2 }
    });

    const watching = watch(7, offer, '', '', '');
    for (let tick = 0; tick < 40 && !posted; tick++) await vi.advanceTimersByTimeAsync(2_000);
    await watching;

    expect(continues).toBe(1);
    expect(posted).toEqual({ text: final });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('suppresses DeepSeek temporary server errors when the page exposes Continue and resumes the same request', async () => {
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Complete the project task', stop: false, fresh: false };
  let snapshot = {
    answer: 'Servidor no disponible temporalmente.',
    text: 'Servidor no disponible temporalmente.',
    think: '', generating: false, continueAvailable: true
  };
  let continueCount = 0;
  const settle = vi.fn(async () => true);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call: async () => ({ ok: true, data: { ok: true } }),
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-continue') {
        continueCount++;
        snapshot = {
          answer: 'NF_RECOVERED: project task complete.',
          text: 'NF_RECOVERED: project task complete.',
          think: '', generating: false, continueAvailable: false
        };
        return { continued: true };
      }
      return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
    },
    postDeepseekPage: settle,
    timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 2 }
  });

  await watch(7, offer, '', '', '');

  expect(continueCount).toBe(1);
  expect(settle).toHaveBeenCalledWith(offer, { text: 'NF_RECOVERED: project task complete.' }, 7);
  expect(settle).not.toHaveBeenCalledWith(offer, { text: 'Servidor no disponible temporalmente.' }, 7);
});

it('clicks a stable Continue control when an older project chat shows no error or readable answer', async () => {
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Continue the existing project task', stop: false, fresh: false };
  let snapshot = { answer: '', text: '', think: '', generating: false, continueAvailable: true };
  let continueCount = 0;
  const settle = vi.fn(async () => true);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call: async () => ({ ok: true, data: { ok: true } }),
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-continue') {
        continueCount++;
        snapshot = { answer: 'The project task is complete.', text: 'The project task is complete.', think: '', generating: false, continueAvailable: false };
        return { continued: true };
      }
      return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
    },
    postDeepseekPage: settle,
    timings: { readMs: 50, watchMs: 2_000, pollMs: 1, emptyIdleMs: 5_000 }
  });

  await watch(7, offer, '', '', '');

  expect(continueCount).toBe(1);
  expect(settle).toHaveBeenCalledWith(offer, { text: 'The project task is complete.' }, 7);
});

it('reuses an inactive DeepSeek tab only when its prior conversation has a verified saved URL', async () => {
  const priorConversation = 'ds-00000000-0000-4000-8000-000000000099';
  const priorUrl = 'https://chat.deepseek.com/a/chat/s/saved-project';
  const newUrl = 'https://chat.deepseek.com/a/chat/s/new-project';
  let currentUrl = priorUrl;
  let posted: Record<string, unknown> | undefined;
  const completeMessages: Array<Record<string, unknown>> = [];
  let newChatOpened = false;
  const sendDebuggerCommand = vi.fn(async (_target: { tabId: number }, method: string, params: Record<string, unknown>) => {
    if (method === 'Input.dispatchKeyEvent' && params.type === 'keyUp' && params.code === 'KeyJ') {
      newChatOpened = true;
      currentUrl = 'https://chat.deepseek.com/';
    }
  });
  const state = {
    stoppedProviderOffers: new Set<string>(),
    readDeepseekSent: async () => null,
    writeDeepseekSent: vi.fn(async () => true),
    readProviderTab: vi.fn(async (id: string) => id === priorConversation
      ? { provider: 'deepseek', tab: 7, url: priorUrl }
      : null),
    writeProviderTab: vi.fn(async () => true)
  };
  const createBrowserTab = vi.fn();
  const updateTab = vi.fn(async (_id: number, options: { url?: string; active?: boolean }) => {
    if (options.url) { currentUrl = options.url; newChatOpened = false; }
  });
  const executor = createDeepseekPageExecutor({
    chrome: { tabs: {
      get: async () => ({ id: 7, url: currentUrl, status: 'complete' }),
      update: updateTab
    }, debugger: {
      attach: vi.fn(async () => undefined),
      sendCommand: sendDebuggerCommand,
      detach: vi.fn(async () => undefined)
    }, runtime: { getPlatformInfo: async () => ({ os: 'win' }) } },
    activeTabs: { set: async () => undefined },
    call: async (path: string, init: { body?: string }) => {
      if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
      return { ok: true, data: { ok: true } };
    },
    tabReply: async (_tabId: number, message: { type: string; [key: string]: unknown }) => {
      if (message.type === 'programming-with-anything-deepseek-status') {
        return { signedIn: true, generating: false, hasConversation: true, conversationId: priorConversation };
      }
      if (message.type === 'programming-with-anything-deepseek-snapshot') {
        return { signedIn: true, generating: false, hasConversation: !newChatOpened, conversationId: priorConversation,
          before: 'Saved answer', beforeIdentity: 'saved-answer' };
      }
      if (message.type === 'programming-with-anything-deepseek-complete') {
        completeMessages.push(message);
        if (message.conversationId === conversationId && message.fresh === true) {
          currentUrl = newUrl;
          return { text: 'NF_FRESH_CHAT_READY', pending: false, generating: false };
        }
        return { text: 'NF_OLD_CONTEXT_RESTORED: saved project answer', pending: false, generating: false };
      }
      return null;
    },
    createBrowserTab,
    queryProviderTabs: async () => [{ id: 7, url: priorUrl, status: 'complete', lastAccessed: 1 }],
    restoreDeepseekTab: async () => true,
    waitForTabReady: async () => true,
    isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
    usableProviderTab: (tab: { id?: number; status?: string }) => Number.isInteger(tab.id) && tab.status === 'complete',
    state
  });

  executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Open another chat', stop: false, fresh: true }, false);
  await vi.waitFor(() => expect(posted).toMatchObject({ id: requestId, text: 'NF_FRESH_CHAT_READY' }));

  expect(createBrowserTab).not.toHaveBeenCalled();
  expect(updateTab).toHaveBeenCalledWith(7, { active: true });
  expect(sendDebuggerCommand).toHaveBeenCalledTimes(4);
  expect(completeMessages[0]).toMatchObject({ conversationId, fresh: true, freshPagePrepared: true, rebindSavedConversation: true });
  expect(state.writeProviderTab).toHaveBeenCalledWith(conversationId, 7);

  posted = undefined;
  executor.inspect({
    id: '00000000-0000-4000-8000-000000000014', provider: 'deepseek',
    conversationId: priorConversation, text: 'Continue the saved project', stop: false, fresh: false
  }, true);
  await vi.waitFor(() => expect(posted).toMatchObject({
    id: '00000000-0000-4000-8000-000000000014', text: 'NF_OLD_CONTEXT_RESTORED: saved project answer'
  }));

  expect(currentUrl).toBe(priorUrl);
  expect(createBrowserTab).not.toHaveBeenCalled();
  expect(completeMessages[1]).toMatchObject({ conversationId: priorConversation, text: 'Continue the saved project', fresh: false });
});

it('retries a transient DeepSeek tab read failure without failing an already-sent reply', async () => {
  vi.useFakeTimers();
  try {
    let reads = 0;
    let posted: Record<string, unknown> | undefined;
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => ({ id: requestId, conversationId, tab: 7, before: '', beforeThink: '' }),
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => null),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: { tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/abc', status: 'complete' }) } },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string }) => {
        if (message.type === 'programming-with-anything-deepseek-read' && reads++ === 0) throw new Error('temporary extension channel reset');
        return { answer: 'PROGRAMMING_WITH_ANYTHING_READY', text: 'PROGRAMMING_WITH_ANYTHING_READY', think: '', generating: false };
      },
      createBrowserTab: vi.fn(),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(),
      waitForTabReady: vi.fn(),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Confirm the chat is ready', stop: false, fresh: false }, false);
    for (let tick = 0; tick < 8 && !posted; tick++) await vi.advanceTimersByTimeAsync(2_000);

    expect(reads).toBeGreaterThan(1);
    expect(posted).toMatchObject({ id: requestId, text: 'PROGRAMMING_WITH_ANYTHING_READY' });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('carries the old assistant-message identity into recovery and never posts the old reply', async () => {
  vi.useFakeTimers();
  try {
    let posted: Record<string, unknown> | undefined;
    const identitySeen: Array<string | undefined> = [];
    const oldAnswer = 'The previous task is already complete.';
    const state = {
      stoppedProviderOffers: new Set<string>(),
      readDeepseekSent: async () => ({
        id: requestId, conversationId, tab: 7, before: oldAnswer, beforeThink: '', beforeIdentity: 'assistant-old'
      }),
      writeDeepseekSent: vi.fn(async () => true),
      readProviderTab: vi.fn(async () => null),
      writeProviderTab: vi.fn(async () => true)
    };
    const executor = createDeepseekPageExecutor({
      chrome: { tabs: { get: async () => ({ id: 7, url: 'https://chat.deepseek.com/a/chat/s/abc', status: 'complete' }) } },
      activeTabs: { set: async () => undefined },
      call: async (path: string, init: { body?: string }) => {
        if (path === '/provider/page') posted = JSON.parse(init.body || '{}');
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string; beforeIdentity?: string }) => {
        if (message.type === 'programming-with-anything-deepseek-read') identitySeen.push(message.beforeIdentity);
        return { answer: '  The previous task is already   complete. ', answerIdentity: 'assistant-old', think: '', generating: false };
      },
      createBrowserTab: vi.fn(),
      queryProviderTabs: vi.fn(),
      restoreDeepseekTab: vi.fn(),
      waitForTabReady: vi.fn(),
      isDeepseekUrl: (url: string) => url.startsWith('https://chat.deepseek.com/'),
      usableProviderTab: vi.fn(),
      state,
      replyWatchTimings: { watchMs: 20, pollMs: 1, readMs: 5, readStaleMs: 100 }
    });

    executor.inspect({ id: requestId, provider: 'deepseek', conversationId, text: 'Now inspect the deployment.', stop: false, fresh: false }, false);
    await vi.advanceTimersByTimeAsync(50);

    expect(identitySeen.length).toBeGreaterThan(0);
    expect(identitySeen.every(identity => identity === 'assistant-old')).toBe(true);
    expect(posted).toMatchObject({ id: requestId, error: expect.stringContaining('did not finish this reply in time') });
    expect(posted).not.toHaveProperty('text');
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('keeps waiting when DeepSeek is reasoning without showing a public answer', async () => {
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
  const privateReasoning = 'I am inspecting the project files before editing, checking the requested changes, and preparing the implementation plan.';
  let snapshot = { answer: '', text: privateReasoning, think: privateReasoning, generating: false };
  const progress: Array<Record<string, unknown>> = [];
  const call = vi.fn(async (_path: string, init: { body?: string }) => {
    progress.push(JSON.parse(init.body ?? '{}'));
    return { ok: true, data: { ok: true } };
  });
  const settle = vi.fn(async () => true);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call,
    tabReply: async (_tabId: number, message: { type: string }) =>
      message.type === 'programming-with-anything-deepseek-read' ? snapshot : null,
    postDeepseekPage: settle,
    timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 2, emptyIdlePolls: 3 }
  });

  const watching = watch(7, offer, '', '', 'Initial private reasoning must never become a public progress message.');
  await new Promise(resolve => setTimeout(resolve, 30));
  expect(settle).not.toHaveBeenCalled();
  expect(progress).toHaveLength(1);
  expect(progress.every(item => item.text === '')).toBe(true);
  expect(progress.every(item => !String(item.text).includes('inspecting the project'))).toBe(true);

  snapshot = {
    answer: 'The requested changes are complete.',
    text: 'The requested changes are complete.',
    think: 'I am inspecting the project files before editing.',
    generating: false
  };
  await watching;
  expect(settle).toHaveBeenCalledWith(offer, { text: 'The requested changes are complete.' }, 7);
}, 15_000);

it('uses elapsed time, not slow empty polls, to recover an idle DeepSeek reply', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
    let readCount = 0;
    const snapshot = { answer: '', text: 'I am still reasoning privately.', think: 'I am still reasoning privately.', generating: false };
    const settle = vi.fn(async () => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string }) => {
        await new Promise(resolve => setTimeout(resolve, 8));
        if (message.type === 'programming-with-anything-deepseek-read') readCount++;
        return message.type === 'programming-with-anything-deepseek-read' ? snapshot : { before: '' };
      },
      postDeepseekPage: settle,
      timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 10, emptyIdleMs: 35 }
    });

    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(200);
    await watching;

    expect(readCount).toBeLessThan(10);
    expect(settle).toHaveBeenCalledWith(offer, {
      error: expect.stringContaining('stopped without returning a reply'),
      providerIdle: true
    });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('keeps long private DeepSeek work alive without exposing reasoning and settles its final answer', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
    const startedAt = Date.now();
    const privateReasoning = 'PRIVATE_REASONING_MUST_NEVER_BE_PUBLISHED';
    let snapshot = { answer: '', think: `${privateReasoning} 0`, generating: false };
    const stop = vi.fn(async () => ({ ok: true }));
    const settled = vi.fn(async () => true);
    const progressCalls: Array<{ path: string; options?: { body?: string } }> = [];
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async (path: string, options?: { body?: string }) => {
        progressCalls.push({ path, options });
        return { ok: true, data: { ok: true } };
      },
      tabReply: async (_tabId: number, message: { type: string; stop?: boolean }) => {
        await new Promise(resolve => setTimeout(resolve, 4));
        if (message.type === 'programming-with-anything-deepseek-complete' && message.stop) return stop();
        if (message.type !== 'programming-with-anything-deepseek-read') return null;

        const elapsed = Date.now() - startedAt;
        if (elapsed >= 140) {
          snapshot = {
            answer: 'The requested work is complete after updating the project and verifying the result.',
            think: `${privateReasoning} final`,
            generating: false
          };
        } else {
          snapshot = { answer: '', think: `${privateReasoning} ${Math.floor(elapsed / 20)}`, generating: false };
        }
        return snapshot;
      },
      postDeepseekPage: settled,
      timings: { readMs: 50, watchMs: 30, maxWatchMs: 500, readStaleMs: 500, pollMs: 5, emptyIdleMs: 30, stalledGenerationMs: 40 }
    });

    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(220);
    await watching;

    expect(stop).not.toHaveBeenCalled();
    expect(settled).toHaveBeenCalledWith(offer, {
      text: 'The requested work is complete after updating the project and verifying the result.'
    }, 7);
    expect(progressCalls.length).toBeGreaterThan(0);
    for (const call of progressCalls) {
      const body = JSON.parse(call.options?.body ?? '{}') as { text?: string };
      expect(body.text).not.toContain(privateReasoning);
      expect(body.text === '' || body.text === 'The requested work is complete after updating the project and verifying the result.').toBe(true);
    }
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('resets idle detection after DeepSeek Continue so resumed work can render its answer', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the task', stop: false, fresh: false };
    const startedAt = Date.now();
    let continueClicks = 0;
    const settled = vi.fn(async () => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string }) => {
        const elapsed = Date.now() - startedAt;
        if (message.type === 'programming-with-anything-deepseek-continue') {
          continueClicks++;
          return { continued: true };
        }
        if (message.type !== 'programming-with-anything-deepseek-read') return null;
        if (elapsed < 15) return { answer: '', think: '', generating: false, continueAvailable: true };
        if (elapsed < 40) return { answer: '', think: '', generating: false, continueAvailable: false };
        return {
          answer: 'The task is complete after the provider resumed and rendered the final answer.',
          think: '', generating: false, continueAvailable: false
        };
      },
      postDeepseekPage: settled,
      timings: { readMs: 50, watchMs: 100, readStaleMs: 500, pollMs: 5, emptyIdleMs: 30 }
    });

    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(100);
    await watching;

    expect(continueClicks).toBe(1);
    expect(settled).toHaveBeenCalledWith(offer, {
      text: 'The task is complete after the provider resumed and rendered the final answer.'
    }, 7);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('clicks DeepSeek Continue after private reasoning settles even when no public answer appeared', async () => {
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
  const privateReasoning = 'I inspected the files and made the required edits, but I need to continue checking the project and finish the verification.';
  let snapshot = { answer: '', text: privateReasoning, think: privateReasoning, generating: false, continueAvailable: true };
  let continueCount = 0;
  const settle = vi.fn(async () => true);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call: async () => ({ ok: true, data: { ok: true } }),
    tabReply: async (_tabId: number, message: { type: string }) => {
      if (message.type === 'programming-with-anything-deepseek-continue') {
        continueCount++;
        snapshot = {
          answer: 'The requested changes are complete.',
          text: 'The requested changes are complete.',
          think: privateReasoning,
          generating: false,
          continueAvailable: false
        };
        return { continued: true };
      }
      return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
    },
    postDeepseekPage: settle,
    timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 2, emptyIdlePolls: 3 }
  });

  await watch(7, offer, '', '', privateReasoning);

  expect(continueCount).toBe(1);
  expect(settle).toHaveBeenCalledWith(offer, { text: 'The requested changes are complete.' }, 7);
}, 15_000);

it('stops a DeepSeek generation that has no observable progress and marks it safe to resume', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
    let snapshot = { answer: '', text: '', think: '', generating: true };
    const stop = vi.fn(async () => {
      snapshot = { ...snapshot, generating: false };
      return { ok: true };
    });
    const settle = vi.fn(async (..._args: unknown[]) => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string; stop?: boolean }) => {
        if (message.type === 'programming-with-anything-deepseek-complete' && message.stop) return stop();
        return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
      },
      postDeepseekPage: settle,
      timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 10, stalledGenerationMs: 30, stopConfirmMs: 100 }
    });

    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(100);
    await watching;

    expect(stop).toHaveBeenCalledTimes(1);
    expect(settle).toHaveBeenCalledWith(offer, {
      error: expect.stringContaining('stopped making observable progress'),
      providerIdle: true
    }, 7);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('keeps a reply alive beyond its initial deadline while user-visible text progresses', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
    let snapshot = { answer: '', text: '', think: 'Reading the files.', generating: true };
    const stop = vi.fn(async () => ({ ok: true }));
    const settle = vi.fn(async () => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string; stop?: boolean }) => {
        if (message.type === 'programming-with-anything-deepseek-complete' && message.stop) return stop();
        return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
      },
      postDeepseekPage: settle,
      timings: { readMs: 50, watchMs: 20, maxWatchMs: 10, readStaleMs: 5_000, pollMs: 5, stalledGenerationMs: 30, stopConfirmMs: 100 }
    });

    setTimeout(() => { snapshot = { answer: 'I inspected the catalogue and am updating the logic.', text: '', think: 'Updating the catalogue logic.', generating: true }; }, 10);
    setTimeout(() => { snapshot = { answer: 'The requested changes are complete.', text: 'The requested changes are complete.', think: 'The tests passed.', generating: false }; }, 20);
    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(200);
    await watching;

    expect(stop).not.toHaveBeenCalled();
    expect(settle).toHaveBeenCalledWith(offer, { text: 'The requested changes are complete.' }, 7);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('does not mark a DeepSeek request safe to resume unless generation is explicitly confirmed stopped', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Finish the project', stop: false, fresh: false };
    const snapshot = { answer: '', text: '', think: '', generating: true };
    const settle = vi.fn(async (..._args: unknown[]) => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string; stop?: boolean }) => {
        if (message.type === 'programming-with-anything-deepseek-complete' && message.stop) return { ok: true };
        return message.type === 'programming-with-anything-deepseek-read' ? snapshot : null;
      },
      postDeepseekPage: settle,
      timings: { readMs: 50, watchMs: 500, maxWatchMs: 5_000, readStaleMs: 5_000, pollMs: 10, stalledGenerationMs: 30, stopConfirmMs: 100 }
    });

    const watching = watch(7, offer, '', '', '');
    await vi.advanceTimersByTimeAsync(200);
    await watching;

    expect(settle).toHaveBeenCalledTimes(1);
    const failure = settle.mock.calls[0]?.[1] as Record<string, unknown> | undefined;
    expect(failure).toMatchObject({ error: expect.stringContaining('did not confirm that generation stopped') });
    expect(failure).not.toHaveProperty('providerIdle');
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('does not publish a whitespace-different old answer from the snapshot recovery path', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'What changed today?', stop: false, fresh: false };
    const before = 'Yesterday\'s answer is still visible.';
    const settled = vi.fn(async (_offer: unknown, _body: Record<string, unknown>) => true);
    let reads = 0;
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string; beforeIdentity?: string }) => {
        if (message.type === 'programming-with-anything-deepseek-read') {
          reads++;
          throw new Error('temporary read failure');
        }
        return {
          before: '  Yesterday\'s   answer is still visible.  ',
          beforeIdentity: 'assistant-yesterday',
          beforeThink: '',
          generating: false
        };
      },
      postDeepseekPage: settled,
      timings: { readMs: 5, watchMs: 30, readStaleMs: 100, pollMs: 1, emptyIdleMs: 4 }
    });

    const watching = watch(7, offer, before, '', '', 'assistant-yesterday');
    await vi.advanceTimersByTimeAsync(100);
    await watching;

    expect(reads).toBeGreaterThan(2);
    expect(settled).toHaveBeenCalled();
    expect(settled.mock.calls.every(([, body]) => !('text' in body))).toBe(true);
    expect(settled.mock.calls.at(-1)?.[1]).toMatchObject({ error: expect.stringContaining('did not finish this reply in time') });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('recovers when an idle provider page keeps showing the previous non-empty answer', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'What changed today?', stop: false, fresh: false };
    const previousAnswer = 'Yesterday’s answer is still visible in the provider chat.';
    const settled = vi.fn(async () => true);
    const snapshot = {
      answer: previousAnswer,
      answerIdentity: 'assistant-yesterday',
      think: '',
      generating: false
    };
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async (_tabId: number, message: { type: string }) => message.type === 'programming-with-anything-deepseek-read'
        ? snapshot
        : {
            before: previousAnswer,
            beforeIdentity: 'assistant-yesterday',
            beforeThink: '',
            generating: false
          },
      postDeepseekPage: settled,
      timings: { readMs: 5, watchMs: 250, readStaleMs: 1_000, pollMs: 5, emptyIdleMs: 20 }
    });

    const watching = watch(7, offer, previousAnswer, '', '', 'assistant-yesterday');
    await vi.advanceTimersByTimeAsync(100);
    await watching;

    expect(settled).toHaveBeenCalledWith(offer, {
      error: expect.stringContaining('stopped without returning a reply'),
      providerIdle: true
    });
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('accepts the same answer text when the page identifies a new assistant message', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Please confirm.', stop: false, fresh: false };
    const settled = vi.fn(async () => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async () => ({
        answer: 'Yes, it is ready.',
        answerIdentity: 'assistant-today',
        think: '',
        generating: false
      }),
      postDeepseekPage: settled,
      timings: { readMs: 5, watchMs: 100, readStaleMs: 100, pollMs: 1 }
    });

    const watching = watch(7, offer, 'Yes, it is ready.', '', '', 'assistant-yesterday');
    await vi.advanceTimersByTimeAsync(40);
    await watching;

    expect(settled).toHaveBeenCalledWith(offer, { text: 'Yes, it is ready.' }, 7);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('does not trust a provisional node identity recreated after the provider page reloads', async () => {
  vi.useFakeTimers();
  try {
    const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Check the deployment again.', stop: false, fresh: false };
    const settled = vi.fn(async (_offer: unknown, _body: Record<string, unknown>) => true);
    const watch = createDeepseekReplyWatcher({
      stoppedProviderOffers: new Set<string>(),
      call: async () => ({ ok: true, data: { ok: true } }),
      tabReply: async () => ({ answer: 'Still complete.', answerIdentity: 'node:new-page:1', think: '', generating: false }),
      postDeepseekPage: settled,
      timings: { readMs: 5, watchMs: 15, readStaleMs: 100, pollMs: 1 }
    });

    const watching = watch(7, offer, 'Still complete.', '', '', 'node:old-page:3');
    await vi.advanceTimersByTimeAsync(30);
    await watching;

    expect(settled).toHaveBeenCalled();
    expect(settled.mock.calls.every(([, body]) => !('text' in body))).toBe(true);
  } finally {
    vi.useRealTimers();
  }
}, 15_000);

it('passes the saved assistant-message identity to every provider read', async () => {
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'What now?', stop: false, fresh: false };
  const reads: Array<{ beforeIdentity?: string }> = [];
  const settled = vi.fn(async () => true);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call: async () => ({ ok: true, data: { ok: true } }),
    tabReply: async (_tabId: number, message: { type: string; beforeIdentity?: string }) => {
      if (message.type === 'programming-with-anything-deepseek-read') {
        reads.push(message);
        return { answer: 'Here is the current answer.', answerIdentity: 'assistant-current', generating: false };
      }
      return null;
    },
    postDeepseekPage: settled,
    timings: { readMs: 5, watchMs: 100, readStaleMs: 100, pollMs: 1 }
  });

  await watch(7, offer, '', '', '', 'assistant-before');

  expect(reads.length).toBeGreaterThan(0);
  expect(reads.every(message => message.beforeIdentity === 'assistant-before')).toBe(true);
  expect(settled).toHaveBeenCalledWith(offer, { text: 'Here is the current answer.' }, 7);
});

it('keeps a reply alive through a simulated 31-minute task with steady visible progress', async () => {
  vi.useFakeTimers();
  let progressMinute = 0;
  let snapshot = {
    answer: 'Progress 00/31', answerIdentity: 'assistant-long-task', think: '', generating: true
  };
  let posted: Record<string, unknown> | undefined;
  const offer = { id: requestId, provider: 'deepseek', conversationId, text: 'Complete the long project task.', stop: false, fresh: false };
  const settle = vi.fn(async (_offer: unknown, body: Record<string, unknown>) => {
    posted = body;
    return true;
  });
  const advanceProgress = setInterval(() => {
    progressMinute++;
    snapshot = progressMinute >= 31
      ? { answer: 'The long task is complete after reviewing the project, applying the requested changes, and checking the results.', answerIdentity: 'assistant-long-task', think: '', generating: false }
      : { answer: `Progress ${String(progressMinute).padStart(2, '0')}/31`, answerIdentity: 'assistant-long-task', think: '', generating: true };
  }, 60_000);
  const watch = createDeepseekReplyWatcher({
    stoppedProviderOffers: new Set<string>(),
    call: async () => ({ ok: true, data: { ok: true } }),
    tabReply: async (_tabId: number, message: { type: string }) =>
      message.type === 'programming-with-anything-deepseek-read' ? snapshot : null,
    postDeepseekPage: settle,
    timings: { readMs: 5, watchMs: 5 * 60_000, readStaleMs: 5 * 60_000, pollMs: 60_000, stalledGenerationMs: 32 * 60_000 }
  });

  try {
    const watching = watch(7, offer, '', '', '', 'assistant-before');
    await vi.advanceTimersByTimeAsync(36 * 60_000);
    await watching;

    expect(progressMinute).toBeGreaterThanOrEqual(31);
    expect(posted).toEqual({ text: snapshot.answer });
    expect(String(posted?.text)).toContain('long task is complete');
  } finally {
    clearInterval(advanceProgress);
    vi.useRealTimers();
  }
}, 15_000);

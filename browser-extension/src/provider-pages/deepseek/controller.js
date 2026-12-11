(() => {
  if (globalThis.__programmingWithAnythingDeepseekContent) return;
  const api = globalThis.PROGRAMMING_WITH_ANYTHING_DEEPSEEK;
  const agent = globalThis.PROGRAMMING_WITH_ANYTHING_PAGE_AGENT;
  if (!api || !agent) return;

  agent.install({
    guard: '__programmingWithAnythingDeepseekContent',
    api,
    provider: 'deepseek',
    prefix: 'ds',
    namespace: 'programming-with-anything-deepseek',
    keys: () => ({ session: 'programming-with-anything.providerSession', claim: 'programming-with-anything.sendClaim', preparedAttachmentPage: 'programming-with-anything.preparedAttachmentPage' }),
    legacyKeys: () => ({
      'programming-with-anything.providerSession': 'neuraljam.providerSession',
      'programming-with-anything.sendClaim': 'neuraljam.sendClaim'
    }),
    includeThink: true,
    allowPreparedAttachmentPage: true,
    bindUnclaimed: true,
    rejectBoundFresh: true,
    composerMs: 15_000,
    // Long DeepSeek generations can remain active while Programming with anything is preparing
    // the next tool round. Give the current reply time to settle before failing
    // the queued follow-up as a provider error.
    idleMs: 120_000,
    insertMs: 3_000,
    sendMs: 5_000,
    startMs: 20_000,
    finishMs: 25_000,
    signInMessage: 'Programming with anything could not verify the DeepSeek session or chat controls through its browser companion. No sign-in state was changed and no message was sent. Refresh the DeepSeek page and retry; if DeepSeek itself shows a sign-in page, sign in there.',
    reportAttachmentsUploaded: details => new Promise(resolve => {
      try {
        chrome.runtime.sendMessage({
          type: 'programming-with-anything-deepseek-attachment-uploaded',
          id: details.id,
          conversationId: details.conversationId
        }, response => {
          void chrome.runtime.lastError;
          resolve(response);
        });
      } catch { resolve(null); }
    }),
    attachmentMs: 300_000,
    mark: { id: 'programming-with-anything-deepseek-badge', text: () => 'Programming with anything' },
    legacyMarkIds: ['neural-jam-deepseek-badge']
  });
})();

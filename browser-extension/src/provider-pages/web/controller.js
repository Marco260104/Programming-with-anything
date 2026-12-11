(() => {
  if (globalThis.__programmingWithAnythingProviderContent) return;
  const api = globalThis.PROGRAMMING_WITH_ANYTHING_PROVIDER;
  const agent = globalThis.PROGRAMMING_WITH_ANYTHING_PAGE_AGENT;
  if (!api || !agent || typeof api.provider !== 'string') return;

  const provider = api.provider;
  const prefixes = { kimi: 'km', qwen: 'qw', glm: 'gm' };
  if (!prefixes[provider]) return;

  agent.install({
    guard: '__programmingWithAnythingProviderContent',
    api,
    provider,
    prefix: prefixes[provider],
    namespace: 'programming-with-anything-provider',
    keys: current => ({
      session: `programming-with-anything.session.${current}`,
      claim: `programming-with-anything.sendClaim.${current}`
    }),
    legacyKeys: current => ({
      [`programming-with-anything.session.${current}`]: `neuraljam.session.${current}`,
      [`programming-with-anything.sendClaim.${current}`]: `neuraljam.sendClaim.${current}`
    }),
    includeProvider: true,
    verifySignIn: true,
    composerMs: 15_000,
    idleMs: 20_000,
    insertMs: 4_000,
    sendMs: 5_000,
    startMs: 20_000,
    finishMs: 25_000,
    signInMessage: `Sign in to ${provider.toUpperCase()} in this browser, then try again.`,
    mark: { id: 'programming-with-anything-provider-mark', text: current => `Programming with anything · ${current.toUpperCase()}` },
    legacyMarkIds: ['neural-jam-provider-mark']
  });
})();

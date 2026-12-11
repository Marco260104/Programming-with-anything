import { pathToFileURL } from 'node:url';

const GITHUB_API = 'https://api.github.com';
const API_VERSION = '2022-11-28';

function releaseLookupUrl(apiBase, repository, tag) {
  const base = apiBase.replace(/\/$/, '');
  return `${base}/repos/${repository}/releases/tags/${encodeURIComponent(tag)}`;
}

function releaseLookupHeaders(token) {
  return {
    Accept: 'application/vnd.github+json',
    ...(token ? { Authorization: `Bearer ${token}` } : {}),
    'X-GitHub-Api-Version': API_VERSION,
    'User-Agent': 'programming-with-anything-release-preflight'
  };
}

function requireReleaseInputs({ repository, tag, token }) {
  if (!repository || !repository.includes('/')) throw new Error('Repository is missing or invalid');
  if (!tag) throw new Error('Release tag is missing');
}

async function lookupFailure(response, tag) {
  if (response.status === 200) {
    throw new Error(`Release ${tag} already exists; refusing to overwrite it.`);
  }

  const detail = (await response.text()).trim().replace(/\s+/g, ' ').slice(0, 500);
  const suffix = detail ? `: ${detail}` : '';
  throw new Error(
    `GitHub release lookup failed with HTTP ${response.status}${suffix}; refusing to assume the release is absent.`
  );
}

export async function assertReleaseAbsent({
  repository,
  tag,
  token,
  fetchImpl = globalThis.fetch,
  apiBase = GITHUB_API
}) {
  requireReleaseInputs({ repository, tag, token });

  const response = await fetchImpl(releaseLookupUrl(apiBase, repository, tag), {
    headers: releaseLookupHeaders(token)
  });

  if (response.status === 404) return;
  await lookupFailure(response, tag);
}

async function main(environment = process.env) {
  const tag = environment.CIRCLE_TAG || environment.TAG;
  await assertReleaseAbsent({
    repository: environment.PROGRAMMING_WITH_ANYTHING_REPOSITORY || 'Marco260104/programming-with-anything',
    tag,
    token: environment.GH_TOKEN
  });
  process.stdout.write(`Release ${tag} does not exist yet.\n`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => {
    process.stderr.write(`${error?.stack || error}\n`);
    process.exitCode = 1;
  });
}

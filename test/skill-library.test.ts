import { beforeEach, afterEach, expect, it, vi } from 'vitest';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { makeTempDir, removeTempDir } from './helpers.js';
import { defaultConfig, getConfig, initConfigPath, saveConfig } from '../backend/infrastructure/settings/config.js';
import { initSkillsPath, listSkills } from '../backend/domains/skills/storage/catalog.js';
import { importSkillPackage } from '../backend/domains/skills/storage/packages.js';
import { removeSkill } from '../backend/domains/skills/storage/local-files.js';
import { listSkillLibrary, readLibrarySkill, skillLibraryInstructions } from '../backend/domains/skills/skill-library.js';
import type { LibrarySkill } from '../contracts/skills.js';

let root: string, project: string;
const contents = (name: string, body = 'Keep all instructions.') => `---\nname: ${name}\ndescription: >-\n  Check the source\n  before editing.\n---\n${body}`;
async function write(file: string, text: string | Buffer): Promise<void> {
  await fs.mkdir(path.dirname(file), { recursive: true }); await fs.writeFile(file, text);
}
beforeEach(async () => {
  root = await makeTempDir('programming-with-anything-skill-library-'); project = path.join(root, 'project');
  await fs.mkdir(project); await fs.mkdir(path.join(project, '.git'));
  vi.stubEnv('USERPROFILE', path.join(root, 'home')); vi.stubEnv('HOME', path.join(root, 'home'));
  vi.stubEnv('PROGRAMMING_WITH_ANYTHING_HOME', path.join(root, 'programming-with-anything')); vi.stubEnv('ProgramData', path.join(root, 'admin'));
  initConfigPath(root); await saveConfig({ ...defaultConfig(), roots: [{ name: 'workspace', path: root }] });
  await initSkillsPath(root);
});
afterEach(async () => { vi.unstubAllEnvs(); await removeTempDir(root); });

it('imports every resource and removes the whole package so it can be imported again', async () => {
  const source = path.join(root, 'sources', 'review');
  await write(path.join(source, 'SKILL.md'), contents('Review'));
  await write(path.join(source, 'references', 'notes.txt'), 'Resource bytes\r\n');
  await write(path.join(source, 'assets', 'binary.dat'), Buffer.from([0, 1, 255]));
  await write(path.join(source, 'agents', 'openai.yaml'), 'interface: { display_name: "Evidence review" }\npolicy: { allow_implicit_invocation: false }');
  await importSkillPackage(source);
  expect(await fs.readFile(path.join(root, 'skills/review/references/notes.txt'), 'utf8')).toBe('Resource bytes\r\n');
  const library = await listSkillLibrary({ projectPath: project });
  expect(library.skills[0]).toMatchObject({ id: 'review', managed: true, displayName: 'Evidence review', allowImplicitInvocation: false });
  expect(skillLibraryInstructions(library)).not.toContain('Evidence review');
  expect((await readLibrarySkill('review', { projectPath: project }, library)).text).toBe(contents('Review'));
  await removeSkill('review', directory => fs.rename(directory, path.join(root, 'removed-review')));
  expect(await listSkills()).toEqual([]);
  expect(await fs.readFile(path.join(root, 'removed-review/assets/binary.dat'))).toEqual(Buffer.from([0, 1, 255]));
  await expect(importSkillPackage(source)).resolves.toMatchObject({ id: 'review' });
});

it('keeps commands stable when another package with the same name appears or disappears', async () => {
  const filename = path.join(project, '.agents/skills/first/SKILL.md');
  await write(filename, contents('Review'));
  const before = await listSkillLibrary({ projectPath: project });
  expect(before.skills).toHaveLength(1);
  const command = before.skills[0]!.id;
  await write(path.join(project, '.neural-jam/skills/second/SKILL.md'), contents('Review', 'Other instructions.'));
  const both = await listSkillLibrary({ projectPath: project });
  expect(new Set(both.skills.map(skill => skill.id)).size).toBe(2);
  expect(both.skills.find(skill => skill.path.endsWith('/first/SKILL.md'))!.id).toBe(command);
  expect((await readLibrarySkill(command, { projectPath: project })).text).toBe(contents('Review'));
  expect((await listSkillLibrary()).skills).toEqual([]);
});

it('discovers new Programming with anything paths and retains existing project Skill folders', async () => {
  const appHome = path.join(root, 'programming-with-anything-home');
  vi.stubEnv('PROGRAMMING_WITH_ANYTHING_HOME', appHome);
  await write(path.join(appHome, 'skills/private/SKILL.md'), contents('Private'));
  await write(path.join(project, '.programming-with-anything/skills/current/SKILL.md'), contents('Current project'));
  await write(path.join(project, '.neural-jam/skills/previous/SKILL.md'), contents('Previous project'));
  const library = await listSkillLibrary({ projectPath: project });
  expect(library.skills.map(skill => [skill.name, skill.source]).sort()).toEqual([
    ['Current project', 'project-programming-with-anything'],
    ['Previous project', 'project-programming-with-anything'],
    ['Private', 'programming-with-anything-home']
  ]);
});

it('deduplicates a managed package link against the same discovered SKILL.md', async () => {
  const source = path.join(project, '.agents/skills/review');
  await write(path.join(source, 'SKILL.md'), contents('Review'));
  await fs.symlink(source, path.join(root, 'skills', 'review'), process.platform === 'win32' ? 'junction' : 'dir');
  const library = await listSkillLibrary({ projectPath: project });
  expect(library.skills).toHaveLength(1);
  expect(library.skills[0]).toMatchObject({ id: 'review', managed: true, path: '/skills/review/SKILL.md' });
});

it('honors layered config and both YAML policy styles while keeping package resources out of discovery', async () => {
  await write(path.join(project, '.agents/skills/review/SKILL.md'), contents('Review'));
  await write(path.join(project, '.agents/skills/review/references/example/SKILL.md'), contents('Example only'));
  await write(path.join(root, 'programming-with-anything/skills/.system/default/SKILL.md'), contents('System skill'));
  await write(path.join(root, 'programming-with-anything/config.toml'), '[skills]\ninclude_instructions = false\nbundled = { enabled = false }\n[[skills.config]]\nname = "Review"\nenabled = false');
  expect((await listSkillLibrary({ projectPath: project })).skills).toEqual([]);
  await write(path.join(project, '.neural-jam/config.toml'), '[skills]\ninclude_instructions = true\nmax_context_tokens = 3_000\n[[skills.config]]\nname = "Review"\nenabled = true');
  const library = await listSkillLibrary({ projectPath: project });
  expect(library.includeInstructions).toBe(true); expect(library.maxContextTokens).toBe(3000);
  expect(library.skills.map(skill => skill.name)).toEqual(['Review']);
  expect(library.errors).toEqual([]);
});

it('reads the user\'s own Skill folders read-only without approving their homes', async () => {
  await write(path.join(root, 'home/.agents/skills/private/SKILL.md'), contents('Private'));
  await saveConfig({ ...getConfig(), roots: [{ name: 'project', path: project }] });
  const location = path.join(project, '.agents/skills'); await fs.mkdir(location, { recursive: true });
  await fs.symlink(path.join(root, 'home/.agents/skills/private'), path.join(location, 'linked'), process.platform === 'win32' ? 'junction' : 'dir');
  const library = await listSkillLibrary({ projectPath: project });
  // ~/.agents is not approved, yet its Skill is listed once under the read-only /user-skills path.
  expect(library.skills.map(skill => [skill.name, skill.path])).toEqual([['Private', '/user-skills/agents/skills/private/SKILL.md']]);
  expect((await readLibrarySkill(library.skills[0]!.id, { projectPath: project }, library)).text).toBe(contents('Private'));
  expect(library.errors).toEqual([]);
  // Without the Read files permission nothing is discovered.
  await saveConfig({ ...getConfig(), capabilities: { ...getConfig().capabilities, read: false } });
  expect((await listSkillLibrary({})).skills).toEqual([]);
});

it('rejects linked package resources without publishing a partial SKILL.md', async () => {
  const source = path.join(root, 'sources', 'linked');
  await write(path.join(source, 'SKILL.md'), contents('Linked'));
  await fs.mkdir(path.join(root, 'outside'));
  await fs.symlink(path.join(root, 'outside'), path.join(source, 'references'), process.platform === 'win32' ? 'junction' : 'dir');
  await expect(importSkillPackage(source)).rejects.toThrow(/links|linked/i);
  expect(await listSkills()).toEqual([]);
  await expect(fs.stat(path.join(root, 'skills/linked'))).rejects.toThrow();
});

it('discovers Skills from enabled Claude Code plugins and Claude\'s own Skills folders', async () => {
  vi.stubEnv('CLAUDE_CONFIG_DIR', path.join(root, 'claude'));
  const claude = path.join(root, 'claude');
  const cache = path.join(claude, 'plugins/cache/team-market');
  const installed = (name: string, version: string, extra: Record<string, unknown> = {}) =>
    [{ scope: 'user', installPath: path.join(cache, name, version), version, ...extra }];
  await write(path.join(cache, 'review-pack/1.2.0/.claude-plugin/plugin.json'), JSON.stringify({ name: 'review-pack' }));
  await write(path.join(cache, 'review-pack/1.2.0/skills/audit/SKILL.md'), contents('Audit', 'Claude plugin instructions.'));
  await write(path.join(cache, 'off-pack/1.0.0/skills/off/SKILL.md'), contents('Off'));
  await write(path.join(cache, 'unlisted-pack/1.0.0/skills/unlisted/SKILL.md'), contents('Unlisted'));
  await write(path.join(cache, 'wrong-name/1.0.0/.claude-plugin/plugin.json'), JSON.stringify({ name: 'something-else' }));
  await write(path.join(cache, 'wrong-name/1.0.0/skills/wrong/SKILL.md'), contents('Wrong'));
  await write(path.join(root, 'elsewhere/escape/1.0.0/skills/escape/SKILL.md'), contents('Escape'));
  await write(path.join(cache, 'project-pack/1.0.0/skills/project-only/SKILL.md'), contents('ProjectOnly'));
  await write(path.join(claude, 'plugins/installed_plugins.json'), JSON.stringify({ version: 2, plugins: {
    'review-pack@team-market': installed('review-pack', '1.2.0'),
    'off-pack@team-market': installed('off-pack', '1.0.0'),
    'unlisted-pack@team-market': installed('unlisted-pack', '1.0.0'),
    'wrong-name@team-market': installed('wrong-name', '1.0.0'),
    'escape@team-market': [{ scope: 'user', installPath: path.join(root, 'elsewhere/escape/1.0.0'), version: '1.0.0' }],
    'project-pack@team-market': installed('project-pack', '1.0.0', { scope: 'project', projectPath: project })
  } }));
  await write(path.join(claude, 'settings.json'), JSON.stringify({ enabledPlugins: {
    'review-pack@team-market': true, 'off-pack@team-market': false, 'wrong-name@team-market': true,
    'escape@team-market': true, 'project-pack@team-market': true
  } }));
  await write(path.join(claude, 'skills/personal/SKILL.md'), contents('Personal'));
  await write(path.join(project, '.claude/skills/repo-skill/SKILL.md'), contents('RepoSkill'));

  const library = await listSkillLibrary({ projectPath: project });
  const names = library.skills.map(skill => skill.name).sort();
  // A package manifest may name the plugin differently; Claude Code goes by the marketplace entry.
  expect(names).toEqual(['Audit', 'Personal', 'ProjectOnly', 'RepoSkill', 'Wrong']);
  const audit = library.skills.find(skill => skill.name === 'Audit')!;
  expect(audit).toMatchObject({ source: 'claude-plugin', scope: 'user', managed: false,
    claudePlugin: { pluginId: 'review-pack@team-market', pluginName: 'review-pack', marketplaceName: 'team-market', version: '1.2.0', skillPath: 'audit' } });
  expect(audit.id).toMatch(/^audit--claude-[0-9a-f]{12}$/);
  expect((await readLibrarySkill(audit.id, { projectPath: project }, library)).text).toBe(contents('Audit', 'Claude plugin instructions.'));
  expect(library.skills.find(skill => skill.name === 'Personal')).toMatchObject({ source: 'claude-home', scope: 'user' });
  expect(library.skills.find(skill => skill.name === 'RepoSkill')).toMatchObject({ source: 'project-claude', scope: 'repo' });
  expect(library.errors.join(' ')).toContain('escape@team-market');

  // A project's own settings can switch a plugin off, and a project-scoped install stays with its project.
  await write(path.join(project, '.claude/settings.local.json'), JSON.stringify({ enabledPlugins: { 'review-pack@team-market': false } }));
  expect((await listSkillLibrary({ projectPath: project })).skills.map(skill => skill.name)).not.toContain('Audit');
  expect((await listSkillLibrary()).skills.map(skill => skill.name).sort()).toEqual(['Audit', 'Personal', 'Wrong']);
});

it('keeps a Claude plugin Skill\'s command across a plugin update', async () => {
  vi.stubEnv('CLAUDE_CONFIG_DIR', path.join(root, 'claude'));
  const claude = path.join(root, 'claude');
  const cache = path.join(claude, 'plugins/cache/team-market/review-pack');
  const install = async (version: string, body: string) => {
    await write(path.join(cache, version, 'skills/audit/SKILL.md'), contents('Audit', body));
    await write(path.join(claude, 'plugins/installed_plugins.json'), JSON.stringify({ version: 2, plugins: {
      'review-pack@team-market': [{ scope: 'user', installPath: path.join(cache, version), version }] } }));
  };
  await write(path.join(claude, 'settings.json'), JSON.stringify({ enabledPlugins: { 'review-pack@team-market': true } }));
  await install('1.0.0', 'First.');
  const before = await listSkillLibrary();
  await install('2.0.0', 'Updated.');
  const after = await listSkillLibrary();
  expect(after.skills.map(skill => skill.id)).toEqual(before.skills.map(skill => skill.id));
  expect((await readLibrarySkill(before.skills[0]!.id, {}, after)).text).toBe(contents('Audit', 'Updated.'));
});

it('lists only the signed-in Claude account\'s synced Skills and stays quiet about links into ~/.agents/skills', async () => {
  vi.stubEnv('CLAUDE_CONFIG_DIR', '');
  const home = path.join(root, 'home'), claude = path.join(home, '.claude');
  const organization = '11111111-2222-3333-4444-555555555555', account = '66666666-7777-8888-9999-000000000000';
  await write(path.join(home, '.claude.json'), JSON.stringify({ oauthAccount: { organizationUuid: organization, accountUuid: account, emailAddress: 'x@example.invalid' } }));
  await write(path.join(claude, `skills/synced/${organization}_${account}/pdf/SKILL.md`), contents('Pdf'));
  await write(path.join(claude, 'skills/synced/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee_ffffffff-0000-1111-2222-333333333333/pdf/SKILL.md'), contents('OldAccountPdf'));
  await write(path.join(home, '.agents/skills/shared/SKILL.md'), contents('Shared'));
  await fs.symlink(path.join(home, '.agents/skills/shared'), path.join(claude, 'skills', 'shared'), process.platform === 'win32' ? 'junction' : 'dir');
  const library = await listSkillLibrary();
  expect(library.skills.map(skill => `${skill.name}:${skill.source}`).sort()).toEqual(['Pdf:claude-home', 'Shared:user-agents']);
  expect(library.errors).toEqual([]);
});

it('shares the bounded Skills index across sources and writes each folder once', () => {
  // External Skill sources take turns in the bounded index so one source cannot crowd out another.
  const skill = (source: LibrarySkill['source'], folder: string, name: string, implicit = true): LibrarySkill => ({
    id: `${name}--${source}`, name, description: `${name} does one careful thing well, with checks before and after every single step it takes.`,
    path: `${folder}/${name}/SKILL.md`, scope: source === 'managed' ? 'managed' : 'user', source, managed: source === 'managed', allowImplicitInvocation: implicit });
  const plugin = '/user-skills/claude/plugins/cache/claude-plugins-official/superpowers/6.4.1/skills';
  const synced = '/user-skills/claude/skills/synced/26cc62c5-fb37-4985-a89b-dfd98481eecc_94f9fd01-b3be-4e08-804b-418e3fd927f7';
  const skills = [
    skill('managed', '/skills', 'clear-writing'),
    ...Array.from({ length: 21 }, (_, index) => skill('user-agents', '/user-skills/agents/skills', `agents-${index}`)),
    ...Array.from({ length: 5 }, (_, index) => skill('programming-with-anything-home', '/user-skills/programming-with-anything/skills', `programming-with-anything-${index}`)),
    ...Array.from({ length: 40 }, (_, index) => skill('claude-plugin', plugin, `plugin-${index}`)),
    ...Array.from({ length: 26 }, (_, index) => skill('claude-home', synced, `synced-${index}`)),
    skill('claude-plugin', plugin, 'hidden-helper', false)
  ];
  const text = skillLibraryInstructions({ skills, errors: [], roots: [], includeInstructions: true });
  const listed = skills.filter(entry => text.includes(`/${entry.id}`));
  expect(text.length).toBeLessThanOrEqual(2000 * 4 + 400);
  expect(listed.length).toBeGreaterThanOrEqual(45);
  for (const source of ['managed', 'user-agents', 'programming-with-anything-home', 'claude-plugin', 'claude-home'] as const)
    expect(listed.some(entry => entry.source === source), source).toBe(true);
  expect(text).not.toContain('hidden-helper');
  // Long shared folders appear once, as a heading the rows complete.
  expect(text.split(plugin).length - 1).toBe(1);
  expect(text.split(synced).length - 1).toBe(1);
  expect(text).toContain(`${skills.length - 1 - listed.length} more Skills are installed`);
  expect(text).toMatch(/pick (?:any of )?them with \//);
});

import { readRendererMarkup } from '../scripts/read-renderer-markup.cjs';
/** The desktop window's layout contract. The window has a preferred size and a fixed set of controls, so a control going missing at that size or after a supported resize is a layout failure rather than a styling opinion. On the installed build the session card's header held the title, a three-way view switcher and three buttons in one flex row, and at the window's own default width "Compact & resume" — the primary action of the whole app — was pushed entirely off the right edge. Not clipped: absent. jsdom does no layout, so this cannot measure pixels. What it can do is hold the structural rules that made the overflow possible in the first place: the actions cluster must not be allowed to shrink, the title must be the thing that yields, navigation must not compete with actions for the same row, and nothing anywhere may scroll sideways. */

import { promises as fs } from 'node:fs';
import path from 'node:path';
import { JSDOM } from 'jsdom';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { collectSettings } from '../frontend/features/settings/search/indexer.js';
import { searchSettings } from '../frontend/features/settings/search/ranking.js';
import { sessionWorkingAt } from '../contracts/sessions/activity-state.js';
import { CHAT_ACTIVE_MS, type SessionSummary } from '../contracts/session.js';
import { readRendererStyleSource } from '../scripts/read-renderer-style-source.cjs';
import { bindTopbarSocialLinks } from '../frontend/features/workspace/social-links.js';

let document: Document;
let css = '';
let chatSource = '';
let chatSettingsSource = '';
let chatSettingsPatchSource = '';
let chatGoalSettingsViewSource = '';
let chatGoalSettingsEventsSource = '';
let chatGoalModelPickerSource = '';
let chatSessionRowSource = '';
let chatSessionActionsSource = '';
let chatSessionListSource = '';
let menuSource = '';
let browserPreferencesSource = '';
let mainSource = '';
let socialLinksSource = '';

beforeAll(async () => {
  browserPreferencesSource = await fs.readFile(path.join(process.cwd(), './frontend', 'features', 'settings', 'browser-preferences.ts'), 'utf8');
  const [html, workspaceStyles, chat, chatSettings, chatSettingsPatch, chatGoalSettingsView, chatGoalSettingsEvents, chatGoalModelPicker, chatSessionRow, chatSessionActions, chatSessionList, main, socialLinks] = await Promise.all([
    readRendererMarkup(process.cwd()),
    readRendererStyleSource(process.cwd(), 'programming-with-anything.css'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-settings.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-settings-patch.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-goal-settings-view.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-goal-settings-events.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-goal-model-picker.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-session-row.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-session-actions.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-session-list.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'main.ts'), 'utf8'),
    fs.readFile(path.join(process.cwd(), './frontend', 'features', 'workspace', 'social-links.ts'), 'utf8')
  ]);
  document = new JSDOM(html).window.document;
  css = readRendererStyleSource(process.cwd()) + '\n' + readRendererStyleSource(process.cwd(), 'settings.css') + '\n' + workspaceStyles;
  chatSource = chat;
  chatSettingsSource = chatSettings;
  chatSettingsPatchSource = chatSettingsPatch;
  chatGoalSettingsViewSource = chatGoalSettingsView;
  chatGoalSettingsEventsSource = chatGoalSettingsEvents;
  chatGoalModelPickerSource = chatGoalModelPicker;
  chatSessionRowSource = chatSessionRow;
  chatSessionActionsSource = chatSessionActions;
  chatSessionListSource = chatSessionList;
  mainSource = main;
  socialLinksSource = socialLinks;
  menuSource = await fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'row-menu.ts'), 'utf8');
});

it('finds settings on every settings page by name, description and section, never a row its page hides', () => {
  const entries = collectSettings(document);
  expect(new Set(entries.map(entry => entry.tab))).toEqual(new Set(['home', 'general', 'usage', 'setup', 'settings', 'appearance']));
  const [recovery] = searchSettings(entries, '  AUTOMATICALLY RECOVER  ', 'en');
  expect([recovery!.title, recovery!.page, recovery!.section, recovery!.tab]).toEqual(['Automatically recover unfinished answers', 'Agents & automation', 'Continuation sources', 'settings']);
  expect(recovery!.target.contains(document.getElementById('autoContinue'))).toBe(true);
  expect(searchSettings(entries, 'session finish', 'en')).toEqual([]);
  // Names come before descriptions; words match in any order, across a name and its section.
  expect(searchSettings(entries, 'privacy', 'en').map(entry => entry.title).slice(0, 3)).toEqual(['Privacy', 'Privacy screenshots', 'Privacy policy']);
  expect(searchSettings(entries, 'apache license', 'en')[0]?.title).toBe('Apache License 2.0');
  expect(searchSettings(entries, 'terms of use', 'en')[0]?.title).toBe('Terms of use');
  expect(searchSettings(entries, 'legal', 'en')[0]?.title).toBe('Legal');
  expect(searchSettings(entries, 'typography font', 'en').map(entry => entry.title)).toEqual(['Font']);
  // A Setup step is found by its name, although only the open step shows.
  expect(searchSettings(entries, 'folder', 'en').some(entry => entry.target.dataset.railStep === 'folder')).toBe(true);
  // Conditional rows hidden on their page are not offered.
  const conditional = document.getElementById('goalModels')!;
  expect(conditional.hidden).toBe(true);
  expect(entries.some(entry => conditional.contains(entry.target))).toBe(false);
  expect(searchSettings(entries, 'no-such-setting-123', 'en')).toEqual([]);
  expect(searchSettings(entries, '   ', 'en')).toEqual([]);
  // Language lives on the sidebar gear panel, not as a settings-page row.
  expect(searchSettings(entries, 'language', 'en').some(entry => entry.title === 'Language')).toBe(false);
});

it('titles every settings page the same way, Activity included', () => {
  for (const panel of ['home', 'general', 'usage', 'appearance', 'activity']) {
    const head = document.querySelector(`[data-panel="${panel}"] .settings-page-head`);
    expect(head?.querySelector('h1')?.textContent?.trim(), panel).toBeTruthy();
    expect(head?.querySelector('p')?.textContent?.trim(), panel).toBeTruthy();
  }
  const activity = document.querySelector('[data-panel="activity"]')!;
  expect(activity.querySelector('.settings-page-head h1')!.textContent!.trim()).toBe('Activity');
  // The log card's own label is for screen readers only, so the title is not shown twice.
  expect(activity.querySelector('.card > h2 > .sr-only')?.textContent).toBe('Activity');
  expect(activity.querySelector('#fullFeed')?.closest('.activity-content')).not.toBeNull();
});

it('keeps page titles and supporting text compact at the default scale', () => {
  expect(css).toMatch(/\.settings-page-head h1\s*\{[^}]*font-size:\s*calc\(20px \* var\(--text-scale, 1\)\)/);
  expect(css).toMatch(/\.settings-page-head p\s*\{[^}]*font-size:\s*calc\(12\.5px \* var\(--text-scale, 1\)\)/);
});

it('centers the colored GitHub and Telegram links in the title bar beside each other', async () => {
  const links = [...document.querySelectorAll<HTMLButtonElement>('.app-topbar-social-links button')];
  expect(links.map(button => [button.getAttribute('aria-label'), button.type, button.dataset.url])).toEqual([
    ['GitHub', 'button', 'https://github.com/Marco260104/programming-with-anything'],
    ['Telegram', 'button', 'https://t.me/neura_flok']
  ]);
  expect(links.every(button => button.tagName === 'BUTTON')).toBe(true);
  expect(mainSource).toContain('void run(api.openLink(url, { external: true }));');
  expect(links.every(link => link.closest('.app-topbar'))).toBe(true);
  expect(links.every(link => link.querySelector('img[alt=""]'))).toBe(true);
  expect(links[0]?.querySelector('img')?.getAttribute('src')).toBe('./assets/brand/github.svg');
  expect(links[1]?.querySelector('img')?.getAttribute('src')).toBe('./assets/brand/telegram.svg');
  expect(document.querySelector('.app-topbar-leading')?.contains(document.getElementById('sidebarToggle'))).toBe(true);
  expect(document.querySelector('.app-topbar-leading')?.contains(document.getElementById('viewMenu'))).toBe(true);
  expect(document.querySelector('.app-topbar-trailing')?.contains(document.querySelector('.app-topbar-social-links'))).toBe(false);
  expect(document.querySelector('.app-topbar-social-links')?.nextElementSibling?.classList.contains('app-topbar-trailing')).toBe(true);
  expect(document.querySelector('.donation-panel .donation-social-links')).toBeNull();
  expect(rule('.app-topbar-social-links')).toContain('grid-column: 2');
  expect(rule('.app-topbar-social-links')).toContain('grid-row: 1');
  expect(rule('.app-topbar-social-links')).toContain('justify-self: center');
  expect(rule('.app-topbar-social-links')).toContain('align-self: center');
  expect(rule('.app-topbar-social-links')).toContain('z-index: 2');
  expect(rule('.app-topbar-social-links')).toContain('pointer-events: auto');
  expect(rule('.app-topbar-social-links')).toContain('flex-direction: row');
  expect(rule('.app-topbar-social-links')).toContain('gap: 8px');
  expect(rule('.app-topbar-social-links')).not.toContain('border:');
  expect(rule('.app-topbar-social-link')).toContain('border: 0');
  expect(rule('.app-topbar-social-link')).toContain('border-radius: 0');
  expect(rule('.app-topbar-social-link')).toContain('background: transparent');
  expect(rule('.app-topbar-social-link')).toContain('cursor: pointer');
  expect(rule('.app-topbar-social-link')).toContain('-webkit-app-region: no-drag');
  expect(rule('.app-topbar-social-link')).toContain('flex: 0 0 36px');
  expect(rule('.app-topbar-social-link')).toContain('width: 36px');
  expect(rule('.app-topbar-social-link')).toContain('min-width: 36px');
  expect(rule('.app-topbar-social-link')).toContain('height: 36px');
  expect(css).toContain('.app-topbar-social-link { flex-basis: 32px; width: 32px; min-width: 32px; height: 32px; }');
  expect(rule('.app-topbar-social-link')).not.toContain('box-shadow');
  expect(css).toContain('.app-topbar-social-link:hover { transform: scale(1.08); }');
  expect(css).toContain('.app-topbar-social-link-github:hover img');
  expect(css).toContain('.app-topbar-social-link-telegram:hover img');
  expect(rule('.app-topbar-social-link img')).toContain('width: 16px');
  expect(rule('.app-topbar-social-link img')).toContain('pointer-events: none');
  expect(rule('.app-topbar-social-link img')).toContain('-webkit-app-region: no-drag');
  expect(rule('.app-topbar-social-link-github img')).toContain('filter: brightness(0) invert(1)');
  expect(rule('.app-topbar-social-link-telegram img')).toContain('width: 18px');
  expect(rule('.app-topbar-social-links')).toContain('display: flex');
  expect(rule('.app-topbar-trailing')).toContain('justify-content: flex-end');
  expect(css).toContain('.app-topbar-trailing > .header-dock-controls');
  expect(css).not.toContain('.app-topbar > .header-dock-controls');
  expect(mainSource).toContain('bindTopbarSocialLinks(document');
  expect(mainSource).toContain('api.openLink(url, { external: true })');
  expect(socialLinksSource).toContain("querySelectorAll<HTMLButtonElement>('.app-topbar-social-link')");
  expect(socialLinksSource).toContain('event.stopPropagation();');
  expect(socialLinksSource).toContain('openExternal(url);');
  const [github, telegram, dockController] = await Promise.all([
    fs.readFile(path.join(process.cwd(), 'frontend/public/assets/brand/github.svg'), 'utf8'),
    fs.readFile(path.join(process.cwd(), 'frontend/public/assets/brand/telegram.svg'), 'utf8'),
    fs.readFile(path.join(process.cwd(), 'frontend/features/workspace/docks/controller.ts'), 'utf8')
  ]);
  expect(github).toContain('fill="#181717"');
  expect(telegram).toContain('fill="#26A5E4"');
  expect(dockController).toContain("topbar.querySelector<HTMLElement>('.app-topbar-trailing')!.append(controls)");
});

it('opens a topbar community button externally when its icon is clicked', () => {
  const root = document.createElement('nav');
  root.innerHTML = '<button class="app-topbar-social-link" type="button" data-url="https://google.com"><img alt="" src="icon.svg"></button>';
  const openExternal = vi.fn();
  bindTopbarSocialLinks(root, openExternal);
  const click = new (document.defaultView!.MouseEvent)('click', { bubbles: true, cancelable: true });
  root.querySelector('img')!.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  expect(openExternal).toHaveBeenCalledWith('https://google.com');
});

it('limits the existing tool-detail preference to handoff briefs', () => {
  const toggle = document.getElementById('goalIncludeToolCalls') as HTMLInputElement;
  expect(toggle.type).toBe('checkbox');
  expect(toggle.checked).toBe(false);
  expect(toggle.closest('label')?.textContent).toContain('Include tool details in handoffs');
  expect(toggle.closest('label')?.textContent).toContain('Compact & Resume briefs keep tool calls and their results');
  expect(toggle.closest('label')?.textContent).toContain("Goal and Loop always read only your messages and the assistant's updates and answers");
  expect(chatSettingsPatchSource).toContain("includeToolCalls: $<HTMLInputElement>('goalIncludeToolCalls').checked");
  expect(chatGoalSettingsViewSource).toMatch(/applyChatChecked\(\s*\$<HTMLInputElement>\('goalIncludeToolCalls'\)/);
});

it('keeps message controls together and project tools in the composer footer', () => {
  const left = document.querySelector<HTMLElement>('#composer .composer-primary-controls')!;
  expect([...left.children].slice(0, 2).map((node) => node.id)).toEqual([
    'attachmentMenu', 'composerAccess'
  ]);
  const tools = document.querySelector('#composer .composer-workspace-tools')!;
  expect(document.getElementById('composerProjectPill')!.parentElement).toBe(tools);
  expect(document.getElementById('composerFiles')!.parentElement).toBe(tools);
  expect(document.getElementById('toggleTerminal')!.parentElement).toBe(tools);
  expect(tools.querySelector('[data-workspace-page="skills"]')).not.toBeNull();
  const context = document.getElementById('contextMeter')!;
  const model = document.getElementById('composerModelControls')!;
  expect(context.nextElementSibling).toBe(model);
  expect(document.getElementById('chatModelPicker')!.parentElement).toBe(model);
  expect(model.nextElementSibling?.classList.contains('send-control')).toBe(true);
  expect(model.querySelector('#chatModelPicker')).not.toBeNull();
  expect(document.getElementById('compactSession')!.closest('[role=dialog]')?.id).toBe('contextMeterInfo');
  expect(document.getElementById('cancelCompaction')!.closest('[role=dialog]')?.id).toBe('contextMeterInfo');
  expect(document.getElementById('contextMeterInfo')!.parentElement).toBe(context);
});

it('keeps composer actions on one row by compacting labels instead of stacking at narrow widths', () => {
  expect(css).not.toContain('@media (max-width: 1000px)');
  expect(css).toContain('container: chat-session / inline-size');
  expect(css).toContain('.composer .composer-primary-controls { grid-column: 1; grid-row: 2; gap: 6px; }');
  expect(css).toContain('.composer-model-controls { grid-column: 3; grid-row: 2;');
  expect(css).toContain('.composer .send-control { grid-column: 4; grid-row: 2; }');
  expect(css).toMatch(/@container chat-session \(max-width: 520px\)[\s\S]*?\.composer \{[^}]*grid-template-columns: minmax\(0, 1fr\) auto minmax\(0, 84px\) 36px;/);
  expect(css).toMatch(/@container chat-session \(max-width: 520px\)[\s\S]*?#composerModeLabel,[\s\S]*?#contextMeterCompact \{ display: none; \}/);
  expect(css).toContain('.composer-model-controls #chatModelPicker { width: 84px; flex: none; }');
  expect(css).not.toContain('#modelMenu');
});

it('places the accessible project-and-chat refresh action in the workspace header', () => {
  const refresh = document.getElementById('workspaceRefresh')!;
  expect(refresh.getAttribute('aria-label')).toBe('Refresh projects and chats');
  expect(refresh.closest('#chatsSection')).toBeNull();
  expect(refresh.closest('.sidebar-brand-actions')).not.toBeNull();
  expect(refresh.children).toHaveLength(1);
  expect(refresh.firstElementChild?.matches('i.ico.ph.ph-arrow-clockwise[aria-hidden="true"]')).toBe(true);
  expect(refresh.textContent?.trim()).toBe('');
});

it('uses the fork back-to-chat control and separates the Usage cost sections', async () => {
  const back = document.getElementById('backToChat')!;
  expect(back.querySelector('.ph-arrow-left')).not.toBeNull();
  expect(back.querySelector('span')?.textContent).toBe('Back to chat');
  const costCaption = document.getElementById('usageCost')!;
  expect(costCaption.closest('.settings-section-head')?.querySelector('h2')?.textContent).toBe('Cost estimate per day');
  expect(document.querySelectorAll('#usageCost')).toHaveLength(1);
  expect(css).toContain('.usage-sections { display: grid; gap: 24px; }');
  expect(css).toContain('.usage-section > .settings-section-head { min-height: 0; }');
  const usage = await fs.readFile(path.join(process.cwd(), './frontend', 'features', 'settings', 'usage', 'cost-view.ts'), 'utf8');
  expect(usage).toContain("el('section', 'usage-days-model')");
  expect(usage).toContain("el('section', 'usage-days-daily')");
  expect(css).toMatch(/\.usage-days-model\s*\{[^}]*padding: 0 18px 18px;/);
  expect(css).toMatch(/\.usage-days-daily\s*\{[^}]*border-top: 1px solid var\(--line\);/);
});

it('uses the robot for Sub-agents in Workspace as well as settings navigation', async () => {
  const permissions = await fs.readFile(path.join(process.cwd(), 'frontend/features/settings/permissions.ts'), 'utf8');
  expect(permissions).toContain("groupShell('agents', 'Sub-agents', 'i-agents', enabled)");
  expect(document.querySelector('#tabs [data-tab="settings"] .ph-robot')).not.toBeNull();
});

it('keeps the fork settings spacing for empty folders and flat Setup connectors', () => {
  expect(css).toMatch(/#rootsEmpty\s*\{[^}]*padding: 10px 14px;[^}]*line-height: 1\.5;/);
  expect(css).toMatch(/\.connectors\s*\{[^}]*gap: 0;[^}]*margin-top: 16px;/);
  expect(css).toMatch(/\.connector\s*\{\s*border-top: 1px solid var\(--line\);\s*padding: 16px 0;/);
  expect(css).toContain('.connector:first-child { border-top: 0; }');
});

it('does not let the old Workspace scroll override disable rounded surface clipping', () => {
  expect(css).not.toMatch(/\[data-panel='home'\] \.scroll\s*\{[^}]*overflow:\s*visible/);
});

it('keeps dock tabs and Files actions on one horizontally scrollable row without visible scrollbars', () => {
  expect(css).toMatch(/\.work-dock-tabs\s*\{[^}]*overflow-x:\s*auto;[^}]*scrollbar-width:\s*none;/);
  expect(css).toMatch(/\.work-dock-tabs::-webkit-scrollbar\s*\{\s*display:\s*none;/);
  expect(css).toMatch(/\.file-panel-toolbar-actions\s*\{[^}]*flex-wrap:\s*nowrap;[^}]*overflow-x:\s*auto;[^}]*scrollbar-width:\s*none;/);
  expect(css).toMatch(/\.file-panel-toolbar-actions::-webkit-scrollbar\s*\{\s*display:\s*none;/);
  expect(css).toMatch(/\.file-panel-toolbar > \.file-panel-refresh\s*\{\s*flex:\s*0 0 28px;/);
  expect(css).toMatch(/\.review-panel \.file-changes-header-content\s*\{[^}]*overflow-x:\s*auto;[^}]*scrollbar-width:\s*none;/);
  expect(css).toMatch(/\.review-panel \.file-changes-header-content::-webkit-scrollbar\s*\{\s*display:\s*none;/);
  expect(css).toMatch(/\.work-dock-tab:is\(\.is-selected, :hover, :focus-within\)\s*\{\s*background:\s*var\(--hover\);/);
  expect(css).toMatch(/\.work-dock-bar \.work-dock-tab > \.btn:hover:not\(:disabled\)\s*\{\s*background:\s*transparent;/);
  expect(css).toMatch(/\.work-dock-tab > \.btn:focus-visible\s*\{\s*outline:/);
});

it('keeps unified docks out of Settings without clearing their chat state', () => {
  expect(css).toContain(".app[data-screen='settings'] .work-dock { display: none; }");
  expect(css).toContain(".app[data-screen='settings'] [data-panel='chat'].has-work-dock { grid-template-columns: minmax(0, 1fr); }");
  expect(css).toContain(".app[data-screen='settings'] .work-panel-resize { display: none; }");
  expect(css).toContain(".app[data-screen='chat'] .work-dock[hidden].is-closing { display: flex !important; }");
});

it('does not expose a periodic Astra continuation outside session_finish', () => {
  expect(document.getElementById('goalImpulseMinutes')).toBeNull();
  expect(chatSource).not.toContain("number('goalImpulseMinutes'");
});

/** The declarations of one selector, whitespace-normalised. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`(?:^|\\n)${escaped}\\s*\\{([^}]*)\\}`).exec(css);
  return match ? match[1]!.replace(/\s+/g, ' ').trim() : '';
}

describe('the session card header', () => {
  it('indents rendered project tasks once and gives worker children their additional depth', () => {
    expect(rule('.project-group > .sess, .project-group > .worker-group')).toContain('margin-inline-start: 24px');
    expect(rule('.worker-group')).toContain('padding-left: 16px');
    expect(css).not.toContain('.project-group .session-row');
  });
  /** Provider connection belongs in Settings and the composer model picker; the persistent green capsule adds no action to the workspace. */
  it('hides the app-bar connection indicator while retaining provider connection actions', () => {
    const header = document.querySelector('#chatTitle')!.closest('header')!;
    const connection = document.getElementById('sidebarConnection')!;
    const appBar = connection.closest('.app-topbar')!;
    expect(header.contains(connection)).toBe(false);
    expect(appBar).not.toBeNull();
    expect(rule('.app-topbar-connection')).toContain('display: none');
    expect(document.querySelector('[data-open-provider="deepseek"]')).not.toBeNull();
    expect(document.getElementById('workspaceSettings')!.closest('#sidebar')).not.toBeNull();
    expect(document.querySelector('.app-rail')).toBeNull();
    expect(document.getElementById('quickSettingsDialog')).not.toBeNull();
    expect(document.getElementById('connectionPopover')!.closest('.connection-anchor')).not.toBeNull();
    expect(rule('.connection-popover')).toContain('position: fixed');
    expect(rule('.connection-popover')).toContain('max-height: min(580px, calc(100vh - 70px))');
    expect(rule('.connection-popover::-webkit-scrollbar-track')).toContain('margin-block: 10px');
    expect(rule('#workspaceSettings')).toContain('height: 36px');
    expect(document.getElementById('headerConnect')).toBeNull();
    expect(document.getElementById('connectionPopover')!.querySelector('details')).toBeNull();
    expect(document.getElementById('connectionAdvanced')).toBeNull();
    expect(document.getElementById('connectionPopoverVerified')).toBeNull();
    expect(document.getElementById('sessionControls')!.closest('#composerSettings')).not.toBeNull();
    expect(header.querySelector('.session-controls')).toBeNull();
  });

  /** Settings is not a view of the session the way the timeline and the compaction are; it is app configuration reached from the session. It belongs on the gear. */
  it('reaches settings from the gear rather than from the view switcher', () => {
    const views = [...document.getElementById('chatView')!.querySelectorAll('[data-view]')].map(
      (button) => (button as HTMLElement).dataset.view
    );
    expect(views).toEqual(['timeline', 'compact']);
    // The view itself still exists — only its entry point moved.
    expect(document.querySelector('#chatBody > .view[data-view="settings"]')).not.toBeNull();
  });

  /** The switcher is navigation, not an action. Sharing the row with three buttons is what made the row wider than the window; giving it its own is what makes the fit provable rather than a matter of how long the session title happens to be. */
  it('keeps legacy view navigation hidden outside the header', () => {
    const header = document.querySelector('#chatTitle')!.closest('header')!;
    const view = document.getElementById('chatView')!;
    expect(header.contains(view)).toBe(false);
    expect(view.hidden).toBe(true);
  });

  it('lets the title shrink and never the actions', () => {
    expect(rule('.acts')).toContain('flex: none');
    const title = rule('#chatTitle');
    expect(title).toContain('min-width: 0');
    expect(title).toContain('text-overflow: ellipsis');
    // The title is the first child of the header, which is what that selector relies on.
    expect(document.querySelector('#chatTitle')!.closest('header')!.firstElementChild!.id).toBe('chatTitle');
  });

  it('has a place to say what is happening without opening the Activity log', () => {
    const note = document.getElementById('chatState')!;
    expect(note.closest('.subhead')).not.toBeNull();
    expect(rule('.subhead-note')).toContain('text-overflow: ellipsis');
  });
});

/** The session list is the one surface where rows are near-identical by construction: a resume and its workers are all opened within a minute of each other. Which run a row belongs to, and whether its tab ever opened, are carried by chips — so the chips are the part that must survive a narrow row, and the counts are the part that yields. */
describe('a session row', () => {
  it('keeps status visible and lets the title truncate', () => {
    expect(rule('.sess-top')).toContain('display: flex');
    expect(rule('.session-status')).toContain('flex: none');
    const bits = rule('.sess-top b');
    expect(bits).toContain('min-width: 0');
    expect(bits).toContain('text-overflow: ellipsis');
  });

  it('never borrows live worker status from a different run that reused worker-1/worker-2', () => {
    // Worker ids are slot names and repeat every run. The conversation is the durable chat identity, so both have to match before an old recorded session can show the current swarm's `active` / `finished` badge. This pins the screenshot regression where several old worker-2 rows all suddenly said `active` when one new worker-2 was active.
    expect(chatSessionRowSource).toMatch(/entry\.id === origin\.agentId[\s\S]{0,220}entry\.conversationId === summary\.conversationId/);
  });

  it('does not call an idle prime active merely because it still owns the run', () => {
    expect(chatSessionRowSource).toMatch(/else if \(agent && agent\.role !== 'prime'\)/);
    // Idle means idle: generic recording traffic cannot renew the exact tool clock.
    const summary = { startedAt: 100, lastToolCallAt: 200, lastAssistantFinalAt: 300,
      lastTurnEndAt: 300, updatedAt: 400, activeTurnId: 'old-open-turn', agents: ['prime'],
      endedAt: null, origin: null } as SessionSummary;
    expect(sessionWorkingAt(summary, 400)).toBe(false);
    expect(sessionWorkingAt({ ...summary, lastToolCallAt: 350 }, 400)).toBe(true);
  });

  /** A page that lost its answer stream has no open turn while the model behind it goes on calling tools for minutes. Keying the badge on the open turn alone showed that chat - the one a user most wants to see is still going - as idle. */
  it('uses session start and exact calls rather than reload-generated turn boundaries for visible activity', () => {
    const summary = { startedAt: 100, lastToolCallAt: null, endedAt: null, origin: null,
      activeTurnId: 'reload-turn', updatedAt: 100 + CHAT_ACTIVE_MS } as SessionSummary;
    expect(sessionWorkingAt(summary, 101)).toBe(true);
    expect(sessionWorkingAt(summary, 101 + CHAT_ACTIVE_MS)).toBe(false);
    expect(sessionWorkingAt({ ...summary, activityExpiresAt: 100 + 10 * 60_000 }, 101 + CHAT_ACTIVE_MS)).toBe(true);
    expect(sessionWorkingAt({ ...summary, activityExpiresAt: null }, 101)).toBe(false);
    expect(chatSessionRowSource).toMatch(/else if \(!agent && workerReportedFinish\(summary\)\)\s*badges\.push\(AGENT_BADGE\.sleeping\)/);
    expect(chatSessionRowSource).toMatch(/else if \(!runtime\.suppressWarmupActivity\(summary\) && runtime\.sessionWorking\(summary\)\) badges\.push\(AGENT_BADGE\.active\)/);
    expect(chatSessionListSource).toMatch(/scheduleToolActivityExpiry/);
  });

  it('lets a worker finish report override its still-recent finish tool call', () => {
    expect(chatSessionRowSource).toMatch(/\['sleeping', 'finished', 'failed'\]\.includes\(agent\.state\)/);
    expect(chatSessionRowSource).toMatch(/if \(workerStopped\) badges\.push\(AGENT_BADGE\[agent\.state\]\)/);
  });
});

describe('the session-row chat actions', () => {
  it('keeps current-chat pressure in the conversation detail', async () => {
    const chatDetail = await fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-detail-renderer.ts'), 'utf8');
    expect(chatDetail).toContain('compactNumber(summary.contextTokens)');
    expect(chatDetail).toContain('rough current-chat context tokens');
  });

  it('reserves the row menu button\'s hit target instead of laying the timestamp underneath it', () => {
    expect(rule('.row-menu-button')).not.toContain('position: absolute');
    expect(rule('.sess-actions')).toContain('flex: none');
  });

  it('opens and blocks only recorded conversations, and never selects or deletes the adjacent row', () => {
    // Open and Block are offered only on the branch of a row that has a conversation.
    expect(chatSessionRowSource).toMatch(/if \(summary\.conversationId === null\) \{[\s\S]*?\} else \{[\s\S]*?const provider = providerForConversationId\(summary\.conversationId\);\s*if \(provider\)\s*items\.push\(\{[\s\S]*?api\.openSessionChat\(summary\.id\)/);
    expect(chatSessionRowSource).toMatch(/if \(summary\.conversationId === null\) \{[\s\S]*?\} else \{[\s\S]*?runtime\.toggleSessionBlock\(summary\.id/);
    // The row's button does not select it, and the menu's items live outside the row, in the document body, so choosing one can neither select nor delete the row under the pointer.
    expect(chatSessionRowSource).toMatch(/more\.addEventListener\('click', \(event\) => \{\s*event\.stopPropagation\(\)/);
    expect(menuSource).toContain('document.body.append(menu)');
  });

  it('keeps a block visible without hovering, because it is state and not just an action', () => {
    expect(rule('.session-status.is-failed')).toContain('background: var(--red)');
    expect(chatSessionRowSource).toContain("ui(indicator, 'aria-label', () => t(status.text))");
  });

  it('uses the configured accent for working and unseen response state', () => {
    expect(rule('.session-status.is-active, .session-status.is-working')).toContain('border-top-color: var(--accent)');
    expect(rule('.session-status.is-unseen')).toContain('background: var(--accent)');
  });

  /** The Unattributed row is the one row with no chat to block, and it was the one row with no way to stop what it was showing. The switch that governs it is app-wide by necessity — the whole point of the row is that the app cannot say which chat these calls came from — so the button presses the settings checkbox rather than writing a second copy of that state. */
  it('blocks the Unattributed row through the one switch that can answer for it', () => {
    expect(chatSessionRowSource).toMatch(
      /if \(summary\.conversationId === null\)[\s\S]{0,2200}runtime\.toggleUnattributedBlock\(!blocked\)/
    );
    // In strict mode the row offers no Allow the kernel would ignore: only Remove.
    expect(chatSessionRowSource).toMatch(
      /strictChatAllowlist !== true\) \{[\s\S]{0,1200}runtime\.toggleUnattributedBlock\(!blocked\)[\s\S]{0,120}\n\s*\} else \{/
    );
    expect(chatSessionActionsSource).toMatch(
      /async function toggleUnattributedBlock[\s\S]{0,400}\$<HTMLInputElement>\('allowUnattributedCalls'\)\.checked = !blocked/
    );
    expect(chatSessionRowSource).toMatch(/unattributedBlocked\(\)[\s\S]{0,200}allowUnattributedCalls === false/);
    // Same word and same tone as a blocked chat: one state, read the same way down the list.
    expect(chatSessionRowSource).toMatch(/unattributedBlocked\(\)[\s\S]{0,120}text: 'blocked', tone: 'is-failed'/);
    // And the row says what it is, on its own line, because no other row needs explaining.
    expect(rule('.session-diagnostics > summary')).toContain('cursor: pointer');
  });
});

describe('the live worker list', () => {
  it('shows the exact broker id instead of a generic worker role chip', async () => {
    const swarmView = await fs.readFile(path.join(process.cwd(), './frontend', 'features', 'agents', 'swarm-view.ts'), 'utf8');
    expect(swarmView).toMatch(/if \(label !== agent\.id\) top\.append\(el\("span", "chip", agent\.id\)\)/);
    expect(swarmView).not.toContain('agent.role)');
  });
});

/** Every card in this app is a grid with an explicit row for each of its children. The Sessions card has three children; the session card has four, because it also carries a navigation row. They shared one three-track template, so on the session card the tracks landed on the wrong children: `.subhead` took the flexible `1fr` track and floated the view switcher into the vertical middle of an empty card, while `.scroll` fell into an implicit `auto` row sized to its whole content and painted the timeline over the header. jsdom does no layout, so this counts tracks against children instead of pixels. That is the invariant that was actually violated, and it is checkable. */
describe('the chat panel cards', () => {
  /** The track list a card's own rule declares, as an array. */
  function tracks(selector: string): string[] {
    const declarations = rule(selector);
    const match = /grid-template-rows:([^;]*)/.exec(declarations);
    expect(match, `${selector} declares no grid-template-rows`).not.toBeNull();
    // minmax(0, 1fr) is one track despite its comma.
    return match![1]!.trim().replace(/minmax\([^)]*\)/g, 'minmax').split(/\s+/);
  }

  it('keeps conversations in the persistent sidebar outside the chat canvas', () => {
    const list = document.getElementById('sessionList')!;
    expect(list.closest('.sidebar')).not.toBeNull();
    expect(list.closest('[data-panel]')).toBeNull();
  });

  it('gives the session card one row per child, including its navigation row', () => {
    const card = document.getElementById('chatBody')!.closest('.card')!;
    // The chat's header, subhead, scrolling conversation, shared process/plan/queue dock, composer and footer.
    const layoutChildren = [...card.children].filter(child => child.id !== 'chatSettingsBtn');
    expect(layoutChildren.length).toBe(6);
    expect(layoutChildren[0]!.classList.contains('chat-head')).toBe(true);
    const dockBody = document.getElementById('composerDock')!.firstElementChild!;
    expect(dockBody.classList.contains('composer-dock-body')).toBe(true);
    expect(dockBody.firstElementChild?.id).toBe('backgroundExecStatus');
    expect(document.getElementById('backgroundExecStatus')!.nextElementSibling?.id).toBe('backgroundExecLiveStatus');
    expect((document.getElementById('backgroundExecLiveStatus') as HTMLElement).hidden).toBe(true);
    expect(document.getElementById('backgroundExecLiveStatus')!.nextElementSibling?.id).toBe('backgroundExecList');
    expect(document.getElementById('backgroundExecList')!.nextElementSibling?.id).toBe('agentPlan');
    expect(document.getElementById('inputQueue')!.closest('#chatBody')).not.toBeNull();
    expect(card.classList.contains('is-session')).toBe(true);
    expect(tracks("[data-panel='chat'] .card.is-session")).toHaveLength(layoutChildren.length);
  });

  it('keeps long queued task plans inside their own scroll area beneath persistent dock rows', () => {
    expect(rule('#finishQueue')).toContain('max-height: min(240px, 30vh)');
    expect(rule('#finishQueue')).toContain('overflow-y: auto');
    expect(rule('#finishQueue')).toContain('overscroll-behavior: contain');
    expect(rule('.background-exec-list')).toContain('max-height: min(220px, 30vh)');
    expect(rule('.background-exec-list')).toContain('overflow-y: auto');
    expect(document.getElementById('backgroundExecStatus')!.nextElementSibling?.id).toBe('backgroundExecLiveStatus');
    expect(document.getElementById('backgroundExecLiveStatus')!.nextElementSibling?.id).toBe('backgroundExecList');
    expect(document.getElementById('backgroundExecList')!.nextElementSibling?.id).toBe('agentPlan');
    expect(document.getElementById('finishQueue')!.previousElementSibling?.id).toBe('taskPlanPreview');
  });

  /** The flexible track must be the scrolling body and nothing else. When it landed on `.subhead`, an empty Compaction view pushed the switcher into the middle of the card. */
  it('gives the flexible track to the body, not to the navigation row', () => {
    const card = document.getElementById('chatBody')!.closest('.card')!;
    const bodyIndex = [...card.children].filter(child => child.id !== 'chatSettingsBtn').indexOf(document.getElementById('chatBody')!);
    expect(bodyIndex).toBeGreaterThan(-1);
    const list = tracks("[data-panel='chat'] .card.is-session");
    expect(list[bodyIndex]).toBe('minmax');
    expect(list.filter((track) => track === 'minmax')).toHaveLength(1);
  });
});

/** A recorded tool call is a `<details>`. A `<details>` whose `display` is changed stops stacking its summary above its body and lays the two out as siblings — which is how the arguments/result panel came to sit beside the row, pinned to the right edge of the card and clipped. A bare `.tool` rule for the permission checkboxes was matching it. */
describe('an expanded tool call', () => {
  it('opens underneath its row rather than beside it', () => {
    expect(rule('.tool')).toContain('display: block');
  });

  it('does not share a selector with the permission checkboxes', () => {
    // The permission row is a `<label class="tool">` laid out in two columns, a checkbox and its text. Scoping that to its container is what keeps the row's own `display` off the timeline's `<details class="tool">`, whichever layout the row uses.
    expect(css).toMatch(/\n\.tools \.tool \{[^}]*display: grid/);
    expect(rule('.tool')).toContain('display: block');
  });
});

/** Every recorded event kind has a row. `eventBody` ends in a `default` arm that renders the words "Unknown event", so a kind added to the recorder and not to the renderer does not fail a build or a type check — it ships, and shows the user grey placeholder rows in their own timeline. That is how `agent_message` came to be unrendered: it was added to the union, written by the recorder, and read by nothing in the renderer. Checked against the union in the shared types rather than a hand-kept list here, so the next kind is covered the moment it is declared. */
describe('the settings sheet', () => {
  /** Three rows, and each one is a label, a number, a unit and — where it has one — a switch, side by side. The sheet shipped broken once: `.num` sets the field's width, but the shared `input[type='number']` rule sets `width: 100%`, and a bare class loses that specificity tie. The field stretched across the whole row, squeezed the label to a couple of characters, and pushed the unit and the switch out of the window. */
  it('gives the number field a width the shared input rule cannot beat', () => {
    expect(rule('input.num')).toContain('width: 92px');
    expect(rule('.num')).toBe('');
    expect(css.indexOf('input.num {')).toBeGreaterThan(css.indexOf("input[type='number'],"));
  });

  /** The pane's column is capped, not content-sized. A grid with no explicit column gets an implicit `auto` track, and an `auto` track is floored by the widest child's min-content width — which for these rows is the whole of a `white-space: nowrap` hint. Measured in Electron at the window's own 1080px: the track came out 724px inside a 674px content box, so every row overhung by 50px and the card, which clips rather than scrolls sideways, simply ate the switches, the units and the end of "Select model". */
  it('caps the settings column instead of letting the widest row size it', () => {
    const pane = rule('.pane');
    expect(pane).toContain('display: grid');
    expect(pane).toContain('grid-template-columns: minmax(0, 1fr)');
  });

  /** A dropdown in a settings row is as wide as its longest option, not as wide as the row. `select` shares the `width: 100%` rule written for the stacked fields in `.field`, and inherited into a flex row that made a five-word menu a 708px control with "Reasoning" squeezed to nothing beside it. */
  it('keeps a settings row dropdown at its own width', () => {
    const select = rule('.setting select');
    expect(select).toContain('width: auto');
    expect(select).toContain('flex: 0 0 auto');
    // Same specificity trap as input.num: the shared rule has to come first to lose.
    expect(css.indexOf('\n.setting select {')).toBeGreaterThan(css.indexOf("input[type='number'],"));
  });

  /** The row's action never shrinks; its explanation is the thing that ellipsizes. */
  it('never shrinks the button in a settings row', () => {
    expect(rule('.setting .btn')).toContain('flex: 0 0 auto');
    expect(rule('.setting-text em')).toContain('white-space: normal');
  });

  it('is settings rows and nothing else to read', () => {
    const pane = document.querySelector('.view[data-view="settings"]')!;
    expect(pane.querySelectorAll('h3')).toHaveLength(0);
    // One explanation per row, one clause long.
    for (const row of pane.querySelectorAll('.setting')) {
      expect(row.querySelectorAll('.setting-text em')).toHaveLength(1);
    }
    // Prose is allowed only where a credential or a list needs to report its own state, and only inside that field. A hint loose among the switches is the wall of text this sheet was rebuilt to get rid of.
    for (const hint of pane.querySelectorAll('p.hint')) {
      expect(hint.closest('.field'), 'a hint is loose among the settings rows').not.toBeNull();
    }
  });

  /** The goal loop controls belong together: the switch, key, model, reasoning and editable continuation instruction. The key comes before the picker, because a picker that cannot reach OpenRouter without one is not the first thing to meet. */
  it('puts the goal key above the model picker', () => {
    const pane = document.querySelector('.view[data-view="settings"]')!;
    const order = [...pane.querySelectorAll('[id^="goal"]')].map((node) => node.id);
    expect(document.getElementById('goalEnabled')).toBeNull();
    expect(document.getElementById('chatAutomation')!.closest('#composerSettings')).not.toBeNull();
    expect(order.indexOf('goalKey')).toBeLessThan(order.indexOf('goalPick'));
    expect(order.indexOf('goalPick')).toBeLessThan(order.indexOf('goalReasoning'));
    expect(order.indexOf('goalReasoning')).toBeLessThan(order.indexOf('goalPromptEdit'));
    // Closed until asked for: the catalogue is several hundred long and costs a round trip.
    expect(document.getElementById('goalModels')!.hasAttribute('hidden')).toBe(true);
    expect(document.getElementById('handoffPromptPanel')!.hasAttribute('hidden')).toBe(true);
    expect(document.getElementById('handoffPrompt')?.tagName).toBe('TEXTAREA');
    expect(document.getElementById('goalPromptPanel')!.hasAttribute('hidden')).toBe(true);
    expect(document.getElementById('goalPrompt')?.tagName).toBe('TEXTAREA');
  });

  /** One threshold. Three inputs for the same number is three ways to disagree. */
  it('asks for a single compaction threshold', () => {
    const pane = document.querySelector('.view[data-view="settings"]')!;
    const numbers = [...pane.querySelectorAll('input[type="number"]')].map((input) => input.id);
    expect(numbers).toEqual(['maWorkers', 'globalMaWorkers', 'autoCompactTokens']);
    const globalWorkers = document.getElementById('globalMaWorkers') as HTMLInputElement;
    expect([globalWorkers.min, globalWorkers.max, globalWorkers.step]).toEqual(['0', '64', '1']);
    const globalSetting = globalWorkers.closest('.setting')!;
    expect(globalSetting.querySelector('b')?.textContent).toBe('Workers across all chats');
    expect(globalSetting.querySelector('em')?.textContent).toBe(
      'The most workers that may run at once over all your chats together. 0 means no extra limit; each chat still keeps the limit above.'
    );
    for (const id of ['sessRecord', 'sessRetain', 'sessAdvisory', 'sessLimit']) {
      expect(document.getElementById(id), `#${id} is back`).toBeNull();
    }
    expect(document.querySelector('[data-group="recording"]')).toBeNull();
    expect(pane.textContent).not.toContain('Keep recordings');
  });

  /** Every input on the sheet has to be in the change-listener list or it silently does not save. `autoCompactTokens` was missing from it, so the one number the automatic trigger fires on kept whatever was typed until the pane was repainted, and then dropped it. */
  it('saves every field it shows', () => {
    const pane = document.querySelector('.view[data-view="settings"]')!;
    const listened = /const CHAT_INPUTS[^=]*=\s*\[([^\]]*)\]/.exec(chatSettingsSource);
    expect(listened, 'CHAT_INPUTS is gone or renamed').not.toBeNull();
    for (const input of pane.querySelectorAll<HTMLInputElement>('.pane input')) {
      if (input.id === 'browserOverwrite' || input.id === 'browserDurations') {
        const variable = input.id === 'browserOverwrite' ? 'overwrite' : 'durations';
        expect(browserPreferencesSource).toContain(`('${input.id}')`);
        expect(browserPreferencesSource).toContain(`${variable}.addEventListener('change'`);
        continue;
      }
      // Search narrows a transient provider listing; it is not an app setting and must never enter config. Keep the exception explicit and prove the local input listener exists.
      if (input.id === 'goalModelSearch') {
        expect(chatGoalModelPickerSource).toMatch(/const search = \$<HTMLInputElement>\('goalModelSearch'\);[\s\S]{0,260}search\.addEventListener\('input'/);
        continue;
      }
      // A credential is the one exception, and it is an exception on purpose: it is written on blur through its own channel rather than saved with the settings snapshot, so that a half-typed key never travels. It still has to be wired to something.
      if (input.type === 'password') {
        const credentialEvents = chatSettingsSource + chatGoalSettingsEventsSource;
        expect(credentialEvents, `#${input.id} is never read`).toContain(`$('${input.id}').addEventListener('blur'`);
        continue;
      }
      expect(listened![1], `#${input.id} never saves`).toContain(`'${input.id}'`);
    }
    // Selects and textareas save through the same change listener.
    for (const field of pane.querySelectorAll('select, textarea')) {
      // Interface language persists in the renderer; the event/storage behavior is covered by renderer-i18n, independently of the app configuration channel.
      if (field.id === 'uiLanguage') continue;
      // Extra API headers are encrypted separately from app config and are only committed by the two explicit secure-storage actions.
      if (field.id === 'goalCustomHeaders') {
        expect(chatGoalSettingsEventsSource).toContain("$('goalCustomHeadersSave').addEventListener('click'");
        expect(chatGoalSettingsEventsSource).toContain("$('goalCustomHeadersRemove').addEventListener('click'");
        expect(chatGoalSettingsEventsSource).toContain('api.setCustomProviderHeaders(submitted)');
        continue;
      }
      expect(listened![1], `#${field.id} never saves`).toContain(`'${field.id}'`);
    }
  });
});

describe('the session timeline', () => {
  it('centers the answer column, balances its gutters, and keeps user bubbles narrower', () => {
    expect(css).toMatch(/#chatBody\s*\{[^}]*padding-inline:\s*24px/);
    expect(css).toMatch(/#timeline\s*\{[^}]*max-width:\s*680px/);
    expect(css).toMatch(/\.said:not\(\.is-user\)\s*\{[^}]*width:\s*100%; max-width:\s*100%/);
    expect(css).toMatch(/\.said\.is-user\s*\{[^}]*max-width:\s*58%/);
    expect(css).toMatch(/\.composer\s*\{[^}]*width:\s*min\(680px, calc\(100% - 48px\)\)/);
    expect(css).toMatch(/\.msg\s*\{[^}]*font-size:\s*calc\(15px \* var\(--text-scale, 1\)\)/);
    expect(css).toMatch(/\.msg\.rich thead th\s*\{[^}]*background:\s*var\(--hover\)/);
    expect(css).toMatch(/\.msg\.rich table\s*\{[^}]*table-layout:\s*auto/);
    expect(css).toMatch(/\.msg\.rich :is\(th, td\):first-child\s*\{[^}]*min-width:\s*6ch/);
    expect(css).toMatch(/\.msg\.rich th:first-child\s*\{[^}]*white-space:\s*nowrap/);
    expect(css).toContain('.msg.rich :is(ul, ol) > li::marker');
    expect(css).toContain('.msg.rich li > p');
    expect(css).toContain('.msg.rich h2');
  });

  it('renders every event kind the recorder can write', async () => {
    const [eventContracts, chatEvents] = await Promise.all([
      fs.readFile(path.join(process.cwd(), './contracts', 'sessions', 'events.ts'), 'utf8'),
      fs.readFile(path.join(process.cwd(), './frontend', 'features', 'chat', 'chat-event-renderer.ts'), 'utf8')
    ]);
    const union = eventContracts.slice(eventContracts.indexOf('export type SessionEvent ='), eventContracts.indexOf('export type SessionEventKind'));
    const declared = [...new Set([...union.matchAll(/\bkind: '([a-z_]+)'/g)].map((match) => match[1]!))];
    expect(declared.length).toBeGreaterThan(5);

    const handled = new Set([...chatEvents.matchAll(/case '([a-z_]+)':/g)].map((m) => m[1]!));
    expect(declared.filter((kind) => !handled.has(kind))).toEqual([]);
  });
});

describe('the window as a whole', () => {
  it('keeps workspace settings in a scrollable column', () => {
    expect(rule("[data-panel='home']")).toContain('overflow-y: auto');
  });

  /** Two panels each had a `#agentFilter`. `getElementById` only ever returns the first, so the Activity panel's filter was unreachable and two modules bound handlers to the same node. Ids are the app's only wiring between markup and script; duplicates are a bug. */
  it('has no duplicate element ids', () => {
    const seen = new Map<string, number>();
    for (const node of document.querySelectorAll('[id]')) {
      seen.set(node.id, (seen.get(node.id) ?? 0) + 1);
    }
    const duplicates = [...seen].filter(([, count]) => count > 1).map(([id]) => id);
    expect(duplicates).toEqual([]);
  });

  it('never scrolls sideways', () => {
    // Wide authored content and compact dock controls may scroll locally; the app must not.
    const horizontal = [...css.matchAll(/([^{}]+)\{[^{}]*overflow-x:\s*(?:auto|scroll)[^{}]*\}/g)];
    expect(horizontal.map(match => match[1]!.trim())).toEqual([
      '.msg.rich .markdown-table',
      '.msg .math-display',
      '.file-panel-toolbar-actions',
      '.review-panel .file-changes-header-content',
      '.file-preview-markdown pre',
      '.file-preview-markdown-table',
      '.file-pdf-viewport',
      '.terminal-tabs',
      '.work-dock-tabs',
      '.usage-heatmap-surface',
      '.usage-table-stack'
    ]);
    expect(css).not.toMatch(/overflow:\s*(auto|scroll)\s+/);
    // The one scrolling surface in the app is vertical only.
    expect(rule('.scroll')).toContain('overflow: hidden auto');
  });

  it('keeps setup and settings vertically reachable when the window is short', () => {
    // The page itself stays fixed so header/nav remain put; long forms own the vertical scroll.
    expect(rule("[data-panel='setup'].is-active")).toContain('overflow: hidden auto');

    const settings = document.querySelector('.view[data-view="settings"]')!;
    const settingsScroller = settings.closest('#chatBody.scroll');
    expect(settingsScroller, 'settings is not inside the bounded scrolling body').not.toBeNull();
    expect(rule('.scroll')).toContain('overflow: hidden auto');
  });
});

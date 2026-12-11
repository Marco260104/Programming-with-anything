// Programming with anything · mobile access.
// Every piece of project or agent text is inserted with textContent / text nodes,
// never as HTML, so nothing from a chat can run as script on this page.
'use strict';
(() => {
  const $ = (id) => document.getElementById(id);
  const es = (navigator.language || '').toLowerCase().startsWith('es');
  const T = {
    loginSub: ['Acceso móvil a tu espacio de trabajo', 'Mobile access to your workspace'],
    keyLabel: ['Clave de acceso', 'Access key'],
    enter: ['Entrar', 'Sign in'],
    secure: ['La clave nunca viaja: se verifica con SHA-256 y un reto de un solo uso.', 'The key never travels: it is checked with SHA-256 and a single-use challenge.'],
    remote: ['Control remoto', 'Remote control'],
    newChat: ['Nuevo chat', 'New chat'],
    logout: ['Cerrar sesión', 'Sign out'],
    emptyTitle: ['¿En qué deberíamos trabajar?', 'What should we work on?'],
    emptyHint: ['Elige un proyecto y escribe tu petición. Escribe / para usar una habilidad.', 'Pick a project and type your request. Type / to use a skill.'],
    noProjects: ['Agrega una carpeta de proyecto en la app de escritorio.', 'Add a project folder in the desktop app.'],
    ask: ['Pregunta lo que quieras...', 'Ask anything...'],
    full: ['Acceso completo', 'Full access'],
    fullHint: ['Edita y ejecuta sin preguntar.', 'Edits and runs without asking.'],
    approval: ['Ejecutar con aprobación', 'Run with approval'],
    approvalHint: ['Cada edición y comando espera tu aprobación.', 'Every edit and command waits for your approval.'],
    readOnly: ['Solo lectura', 'Read only'],
    readOnlyHint: ['Solo lee y busca.', 'Only reads and searches.'],
    badKey: ['La clave debe tener 20 caracteres.', 'The key has 20 characters.'],
    wrongKey: ['Clave incorrecta.', 'Wrong key.'],
    slow: ['Demasiados intentos. Espera {s} s.', 'Too many attempts. Wait {s} s.'],
    locked: ['Acceso bloqueado. Genera una clave nueva en el computador.', 'Access locked. Generate a new key on the computer.'],
    noCrypto: ['Este navegador no permite verificar la clave de forma segura.', 'This browser cannot check the key securely.'],
    offline: ['Sin conexión con el computador.', 'No connection to the computer.'],
    pickProject: ['Primero elige un proyecto.', 'Pick a project first.'],
    noChats: ['Sin chats todavía', 'No chats yet'],
    promptReady: ['Prompt listo para tu agente', 'Prompt ready for your agent'],
    promptSize: ['{n} caracteres · cópialo y pégalo en tu IA', '{n} characters · copy it and paste it into your AI'],
    copy: ['Copiar prompt', 'Copy prompt'],
    view: ['Ver', 'View'],
    hide: ['Ocultar', 'Hide'],
    copied: ['Prompt copiado.', 'Prompt copied.'],
    copyFail: ['No se pudo copiar; toca «Copiar prompt».', 'Could not copy; tap “Copy prompt”.'],
    replyLabel: ['Respuesta del agente', 'Agent reply'],
    replyHint: ['Pega aquí la respuesta completa del agente…', "Paste the agent's whole reply here…"],
    paste: ['Pegar', 'Paste'],
    process: ['Procesar respuesta', 'Process reply'],
    cancelTurn: ['Cancelar turno', 'Cancel turn'],
    wantsChanges: ['El agente quiere hacer cambios', 'The agent wants to make changes'],
    running: ['Ejecutando acciones del agente', "Running the agent's actions"],
    approve: ['Aprobar', 'Approve'],
    skip: ['Omitir', 'Skip'],
    approveAll: ['Aprobar todo', 'Approve all'],
    sent: ['Petición creada en el computador.', 'Request created on the computer.'],
    processed: ['Respuesta procesada.', 'Reply processed.'],
    resultsReady: ['Resultados listos: copia el prompt y envíalo a tu agente.', 'Results ready: copy the prompt and send it to your agent.'],
    skills: ['Habilidades', 'Skills'],
    noSkills: ['No hay habilidades con ese nombre.', 'No skills with that name.'],
    read: ['Leído', 'Read'], find: ['Búsqueda', 'Searched'], apply_patch: ['Edición', 'Edited'],
    exec_command: ['Comando', 'Ran command'], update_plan: ['Plan', 'Plan'],
    now: ['ahora', 'now'],
  };
  const t = (k, vars) => {
    let s = (T[k] || [k, k])[es ? 0 : 1];
    if (vars) for (const [a, b] of Object.entries(vars)) s = s.replace('{' + a + '}', b);
    return s;
  };
  if (!es) document.documentElement.lang = 'en';
  document.querySelectorAll('[data-i18n]').forEach((n) => { n.textContent = t(n.dataset.i18n); });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((n) => { n.placeholder = t(n.dataset.i18nPlaceholder); });

  // ---------- small DOM helpers ----------
  const SVG = 'http://www.w3.org/2000/svg';
  const P = {
    folder: 'M3 7h6l2 2h10v10H3z', folderOpen: 'M3 7h6l2 2h8v3M3 7v12h15l3-7H6l-3 7',
    copy: 'M8 8h11v12H8zM5 16V4h11', eye: 'M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zm10 3a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
    clip: 'M9 4h6v3H9zM7 5H5v16h14V5h-2', check: 'M5 12.5l4.5 4.5L19 7.5', x: 'M6 6l12 12M18 6L6 18',
    clock: 'M12 7v5l3 2M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z', hand: 'M8 12V6a1.5 1.5 0 0 1 3 0v5V4.5a1.5 1.5 0 0 1 3 0V11V6a1.5 1.5 0 0 1 3 0v8a7 7 0 0 1-7 7c-2.5 0-4-1.2-5.4-3L3.4 14a1.5 1.5 0 0 1 2.4-1.8L8 14.5',
    spin: 'M12 3a9 9 0 1 1-9 9', ok: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8 12l3 3 5-6', bad: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9 9l6 6M15 9l-6 6',
    shield: 'M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z', shieldCheck: 'M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6zM8.5 12l2.5 2.5 4.5-5',
    file: 'M6 3h8l4 4v14H6zM14 3v4h4', search: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16 16l4.5 4.5', pencil: 'M4 20l1-4L16 5l3 3L8 19zM14 7l3 3',
    term: 'M4 5h16v14H4zM8 10l3 2-3 2M13 15h3', list: 'M9 7h11M9 12h11M9 17h11M4 7h.01M4 12h.01M4 17h.01', wrench: 'M14 6a4 4 0 0 0 5 5l-9 9-3-3 9-9a4 4 0 0 1-2-2z',
    send: 'M12 19V5M6 11l6-6 6 6', reply: 'M9 14L4 9l5-5M4 9h10a6 6 0 0 1 6 6v3',
  };
  function icon(name, cls) {
    const s = document.createElementNS(SVG, 'svg');
    s.setAttribute('viewBox', '0 0 24 24');
    s.setAttribute('aria-hidden', 'true');
    if (cls) s.setAttribute('class', cls);
    const p = document.createElementNS(SVG, 'path');
    p.setAttribute('d', P[name] || P.wrench);
    s.append(p);
    return s;
  }
  function el(tag, cls, text) {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }
  function button(label, ic, cls, onClick) {
    const b = el('button', 'btn' + (cls ? ' ' + cls : ''));
    b.type = 'button';
    if (ic) b.append(icon(ic));
    b.append(el('span', null, label));
    b.addEventListener('click', onClick);
    return b;
  }
  let toastTimer = 0;
  function toast(text) {
    const n = $('toast');
    n.textContent = text;
    n.hidden = false;
    n.style.animation = 'none';
    void n.offsetWidth;
    n.style.animation = '';
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { n.hidden = true; }, 3200);
  }
  async function copyText(text) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      const area = el('textarea');
      area.value = text;
      area.setAttribute('readonly', '');
      area.style.cssText = 'position:fixed;opacity:0;top:0;left:0';
      document.body.append(area);
      area.select();
      let ok = false;
      try { ok = document.execCommand('copy'); } catch { ok = false; }
      area.remove();
      return ok;
    }
  }

  // ---------- crypto for the login challenge ----------
  const hex = (buf) => Array.from(new Uint8Array(buf), (b) => b.toString(16).padStart(2, '0')).join('');
  const unhex = (s) => new Uint8Array((s.match(/../g) || []).map((h) => parseInt(h, 16)));
  const normalize = (k) => k.toUpperCase().replace(/[^0-9A-Z]/g, '').replace(/O/g, '0').replace(/[IL]/g, '1');

  async function proofFor(key, salt, nonce) {
    const keyBytes = new TextEncoder().encode(normalize(key));
    const saltBytes = unhex(salt);
    const joined = new Uint8Array(saltBytes.length + keyBytes.length);
    joined.set(saltBytes);
    joined.set(keyBytes, saltBytes.length);
    const verifier = await crypto.subtle.digest('SHA-256', joined);
    const hmacKey = await crypto.subtle.importKey('raw', verifier, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
    return hex(await crypto.subtle.sign('HMAC', hmacKey, unhex(nonce)));
  }

  // ---------- API ----------
  class ApiError extends Error {
    constructor(status, body) { super(body.error || 'Error'); this.status = status; this.body = body; }
  }
  async function api(path, body) {
    const init = { credentials: 'same-origin', cache: 'no-store', headers: { 'X-PWA': '1' } };
    if (body !== undefined) {
      init.method = 'POST';
      init.headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(body);
    }
    let res;
    try {
      res = await fetch(path, init);
    } catch {
      throw new ApiError(0, { error: t('offline') });
    }
    const data = await res.json().catch(() => ({}));
    if (res.status === 401 && path !== '/api/login') {
      showLogin();
      throw new ApiError(401, data);
    }
    if (!res.ok) throw new ApiError(res.status, data);
    return data;
  }

  // ---------- state ----------
  const S = {
    projects: [], project: null, chat: null, access: 'approval',
    v: 0, data: null, cardKey: '', promptOpen: false, reply: '',
    skills: null, skillsAt: 0, slash: [], slashIndex: 0, polling: 0, tick: 0,
  };

  // ---------- login ----------
  const keyInput = $('key');
  keyInput.addEventListener('input', () => {
    const raw = keyInput.value.toUpperCase().replace(/[^0-9A-Z]/g, '').slice(0, 20);
    keyInput.value = raw.replace(/(.{5})(?=.)/g, '$1-');
    $('login-msg').textContent = '';
    keyInput.classList.remove('shake');
  });
  function loginError(text) {
    $('login-msg').textContent = text;
    keyInput.classList.remove('shake');
    void keyInput.offsetWidth;
    keyInput.classList.add('shake');
  }
  $('login-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const key = keyInput.value;
    if (normalize(key).length !== 20) return loginError(t('badKey'));
    if (!window.crypto || !crypto.subtle) return loginError(t('noCrypto'));
    const btn = $('login-btn');
    btn.classList.add('loading');
    btn.disabled = true;
    try {
      const ch = await api('/api/challenge');
      const proof = await proofFor(key, ch.salt, ch.nonce);
      await api('/api/login', { nonce: ch.nonce, proof });
      keyInput.value = '';
      await showApp();
    } catch (err) {
      if (err.status === 429) loginError(t('slow', { s: err.body.retry || 60 }));
      else if (err.status === 423) loginError(t('locked'));
      else if (err.status === 401) loginError(t('wrongKey'));
      else loginError(err.message);
    } finally {
      btn.classList.remove('loading');
      btn.disabled = false;
    }
  });

  function showLogin() {
    stopPolling();
    $('app').hidden = true;
    $('login').hidden = false;
    setTimeout(() => keyInput.focus(), 350);
  }

  async function showApp() {
    $('login').hidden = true;
    $('app').hidden = false;
    await loadState();
    if (S.project && S.chat) await loadChat(true);
    else renderChat();
    startPolling();
  }

  // ---------- projects and chats ----------
  function relative(ms) {
    const m = Math.max(0, Math.floor((Date.now() - ms) / 60000));
    if (m < 1) return t('now');
    if (m < 60) return m + ' min';
    if (m < 1440) return Math.floor(m / 60) + ' h';
    return Math.floor(m / 1440) + ' d';
  }
  async function loadState() {
    const st = await api('/api/state');
    S.projects = st.projects || [];
    S.access = st.access;
    if (!S.project || !S.projects.some((p) => p.id === S.project)) {
      S.project = st.selected_project || (S.projects[0] && S.projects[0].id) || null;
      S.chat = st.selected_project === S.project ? st.selected_chat : null;
    }
    const proj = S.projects.find((p) => p.id === S.project);
    if (S.chat && !(proj && proj.chats.some((c) => c.id === S.chat))) S.chat = null;
    renderDrawer();
    renderTop();
  }
  function renderTop() {
    const proj = S.projects.find((p) => p.id === S.project);
    const chat = proj && proj.chats.find((c) => c.id === S.chat);
    $('title').textContent = chat ? chat.title || t('newChat') : 'Programming with anything';
    $('subtitle').textContent = proj ? proj.name : '';
    $('project-name').textContent = proj ? proj.name : t('pickProject');
    const label = { full: t('full'), approval: t('approval'), read_only: t('readOnly') }[S.access] || '';
    $('access-label').textContent = label;
    document.querySelectorAll('#access-menu button').forEach((b) => b.classList.toggle('on', b.dataset.access === S.access));
    $('empty-hint').textContent = S.projects.length ? t('emptyHint') : t('noProjects');
  }
  function renderDrawer() {
    const nav = $('projects');
    nav.replaceChildren();
    for (const p of S.projects) {
      const wrap = el('div', 'proj');
      const head = el('button', 'proj-name' + (p.id === S.project ? ' on' : ''));
      head.type = 'button';
      head.append(icon(p.id === S.project ? 'folderOpen' : 'folder'), el('span', null, p.name));
      head.addEventListener('click', () => {
        S.project = p.id;
        S.chat = null;
        S.data = null;
        S.v = 0;
        renderDrawer();
        renderTop();
        renderChat();
      });
      wrap.append(head);
      if (!p.chats.length) wrap.append(el('div', 'muted', t('noChats')));
      for (const c of p.chats.slice(0, 40)) {
        const row = el('button', 'chat-row' + (c.id === S.chat && p.id === S.project ? ' on' : ''));
        row.type = 'button';
        if (c.phase !== 'draft') row.append(el('i', 'dot'));
        row.append(el('span', null, c.title || t('newChat')), el('small', null, relative(c.updated)));
        row.addEventListener('click', () => openChat(p.id, c.id));
        wrap.append(row);
      }
      nav.append(wrap);
    }
  }
  async function openChat(project, chat) {
    S.project = project;
    S.chat = chat;
    S.v = 0;
    S.cardKey = '';
    S.reply = '';
    S.promptOpen = false;
    closeDrawer();
    renderDrawer();
    renderTop();
    await loadChat(true);
  }

  // ---------- drawer ----------
  function openDrawer() {
    $('drawer').classList.add('open');
    $('drawer').setAttribute('aria-hidden', 'false');
    $('scrim').hidden = false;
    loadState().catch(() => {});
  }
  function closeDrawer() {
    $('drawer').classList.remove('open');
    $('drawer').setAttribute('aria-hidden', 'true');
    $('scrim').hidden = true;
  }
  $('menu-btn').addEventListener('click', openDrawer);
  $('scrim').addEventListener('click', closeDrawer);
  $('new-chat').addEventListener('click', async () => {
    if (!S.project) return toast(t('pickProject'));
    try {
      const r = await api('/api/new-chat', { project: S.project });
      await loadState();
      await openChat(S.project, r.chat);
    } catch (err) { toast(err.message); }
  });
  $('logout').addEventListener('click', async () => {
    try { await api('/api/logout', {}); } catch { /* already signed out */ }
    closeDrawer();
    showLogin();
  });
  $('access-btn').addEventListener('click', (e) => {
    e.stopPropagation();
    $('access-menu').hidden = !$('access-menu').hidden;
  });
  document.addEventListener('click', (e) => {
    if (!$('access-menu').hidden && !$('access-menu').contains(e.target)) $('access-menu').hidden = true;
    if (!$('slash').hidden && !$('slash').contains(e.target) && e.target !== $('input')) $('slash').hidden = true;
  });
  document.querySelectorAll('#access-menu button').forEach((b) => b.addEventListener('click', async () => {
    $('access-menu').hidden = true;
    try {
      await api('/api/access', { project: '', access: b.dataset.access });
      S.access = b.dataset.access;
      renderTop();
    } catch (err) { toast(err.message); }
  }));

  // ---------- chat ----------
  function nearBottom() {
    const tl = $('timeline');
    return tl.scrollHeight - tl.scrollTop - tl.clientHeight < 140;
  }
  function toBottom() {
    const tl = $('timeline');
    tl.scrollTop = tl.scrollHeight;
  }
  async function loadChat(force) {
    if (!S.project || !S.chat) return renderChat();
    const q = '/api/chat?project=' + encodeURIComponent(S.project) + '&chat=' + encodeURIComponent(S.chat) + '&v=' + (force ? 0 : S.v);
    const data = await api(q);
    if (data.unchanged) return;
    const stick = force || nearBottom();
    S.v = data.v;
    S.data = data;
    renderChat();
    if (stick) requestAnimationFrame(toBottom);
  }

  function markdown(text, root) {
    const lines = text.replace(/\r/g, '').split('\n');
    let para = [];
    let list = null;
    const flush = () => {
      if (para.length) {
        const p = el('p');
        inline(p, para.join('\n'));
        root.append(p);
        para = [];
      }
    };
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (/^\s*```/.test(line)) {
        flush();
        list = null;
        const buf = [];
        for (i++; i < lines.length && !/^\s*```\s*$/.test(lines[i]); i++) buf.push(lines[i]);
        const pre = el('pre');
        pre.append(el('code', null, buf.join('\n')));
        root.append(pre);
        continue;
      }
      const h = line.match(/^(#{1,6})\s+(.*)$/);
      if (h) {
        flush();
        list = null;
        const head = el(h[1].length <= 2 ? 'h3' : 'h4');
        inline(head, h[2]);
        root.append(head);
        continue;
      }
      const li = line.match(/^\s*(?:[-*+]|(\d+)[.)])\s+(.*)$/);
      if (li) {
        flush();
        const tag = li[1] ? 'ol' : 'ul';
        if (!list || list.tagName.toLowerCase() !== tag) {
          list = el(tag);
          root.append(list);
        }
        const item = el('li');
        inline(item, li[2]);
        list.append(item);
        continue;
      }
      if (!line.trim()) {
        flush();
        list = null;
        continue;
      }
      list = null;
      para.push(line);
    }
    flush();
  }
  function inline(node, text) {
    const re = /(`[^`\n]+`|\*\*[^*\n]+\*\*)/g;
    let last = 0;
    let m;
    while ((m = re.exec(text))) {
      if (m.index > last) node.append(text.slice(last, m.index));
      const tok = m[0];
      node.append(tok[0] === '`' ? el('code', null, tok.slice(1, -1)) : el('strong', null, tok.slice(2, -2)));
      last = re.lastIndex;
    }
    if (last < text.length) node.append(text.slice(last));
  }
  const TOOL_ICON = { read: 'file', find: 'search', apply_patch: 'pencil', exec_command: 'term', update_plan: 'list' };

  function renderChat() {
    const d = S.data && S.chat ? S.data : null;
    const msgs = $('messages');
    msgs.replaceChildren();
    $('empty').hidden = !!(d && (d.messages.length || d.pending_prompt || d.review));
    if (!d) {
      $('cards').replaceChildren();
      S.cardKey = '';
      return;
    }
    for (const m of d.messages) {
      if (m.role === 'user') {
        msgs.append(el('div', 'msg user', m.content));
      } else if (m.role === 'assistant') {
        const box = el('div', 'msg assistant');
        markdown(m.content, box);
        msgs.append(box);
      } else {
        const det = el('details', 'tool' + (m.failed ? ' failed' : ''));
        const sum = el('summary');
        const first = (m.content.split('\n')[0] || '').slice(0, 120);
        sum.append(icon(TOOL_ICON[m.name] || 'wrench'), el('span', null, (T[m.name] ? t(m.name) : m.name) + ' · ' + first));
        det.append(sum, el('pre', null, m.content));
        msgs.append(det);
      }
    }
    renderCards(d);
    renderTop();
  }

  function renderCards(d) {
    const review = d.review;
    const key = review
      ? 'r' + review.steps.map((s) => s.state + (s.ok ? 1 : 0)).join(',')
      : d.phase === 'awaiting_response' && d.pending_prompt ? 'p' + d.pending_prompt.length + ':' + d.v : '';
    if (key === S.cardKey) return;
    S.cardKey = key;
    const cards = $('cards');
    cards.replaceChildren();
    if (review) cards.append(reviewCard(review));
    else if (key) cards.append(promptCard(d.pending_prompt));
  }

  function promptCard(prompt) {
    const card = el('div', 'card');
    const head = el('div', 'card-head');
    const txt = el('div');
    txt.append(el('b', null, t('promptReady')), el('small', null, t('promptSize', { n: prompt.length.toLocaleString() })));
    head.append(icon('clip'), txt);
    const view = el('div', 'prompt-view', prompt);
    view.hidden = !S.promptOpen;
    const actions = el('div', 'actions');
    actions.append(
      button(t('copy'), 'copy', 'solid', async () => toast((await copyText(prompt)) ? t('copied') : t('copyFail'))),
      button(S.promptOpen ? t('hide') : t('view'), 'eye', '', (e) => {
        S.promptOpen = !S.promptOpen;
        view.hidden = !S.promptOpen;
        e.currentTarget.querySelector('span').textContent = S.promptOpen ? t('hide') : t('view');
      }),
    );
    const area = el('textarea', 'reply-box');
    area.placeholder = t('replyHint');
    area.value = S.reply;
    area.setAttribute('aria-label', t('replyLabel'));
    area.addEventListener('input', () => { S.reply = area.value; });
    const replyActions = el('div', 'actions');
    replyActions.append(
      button(t('process'), 'reply', 'solid grow', async (e) => {
        const text = area.value.trim();
        if (!text) return area.focus();
        e.currentTarget.disabled = true;
        try {
          await api('/api/reply', { project: S.project, chat: S.chat, text });
          S.reply = '';
          S.cardKey = '';
          toast(t('processed'));
          await loadChat(true);
          loadState().catch(() => {});
        } catch (err) { toast(err.message); } finally { e.currentTarget.disabled = false; }
      }),
      button(t('paste'), 'clip', '', async () => {
        try {
          area.value = await navigator.clipboard.readText();
          S.reply = area.value;
        } catch { area.focus(); }
      }),
      button(t('cancelTurn'), null, 'danger', async () => {
        try {
          await api('/api/cancel', { project: S.project, chat: S.chat });
          S.reply = '';
          await loadChat(true);
        } catch (err) { toast(err.message); }
      }),
    );
    card.append(head, actions, view, area, replyActions);
    return card;
  }

  function diffView(text) {
    const box = el('div', 'diff');
    for (const line of text.split('\n').slice(0, 400)) {
      const cls = line.startsWith('***') || line.startsWith('@@') ? 'meta' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : '';
      box.append(el('div', cls, line || ' '));
    }
    return box;
  }

  function reviewCard(review) {
    const card = el('div', 'card');
    const head = el('div', 'card-head');
    const waiting = review.steps.filter((s) => s.state === 'approval').length;
    const txt = el('div');
    txt.append(el('b', null, waiting ? t('wantsChanges') : t('running')));
    head.append(icon('shieldCheck'), txt);
    card.append(head);
    if (waiting > 1) {
      const all = el('div', 'actions');
      all.append(button(t('approveAll'), 'check', 'solid', () => act('/api/approve-all', {})));
      card.append(all);
    }
    for (const s of review.steps) {
      const step = el('div', 'step');
      const row = el('div', 'step-head');
      const ic = { queued: ['clock', 'wait'], approval: ['hand', ''], running: ['spin', 'spin'], done: s.ok ? ['ok', 'ok'] : ['bad', 'bad'] }[s.state];
      row.append(icon(ic[0], ic[1]), el('span', null, s.title));
      step.append(row);
      if (s.state === 'approval') {
        if (s.detail) step.append(diffView(s.detail));
        const acts = el('div', 'actions');
        acts.append(
          button(t('approve'), 'check', 'solid grow', () => act('/api/decide', { index: s.index, approve: true })),
          button(t('skip'), 'x', 'grow', () => act('/api/decide', { index: s.index, approve: false })),
        );
        step.append(acts);
      }
      if (s.state === 'done' && s.result) step.append(el('div', 'step-result', s.result));
      card.append(step);
    }
    return card;
  }

  async function act(path, extra) {
    try {
      await api(path, Object.assign({ project: S.project, chat: S.chat }, extra));
      S.cardKey = '';
      await loadChat(true);
    } catch (err) { toast(err.message); }
  }

  // ---------- composer and slash skills ----------
  const input = $('input');
  const fine = window.matchMedia('(pointer: fine)').matches;
  function autosize() {
    input.style.height = 'auto';
    input.style.height = Math.min(input.scrollHeight, window.innerHeight * 0.34) + 'px';
    $('send').disabled = !input.value.trim();
  }
  // Same rule as the desktop: the last word starts with "/" and every word before it is a skill.
  function slashQuery(text) {
    const m = text.match(/(^|\s)(\/[^\s]*)$/);
    if (!m) return null;
    const start = text.length - m[2].length;
    if (!text.slice(0, start).trim().split(/\s+/).filter(Boolean).every((w) => w.startsWith('/'))) return null;
    return { start, query: m[2].slice(1).toLowerCase() };
  }
  async function skills() {
    if (!S.skills || Date.now() - S.skillsAt > 60000) {
      const r = await api('/api/skills');
      S.skills = r.skills || [];
      S.skillsAt = Date.now();
    }
    return S.skills;
  }
  async function updateSlash() {
    const q = slashQuery(input.value);
    const box = $('slash');
    if (!q) {
      box.hidden = true;
      return;
    }
    let list;
    try { list = await skills(); } catch { return; }
    if (slashQuery(input.value)?.query !== q.query) return;
    S.slash = list
      .filter((s) => !q.query || s.name.toLowerCase().includes(q.query) || s.description.toLowerCase().includes(q.query))
      .sort((a, b) => Number(!a.name.toLowerCase().startsWith(q.query)) - Number(!b.name.toLowerCase().startsWith(q.query)))
      .slice(0, 30);
    S.slashIndex = Math.min(S.slashIndex, Math.max(0, S.slash.length - 1));
    box.replaceChildren(el('div', 'slash-title', t('skills')));
    if (!S.slash.length) box.append(el('div', 'muted', t('noSkills')));
    S.slash.forEach((s, i) => {
      const b = el('button', i === S.slashIndex ? 'on' : '');
      b.type = 'button';
      b.setAttribute('role', 'option');
      b.append(el('b', null, '/' + s.name), el('small', null, s.description));
      b.addEventListener('click', () => pickSkill(i));
      box.append(b);
    });
    box.hidden = false;
  }
  function pickSkill(i) {
    const s = S.slash[i];
    const q = slashQuery(input.value);
    if (!s || !q) return;
    input.value = input.value.slice(0, q.start) + '/' + s.name + ' ';
    $('slash').hidden = true;
    S.slashIndex = 0;
    autosize();
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }
  input.addEventListener('input', () => {
    S.slashIndex = 0;
    autosize();
    updateSlash();
  });
  input.addEventListener('keydown', (e) => {
    const open = !$('slash').hidden && S.slash.length;
    if (open && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      S.slashIndex = (S.slashIndex + (e.key === 'ArrowDown' ? 1 : S.slash.length - 1)) % S.slash.length;
      updateSlash();
    } else if (open && (e.key === 'Enter' || e.key === 'Tab') && !e.shiftKey) {
      e.preventDefault();
      pickSkill(S.slashIndex);
    } else if (e.key === 'Escape') {
      $('slash').hidden = true;
    } else if (e.key === 'Enter' && !e.shiftKey && fine) {
      e.preventDefault();
      $('composer').requestSubmit();
    }
  });
  $('composer').addEventListener('submit', async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    if (!S.project) {
      toast(t('pickProject'));
      return openDrawer();
    }
    $('send').disabled = true;
    try {
      const r = await api('/api/send', { project: S.project, chat: S.chat, text });
      input.value = '';
      autosize();
      $('slash').hidden = true;
      S.chat = r.chat;
      S.v = 0;
      S.cardKey = '';
      S.reply = '';
      const copied = await copyText(r.prompt);
      toast(copied ? t('copied') : t('sent'));
      await loadState();
      await loadChat(true);
    } catch (err) {
      toast(err.message);
    } finally {
      autosize();
    }
  });

  // ---------- polling (paused while the page is hidden) ----------
  function stopPolling() {
    clearTimeout(S.polling);
    S.polling = 0;
  }
  function startPolling() {
    stopPolling();
    const run = async () => {
      if (document.visibilityState === 'visible') {
        try {
          S.tick++;
          if (S.chat) await loadChat(false);
          if (S.tick % 4 === 0) await loadState();
        } catch (err) {
          if (err.status === 401) return;
        }
      }
      const busy = S.data && S.data.review && S.data.review.steps.some((s) => s.state === 'running' || s.state === 'queued');
      S.polling = setTimeout(run, busy ? 900 : 2200);
    };
    S.polling = setTimeout(run, 1500);
  }
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && !$('app').hidden) loadChat(false).catch(() => {});
  });

  // ---------- boot ----------
  const started = Date.now();
  (async () => {
    let signedIn = false;
    try {
      await api('/api/session');
      signedIn = true;
    } catch { signedIn = false; }
    await new Promise((r) => setTimeout(r, Math.max(0, 750 - (Date.now() - started))));
    $('boot').classList.add('done');
    if (signedIn) showApp().catch((err) => toast(err.message));
    else showLogin();
  })();
})();

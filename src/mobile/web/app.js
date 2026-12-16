// Programming with anything · mobile access.
// Every piece of project or agent text is inserted with textContent / text nodes,
// never as HTML, so nothing from a chat can run as script on this page.
'use strict';
(() => {
  const $ = (id) => document.getElementById(id);
  // The server writes the desktop app's language into <html lang>.
  const es = document.documentElement.lang === 'es';
  const T = {
    keyLabel: ['Clave de acceso', 'Access key'],
    enter: ['Entrar', 'Sign in'],
    newChat: ['Nuevo chat', 'New chat'],
    tools: ['Herramientas', 'Tools'],
    reaRegisters: ['Pseudocódigo de registros', 'Register pseudocode'],
    reaReferences: ['Referencias en este archivo', 'References in this file'],
    reaIdmap: ['Recursos · Prioridad sin verificar', 'Resources · Priority unverified'],
    reaPackage: ['Paquete JavaScript', 'JavaScript package'],
    reaFirmware: ['Firmware · CRC32 sin verificación de firma', 'Firmware · CRC32 without signature verification'],
    reaLinux: ['Lanzador de Linux', 'Linux launcher'],
    reaWindows: ['Versión declarada · Firma sin verificar', 'Declared version · Signature unverified'],
    reaInspectApp: ['Inspeccionar app', 'Inspect app'],
    reaExecutable: ['Inspeccionar ejecutable', 'Inspect executable'],
    reaDexBatch: ['Siguiente grupo', 'Next batch'],
    reaDexSearch: ['DEX · Coincidencias / métodos revisados · … pendiente · × error', 'DEX · Matches / methods scanned · … pending · × error'],
    reaAndroid: ['Manifiesto · Permisos solicitados', 'Manifest · Requested permissions'],
    reaMachO: ['Arquitecturas · LC indica comandos de carga', 'Architectures · LC denotes load commands'],
    reaBundle: ['Info.plist · Las declaraciones no prueban el uso de permisos', 'Info.plist · Declarations do not prove permission use'],
    reaSource: ['Código fuente', 'Source code'],
    reaDeclarations: ['Elige una declaración o módulo', 'Choose a declaration or module'],
    olderMessages: ['Anteriores', 'Older'],
    newerMessages: ['Siguientes', 'Newer'],
    latestMessages: ['Ir al final', 'Latest'],
    reaPrevUses: ['Usos anteriores', 'Previous uses'],
    reaNextUses: ['Más usos', 'More uses'],
    reaCall: ['Llamada', 'Call'],
    reaConstruct: ['Instancia', 'Instance'],
    reaUsage: ['Uso', 'Usage'],
    reaBack: ['Volver a la declaración', 'Back to declaration'],
    reaPrevExcerpt: ['Fragmento anterior', 'Previous excerpt'],
    reaNextExcerpt: ['Siguiente fragmento', 'Next excerpt'],
    reaModule: ['Abrir módulo', 'Open module'],
    reaAssembly: ['Ensamblador', 'Assembly'],
    reaAddresses: ['Bloques de código relacionados', 'Related code blocks'],
    reaBootLayout: ['Secciones de la imagen de arranque', 'Boot image sections'],
    reaRuntimeModules: ['Módulos cargados en el momento de la consulta', 'Modules loaded at capture time'],
    reaAndroidResource: ['Valor del recurso en el dispositivo', 'Resource value on the device'],
    reaOpenBlock: ['Abrir bloque', 'Open block'],
    reaTechnicalReport: ['Informe técnico completo', 'Full technical report'],
    reaOpenSelection: ['Pulsa Enviar para abrir la opción elegida.', 'Press Send to open the selected option.'],
    reaWrite: ['Escritura', 'Write'],
    reaReadWrite: ['Lectura y escritura', 'Read and write'],
    reaPseudo: ['Pseudocódigo', 'Pseudocode'],
    reaInstructions: ['Instrucciones DEX', 'DEX instructions'],
    reaPartial: ['Parcial', 'Partial'],
    reaCopy: ['Copiar', 'Copy'],
    reaDraft: ['Guarda o borra tu borrador antes de elegir.', 'Save or clear your draft before choosing.'],
    reaMethods: ['Elige un método o continúa la búsqueda', 'Choose a method or continue searching'],
    reaDexCaller: ['Abrir origen', 'Open caller'],
    reaDexCall: ['Llamada declarada', 'Declared call'],
    reaLauncher: ['Métodos de inicio', 'Launcher methods'],
    reaBrowse: ['Ver métodos', 'Browse methods'],
    reaNext: ['Más resultados', 'More results'],
    reaPending: ['Buscar en', 'Search in'],
    reaAllFiles: ['Todos los archivos', 'All files'],
    reaFormat: ['Filtrar por plataforma', 'Filter by platform'],
    reaNoMatch: ['Sin coincidencias. Cambia el filtro o la búsqueda.', 'No matches. Change the filter or search.'],
    reaChooseHint: ['Elegir un archivo para investigar', 'Choose a file to investigate'],
    reaPagePrev: ['Anterior', 'Previous'],
    reaPageNext: ['Siguiente', 'Next'],
    reaPage: ['Página del informe', 'Report page'],
    reaDependencies: ['Bibliotecas declaradas', 'Declared libraries'],
    reaDeps: ['Dependencias', 'Dependencies'],
    reaDepsPrompt: ['Ver bibliotecas declaradas por arquitectura', 'Show declared libraries by architecture'],
    reaListMethods: ["Métodos", "Methods"],
    reaListMethodsPrompt: ["Sustituye * por un nombre para filtrar.", "Replace * with a name to filter."],
    reaOverlayList: ["Overlays", "Overlays"],
    reaOverlayListPrompt: ["Requiere el archivo .apk.overlays junto al APK.", "Requires the .apk.overlays file next to the APK."],
    reaSummary: ["Resumen", "Overview"],
    reaSummaryPrompt: ["Resume qué contiene este archivo y distingue los hechos de las hipótesis.", "Summarize this file and distinguish facts from hypotheses."],
    reaEntry: ["Inicio", "Startup"],
    reaEntryPrompt: ["Explica por dónde empieza la aplicación y qué archivo o función conviene revisar después.", "Explain where the application starts and which file or function to inspect next."],
    reaStorage: ["Datos", "Data"],
    reaStoragePrompt: ["¿Qué evidencia hay de cómo se guardan y recuperan los datos? Indica qué falta comprobar.", "What evidence shows how data is saved and retrieved? Identify what remains unverified."],
    reaCredit: ['Basada en REA · licencia MIT', 'Based on REA · MIT license'],
    reaChooseStep: ['Escribe @rea o pulsa Elegir archivo. Selecciona un archivo del proyecto en tu computadora.', 'Type @rea or tap Choose file. Select a project file on your computer.'],
    reaAskStep: ['Revisa la ruta en el chat. Elige una acción o escribe tu pregunta y envía el mensaje.', 'Review the path in chat. Choose an action or type your question and send.'],
    reaResultStep: ['Revisa el informe local. Para continuar con tu agente, copia el prompt y pega aquí su respuesta.', 'Review the local report. To continue with your agent, copy the prompt and paste its reply here.'],
    reaLimit: ['El análisis es parcial y no recupera automáticamente todo el código fuente.', 'Analysis is partial and does not automatically recover all source code.'],
    reaChangeFile: ['Cambiar archivo', 'Change file'],
    reaClearCommand: ['Quitar comando', 'Clear command'],
    reaChoose: ['Elegir archivo', 'Choose file'],
    reaFolder: ['Carpeta del proyecto', 'Project folder'],
    reaUp: ['Carpeta anterior', 'Parent folder'],
    reaEmpty: ['No hay archivos en esta carpeta.', 'There are no files in this folder.'],
    reaMore: ['Se muestran 500 resultados. Escribe más para acotar la búsqueda.', 'Showing 500 matches. Type more to narrow the search.'],
    reaBadName: ['Este nombre de archivo no se puede insertar en el chat.', 'This file name cannot be inserted into the chat.'],
    binaryTool: ['Inspección de binarios · basada en REA', 'Binary inspection · based on REA'],
    binaryToolHint: ['Analiza manifiestos y recursos APK, DEX internos y cabeceras U-Boot. Reconstruye solo métodos DEX sencillos. REA: licencia MIT.', 'Inspect APK manifests and resources, embedded DEX, and U-Boot headers. Reconstructs simple DEX methods only. REA: MIT license.'],
    useInChat: ['Usar en el chat', 'Use in chat'],
    binaryRequest: ['Inspecciona el archivo /workspace/', 'Inspect the file /workspace/'],
    moreRea: ['Más capacidades de REA se incorporarán por etapas.', 'More REA capabilities will be added in stages.'],
    stringTool: ['Búsqueda de cadenas · inspirada en REA', 'String search · inspired by REA'],
    stringToolHint: ['Busca texto ASCII en los primeros 16 MiB del archivo sin ejecutarlo.', 'Search ASCII text in the first 16 MiB of a file without executing it.'],
    stringRequest: ['Busca la cadena [texto] en /workspace/', 'Search for the string [text] in /workspace/'],
    jsTool: ['JavaScript y TypeScript · inspirada en REA', 'JavaScript and TypeScript · inspired by REA'],
    jsToolHint: ['Revisa package.json y busca indicios de importaciones y mapas de código sin ejecutar el archivo.', 'Inspect package.json and find import and source-map hints without running the file.'],
    jsRequest: ['Inspecciona el archivo JavaScript /workspace/', 'Inspect the JavaScript file /workspace/'],
    logout: ['Cerrar sesión', 'Sign out'],
    emptyTitle: ['¿En qué deberíamos trabajar?', 'What should we work on?'],
    noProjects: ['Agrega una carpeta de proyecto en la app de escritorio.', 'Add a project folder in the desktop app.'],
    ask: ['Pregunta lo que quieras... Usa @rea para investigar', 'Ask anything... Use @rea to investigate'],
    reaHint: ['Elegir archivo del proyecto', 'Choose project file'],
    full: ['Acceso completo', 'Full access'],
    fullHint: ['Edita y ejecuta sin preguntar.', 'Edits and runs without asking.'],
    approval: ['Ejecutar con aprobación', 'Run with approval'],
    approvalHint: ['Cada edición y comando espera tu aprobación.', 'Every edit and command waits for your approval.'],
    readOnly: ['Solo lectura', 'Read only'],
    fullShort: ['Completo', 'Full'],
    approvalShort: ['Con aprobación', 'Approval'],
    readOnlyHint: ['Solo lee y busca.', 'Only reads and searches.'],
    badKey: ['La clave debe tener 20 caracteres.', 'The key has 20 characters.'],
    wrongKey: ['Clave incorrecta.', 'Wrong key.'],
    wrongKeyLeft: ['Clave incorrecta. Te quedan {n} intentos.', 'Wrong key. {n} tries left.'],
    slow: ['Demasiados intentos. Espera {m} min o genera una clave nueva en el computador.', 'Too many attempts. Wait {m} min or generate a new key on the computer.'],
    locked: ['Acceso bloqueado. Genera una clave nueva en el computador.', 'Access locked. Generate a new key on the computer.'],
    noCrypto: ['Abre el link en Chrome o Safari.', 'Open the link in Chrome or Safari.'],
    offline: ['Sin conexión con el computador.', 'No connection to the computer.'],
    signInAgain: ['Vuelve a entrar con la clave.', 'Sign in again with the key.'],
    tampered: ['La respuesta no se pudo verificar.', 'The reply could not be verified.'],
    pickProject: ['Primero elige un proyecto.', 'Pick a project first.'],
    noChats: ['Sin chats todavía', 'No chats yet'],
    promptReady: ['Prompt listo', 'Prompt ready'],
    resultsReady: ['Resultados listos', 'Results ready'],
    pasteManual: ['Mantén presionado el cuadro y elige Pegar.', 'Press and hold the box, then choose Paste.'],
    clipboardEmpty: ['El portapapeles está vacío.', 'The clipboard is empty.'],
    copyResults: ['Copiar resultados', 'Copy results'],
    promptSize: ['{n} caracteres', '{n} characters'],
    copy: ['Copiar prompt', 'Copy prompt'],
    view: ['Ver', 'View'],
    hide: ['Ocultar', 'Hide'],
    copied: ['Prompt copiado.', 'Prompt copied.'],
    copyFail: ['No se pudo copiar; toca «Copiar prompt».', 'Could not copy; tap “Copy prompt”.'],
    replyLabel: ['Respuesta del agente', 'Agent reply'],
    replyHint: ['Pega aquí la respuesta completa del agente…', "Paste the agent's whole reply here…"],
    paste: ['Pegar', 'Paste'],
    process: ['Procesar', 'Process'],
    cancelTurn: ['Cancelar', 'Cancel'],
    wantsChanges: ['Aprobación requerida', 'Approval needed'],
    running: ['Ejecutando acciones', 'Running actions'],
    pending: ['{n} pendiente(s)', '{n} waiting'],
    project: ['Proyecto', 'Project'],
    projects: ['Proyectos', 'Projects'],
    access: ['Acceso', 'Access'],
    count: ['{n} disponibles', '{n} available'],
    approve: ['Aprobar', 'Approve'],
    skip: ['Omitir', 'Skip'],
    approveAll: ['Aprobar todo', 'Approve all'],
    sent: ['Petición creada en el computador.', 'Request created on the computer.'],
    processed: ['Respuesta procesada.', 'Reply processed.'],
    skills: ['Habilidades', 'Skills'],
    noSkills: ['No hay habilidades con ese nombre.', 'No skills with that name.'],
    read: ['Leído', 'Read'], find: ['Búsqueda', 'Searched'], apply_patch: ['Edición', 'Edited'],
    exec_command: ['Comando', 'Ran command'], update_plan: ['Plan', 'Plan'], inspect_binary: ['Inspección de binario', 'Binary inspection'], search_binary_strings: ['Búsqueda de cadenas', 'String search'], inspect_javascript: ['Inspección de JavaScript', 'JavaScript inspection'],
    now: ['ahora', 'now'],
    searchChats: ['Buscar chats', 'Search chats'],
    searchFiles: ['Buscar archivos', 'Search files'],
    noResults: ['Ningún chat coincide.', 'No chats match.'],
    rename: ['Renombrar', 'Rename'],
    renameTitle: ['Renombrar chat', 'Rename chat'],
    save: ['Guardar', 'Save'],
    cancel: ['Cancelar', 'Cancel'],
    remove: ['Eliminar', 'Delete'],
    removeTitle: ['¿Eliminar este chat?', 'Delete this chat?'],
    removeText: ['Se borra también en el computador y no se puede deshacer.', 'It is also deleted on the computer and cannot be undone.'],
    renamed: ['Chat renombrado.', 'Chat renamed.'],
    removed: ['Chat eliminado.', 'Chat deleted.'],
    chatOptions: ['Opciones del chat', 'Chat options'],
    themeAuto: ['Tema: como el teléfono', 'Theme: like the phone'],
    themeLight: ['Tema claro', 'Light theme'],
    themeDark: ['Tema oscuro', 'Dark theme'],
    added: ['nuevo', 'new'],
    updated: ['editado', 'edited'],
    deleted: ['eliminado', 'deleted'],
    changes: ['Cambios', 'Changes'],
  };
  const t = (k, vars) => {
    let s = (T[k] || [k, k])[es ? 0 : 1];
    if (vars) for (const [a, b] of Object.entries(vars)) s = s.replace('{' + a + '}', b);
    return s;
  };
  document.querySelectorAll('[data-i18n]').forEach((n) => { n.textContent = t(n.dataset.i18n); });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((n) => { n.placeholder = t(n.dataset.i18nPlaceholder); });

  // ---------- theme: like the phone, or light / dark from the menu ----------
  const lightQuery = window.matchMedia('(prefers-color-scheme: light)');
  const themeMode = () => localStorage.getItem('pwa-theme') || 'auto';
  function applyTheme() {
    const mode = themeMode();
    const resolved = mode === 'auto' ? (lightQuery.matches ? 'light' : 'dark') : mode;
    document.documentElement.dataset.theme = resolved;
    $('theme-color').setAttribute('content', resolved === 'light' ? '#f7f7f8' : '#161617');
    const iconRef = $('theme-icon');
    if (iconRef) iconRef.setAttribute('href', { auto: '#i-theme-auto', light: '#i-sun', dark: '#i-moon' }[mode]);
  }
  applyTheme();
  lightQuery.addEventListener('change', applyTheme);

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
    more: 'M5 12h.01M12 12h.01M19 12h.01', trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6',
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

  const encode = (text) => new TextEncoder().encode(text);
  async function hmac(keyBytes, message) {
    const k = await crypto.subtle.importKey('raw', keyBytes, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
    return new Uint8Array(await crypto.subtle.sign('HMAC', k, message));
  }
  // The proof for the login challenge, and the end-to-end key for the session
  // it opens. Both come from the verifier, which never leaves this phone.
  async function signIn(key, salt, nonce) {
    const keyBytes = encode(normalize(key));
    const saltBytes = unhex(salt);
    const joined = new Uint8Array(saltBytes.length + keyBytes.length);
    joined.set(saltBytes);
    joined.set(keyBytes, saltBytes.length);
    const verifier = new Uint8Array(await crypto.subtle.digest('SHA-256', joined));
    const nonceBytes = unhex(nonce);
    const label = encode(E2E);
    const material = new Uint8Array(label.length + nonceBytes.length);
    material.set(label);
    material.set(nonceBytes, label.length);
    return { proof: hex(await hmac(verifier, nonceBytes)), sessionKey: await hmac(verifier, material) };
  }

  // ---------- end-to-end encryption ----------
  // Every call after sign-in is sealed with AES-256-GCM under the session key,
  // so Cloudflare's tunnel only ever carries ciphertext.
  const E2E = 'pwa-e2e-v1';
  const b64 = (bytes) => {
    let text = '';
    for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return btoa(text);
  };
  const unb64 = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  let aesKey = null;
  function saveSessionKey(raw) {
    localStorage.setItem('pwa-key', b64(raw));
    localStorage.setItem('pwa-seq', '0');
    aesKey = null;
  }
  function forgetSessionKey() {
    localStorage.removeItem('pwa-key');
    localStorage.removeItem('pwa-seq');
    aesKey = null;
  }
  async function sessionAesKey() {
    if (aesKey) return aesKey;
    const raw = localStorage.getItem('pwa-key');
    if (!raw) return null;
    aesKey = await crypto.subtle.importKey('raw', unb64(raw), { name: 'AES-GCM' }, false, ['encrypt', 'decrypt']);
    return aesKey;
  }
  function nextSeq() {
    const seq = Number(localStorage.getItem('pwa-seq') || 0) + 1;
    localStorage.setItem('pwa-seq', String(seq));
    return seq;
  }

  // ---------- API ----------
  class ApiError extends Error {
    constructor(status, body) { super(body.error || 'Error'); this.status = status; this.body = body; }
  }
  // Sign-in calls travel as they are; everything else is sealed end to end.
  const PLAIN = new Set(['/api/challenge', '/api/login', '/api/logout', '/api/session']);
  async function send(path, body) {
    const init = { credentials: 'same-origin', cache: 'no-store', headers: { 'X-PWA': '1' } };
    if (body !== undefined) {
      init.method = 'POST';
      init.headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(body);
    }
    try {
      const res = await fetch(path, init);
      return { res, data: await res.json().catch(() => ({})) };
    } catch {
      throw new ApiError(0, { error: t('offline') });
    }
  }
  async function api(path, body) {
    let res, data;
    if (PLAIN.has(path)) {
      ({ res, data } = await send(path, body));
    } else {
      const key = await sessionAesKey();
      if (!key) {
        showLogin();
        throw new ApiError(401, { error: t('signInAgain') });
      }
      const seq = nextSeq();
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const plain = encode(JSON.stringify({ seq, args: body || {} }));
      const ct = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: encode(E2E + ' request ' + path) }, key, plain));
      ({ res, data } = await send(path, { iv: b64(iv), ct: b64(ct) }));
      if (data && data.iv && data.ct) {
        try {
          const opened = await crypto.subtle.decrypt(
            { name: 'AES-GCM', iv: unb64(data.iv), additionalData: encode(E2E + ' response ' + path + ' ' + seq) },
            key,
            unb64(data.ct),
          );
          data = JSON.parse(new TextDecoder().decode(opened));
        } catch {
          throw new ApiError(0, { error: t('tampered') });
        }
      }
    }
    if (res.status === 401 && path !== '/api/login') {
      forgetSessionKey();
      showLogin();
      throw new ApiError(401, data);
    }
    if (!res.ok) throw new ApiError(res.status, data);
    return data;
  }

  // ---------- state ----------
  const S = {
    projects: [], project: null, chat: null, access: 'approval',
    v: 0, data: null, cardKey: null, promptOpen: false, reply: '',
    skills: null, skillsAt: 0, slash: [], slashIndex: 0, polling: 0, tick: 0,
  };

  // ---------- login ----------
  const keyInput = $('key');
  keyInput.addEventListener('input', () => {
    // Regroup as XXXXX-XXXXX-… but keep the cursor where the person is typing,
    // so a letter in the middle can be fixed without retyping the rest.
    const value = keyInput.value;
    const caret = keyInput.selectionStart ?? value.length;
    const before = value.slice(0, caret).toUpperCase().replace(/[^0-9A-Z]/g, '').length;
    const raw = value.toUpperCase().replace(/[^0-9A-Z]/g, '').slice(0, 20);
    const formatted = raw.replace(/(.{5})(?=.)/g, '$1-');
    if (formatted !== value) {
      keyInput.value = formatted;
      const chars = Math.min(before, raw.length);
      const pos = chars + Math.floor(Math.max(chars - 1, 0) / 5) + (chars > 0 && chars % 5 === 0 && chars < raw.length ? 1 : 0);
      keyInput.setSelectionRange(pos, pos);
    }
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
      const { proof, sessionKey } = await signIn(key, ch.salt, ch.nonce);
      await api('/api/login', { nonce: ch.nonce, proof });
      saveSessionKey(sessionKey);
      keyInput.value = '';
      await showApp();
    } catch (err) {
      if (err.status === 429) loginError(t('slow', { m: Math.ceil((err.body.retry || 60) / 60) }));
      else if (err.status === 423) loginError(t('locked'));
      else if (err.status === 401) {
        const left = err.body && err.body.left;
        loginError(left === undefined ? t('wrongKey') : left > 0 ? t('wrongKeyLeft', { n: left }) : t('slow', { m: 15 }));
      }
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
    // The desktop app changed language: reload to match it (the session is kept).
    if (st.lang && st.lang !== document.documentElement.lang) { location.reload(); return; }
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
    $('crumb').textContent = proj ? t('project') + ' / ' + proj.name : t('pickProject');
    $('title').textContent = chat ? chat.title || t('newChat') : t('newChat');
    const label = { full: t('fullShort'), approval: t('approvalShort'), read_only: t('readOnly') }[S.access] || '';
    $('access-label').textContent = label;
    $('access-icon').setAttribute('href', { full: '#i-shield-warn', approval: '#i-shield-check', read_only: '#i-eye' }[S.access] || '#i-shield-check');
    $('access-btn').classList.toggle('full', S.access === 'full');
    $('access-btn').classList.toggle('approval', S.access === 'approval');
    document.querySelectorAll('#access-menu button').forEach((b) => b.classList.toggle('on', b.dataset.access === S.access));
    $('empty-hint').textContent = t('noProjects');
    $('empty-hint').hidden = S.projects.length > 0;
  }
  // Accents and case do not matter when searching.
  const fold = (text) => (text || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  function renderDrawer() {
    const nav = $('projects');
    nav.replaceChildren();
    const query = fold(S.query).trim();
    let shown = 0;
    for (const p of S.projects) {
      const projectHit = query && fold(p.name).includes(query);
      const chats = query && !projectHit ? p.chats.filter((c) => fold(c.title || t('newChat')).includes(query)) : p.chats;
      if (query && !projectHit && !chats.length) continue;
      shown++;
      const wrap = el('div', 'proj');
      const head = el('button', 'proj-name' + (p.id === S.project ? ' on' : ''));
      head.type = 'button';
      head.append(icon(p.id === S.project ? 'folderOpen' : 'folder'), el('span', null, p.name));
      head.addEventListener('click', () => {
        S.project = p.id;
        S.chat = null;
        S.data = null;
        S.v = 0;
        closeDrawer();
        renderDrawer();
        renderTop();
        renderChat();
      });
      wrap.append(head);
      if (!chats.length) wrap.append(el('div', 'muted', t('noChats')));
      for (const c of query ? chats : chats.slice(0, 40)) {
        const line = el('div', 'chat-line');
        const row = el('button', 'chat-row' + (c.id === S.chat && p.id === S.project ? ' on' : ''));
        row.type = 'button';
        if (c.phase !== 'draft') row.append(el('i', 'dot'));
        row.append(el('span', null, c.title || t('newChat')), el('small', null, relative(c.updated)));
        row.addEventListener('click', () => openChat(p.id, c.id));
        const more = el('button', 'chat-more');
        more.type = 'button';
        more.setAttribute('aria-label', t('chatOptions'));
        more.append(icon('more'));
        more.addEventListener('click', (e) => {
          e.stopPropagation();
          chatMenu(p.id, c);
        });
        line.append(row, more);
        wrap.append(line);
      }
      nav.append(wrap);
    }
    if (query && !shown) nav.append(el('div', 'muted', t('noResults')));
  }

  // ---------- bottom sheets: chat options, rename, delete ----------
  function sheet(build) {
    const wrap = el('div', 'sheet-wrap');
    const box = el('div', 'sheet');
    box.setAttribute('role', 'dialog');
    box.setAttribute('aria-modal', 'true');
    wrap.append(box);
    const close = () => {
      wrap.remove();
      document.removeEventListener('keydown', onKey);
    };
    const onKey = (e) => { if (e.key === 'Escape') close(); };
    wrap.addEventListener('click', (e) => { if (e.target === wrap) close(); });
    document.addEventListener('keydown', onKey);
    build(box, close);
    document.body.append(wrap);
    return close;
  }
  function menuItem(label, ic, danger, onClick) {
    const b = el('button', 'menu-item' + (danger ? ' danger' : ''));
    b.type = 'button';
    b.append(icon(ic), el('span', null, label));
    b.addEventListener('click', onClick);
    return b;
  }
  function showReaInfo() {
    closeDrawer();
    sheet((box, close) => {
      box.classList.add('rea-info');
      const steps = el('ol');
      for (const key of ['reaChooseStep', 'reaAskStep', 'reaResultStep']) steps.append(el('li', null, t(key)));
      box.append(el('h3', null, 'REA (Beta)'), el('p', 'rea-path', t('reaCredit')), steps, el('p', null, t('reaLimit')));
      const choose = el('button', 'btn-primary', t('reaChoose'));
      choose.type = 'button';
      choose.addEventListener('click', () => { close(); openReaPicker('/workspace'); });
      box.append(choose);
    });
  }
  function reaCommandTarget(draft) {
    const match = draft.trim().match(/^(@rea +"\/workspace\/[^"\r\n]+") +\/(?:dependencies|ipa\s+[a-fA-F0-9]{16}|overlays|addr\s+0x[\da-fA-F]+|js\s+\S+|dex\s+\d+(?:\s+classes\d*\.dex)?|method\s+\S+(?:\s+\/page\s+\d+(?:\s+classes\d*\.dex)?|\s+\/batch\s+classes\d*\.dex)?)$/);
    return match && match[1];
  }
  function insertReaTarget(draft, path) {
    const target = reaCommandTarget(draft);
    if (target) return target === '@rea "' + path + '"' ? draft : '@rea "' + path + '" ';
    const hasRea = draft.split(/\s+/).some((word) => word.toLowerCase() === '@rea');
    if (hasRea) {
      const pattern = /(?:"(\/workspace\/[^"\r\n]+)"|`(\/workspace\/[^`\r\n]+)`|(\/workspace\/[^\s"`]+))/gi;
      const iterator = draft.matchAll(pattern);
      const matches = [iterator.next().value, iterator.next().value].filter(Boolean);
      if (matches.length === 1) {
        const match = matches[0];
        const length = match[3] ? match[0].replace(/[,;:)]+$/, '').length : match[0].length;
        const end = match.index + length;
        return draft.slice(0, match.index) + '"' + path + '"' + draft.slice(end) + (end === draft.length ? ' ' : '');
      }
    }
    const separator = draft.trim() && !/\s$/.test(draft) ? ' ' : '';
    return draft + separator + (hasRea ? '' : '@rea ') + '"' + path + '" ';
  }
  function openReaPicker(initialPath) {
    if (!S.project) { toast(t('pickProject')); return; }
    sheet((box, close) => {
      const title = el('h3', null, t('reaChoose'));
      const pathLabel = el('div', 'rea-path');
      const filter = el('input');
      filter.type = 'search'; filter.placeholder = t('searchFiles');
      filter.setAttribute('aria-label', t('searchFiles'));
      box.classList.add('rea-picker');
      const hint = el('div', 'rea-path');
      hint.setAttribute('aria-live', 'polite');
      const platform = el('select', 'rea-platform');
      platform.setAttribute('aria-label', t('reaFormat'));
      const all = el('option', null, t('reaAllFiles'));
      all.value = '';
      platform.append(all);
      let selected = '';
      const list = el('div', 'rea-files');
      let current = initialPath;
      let entries = [];
      let parent = null;
      let truncated = false;
      let initial;
      let timer;
      const project = S.project;
      let generation = 0;
      function render() {
        list.replaceChildren();
        if (parent) {
          const up = el('button', 'rea-file', '↑  ' + t('reaUp'));
          up.type = 'button'; up.addEventListener('click', () => load(parent)); list.append(up);
        }
        const query = filter.value.toLowerCase();
        const matches = entries.filter((entry) => entry.name.toLowerCase().includes(query));
        for (const entry of matches) {
          const row = el('button', 'rea-file', (entry.directory ? '▸  ' : '▧  ') + entry.name);
          row.type = 'button';
          const select = () => {
            if (/["\r\n]/.test(entry.path)) return toast(t('reaBadName'));
            input.value = insertReaTarget(input.value, entry.path);
            close(); autosize(); input.focus();
          };
          row.addEventListener('click', entry.directory ? () => load(entry.path) : select);
          list.append(row);
          if (entry.directory && /\.app$/i.test(entry.name)) {
            const inspect = el('button', 'rea-file', t('reaInspectApp') + ' · ' + entry.name);
            inspect.type = 'button';
            inspect.addEventListener('click', select);
            list.append(inspect);
          }
        }
        if (!matches.length) list.append(el('p', 'muted', t(query || selected ? 'reaNoMatch' : 'reaEmpty')));
        if (truncated) list.append(el('p', 'muted', t('reaMore')));
      }
      async function load(path, query = '') {
        clearTimeout(timer);
        const requested = ++generation;
        if (!box.isConnected || project !== S.project) return;
        if (!query) filter.disabled = true;
        list.replaceChildren();
        try {
          platform.disabled = true;
          const data = await api('/api/rea-files', { project, path, query, filter: platform.value });
          if (requested !== generation || !box.isConnected || project !== S.project) return;
          if (!initial) {
            for (const [name, extensions] of data.filters || []) {
              const option = el('option', null, name + ' · ' + extensions.join(', '));
              option.value = name;
              platform.append(option);
            }
          }
          hint.textContent = data.hint?.[es ? 0 : 1] || '';
          selected = platform.value;
          if (!query) initial = data;
          current = data.path; entries = data.entries || []; parent = data.parent; truncated = data.truncated;
          pathLabel.textContent = current; filter.value = query; render();
        } catch (err) {
          if (requested === generation && box.isConnected) {
            platform.value = selected;
            if (initial && !query) render();
            toast(err.message);
          }
        } finally {
          if (requested === generation) filter.disabled = platform.disabled = false;
        }
      }
      filter.addEventListener('input', () => {
        if (!initial) return;
        platform.disabled = false;
        clearTimeout(timer);
        generation++;
        const query = filter.value;
        if (!initial.truncated || !query) {
          entries = initial.entries;
          truncated = initial.truncated;
          return render();
        }
        list.replaceChildren();
        timer = setTimeout(() => load(current, query), 220);
      });
      platform.addEventListener('change', async () => {
        const query = filter.value;
        await load(current);
        if (query && box.isConnected && project === S.project && !filter.disabled) {
          filter.value = query;
          filter.dispatchEvent(new Event('input'));
        }
      });
      box.append(title, pathLabel, platform, hint, filter, list);
      queueMicrotask(() => load(current));
    });
  }
  $('tools-btn').addEventListener('click', showReaInfo);
  $('tools-chip').addEventListener('click', (e) => {
    e.stopPropagation();
    const open = $('tools-menu').hidden;
    closePopovers();
    $('tools-menu').hidden = !open;
    $('tools-chip').setAttribute('aria-expanded', String(open));
  });
  $('rea-choose').addEventListener('click', () => { closePopovers(); openReaPicker('/workspace'); });
  function chatMenu(project, chat) {
    sheet((box, close) => {
      box.append(
        el('h3', null, chat.title || t('newChat')),
        menuItem(t('rename'), 'pencil', false, () => { close(); renameChat(project, chat); }),
        menuItem(t('remove'), 'trash', true, () => { close(); deleteChat(project, chat); }),
      );
    });
  }
  function renameChat(project, chat) {
    sheet((box, close) => {
      const field = el('input');
      field.value = chat.title || '';
      field.maxLength = 120;
      field.setAttribute('aria-label', t('renameTitle'));
      const save = async () => {
        const text = field.value.trim();
        if (!text) return field.focus();
        try {
          await api('/api/rename-chat', { project, chat: chat.id, text });
          close();
          toast(t('renamed'));
          await loadState();
        } catch (err) { toast(err.message); }
      };
      field.addEventListener('keydown', (e) => { if (e.key === 'Enter') save(); });
      const acts = el('div', 'actions');
      acts.append(button(t('cancel'), null, '', close), button(t('save'), 'check', 'solid', save));
      box.append(el('h3', null, t('renameTitle')), field, acts);
      setTimeout(() => { field.focus(); field.select(); }, 60);
    });
  }
  function deleteChat(project, chat) {
    sheet((box, close) => {
      const acts = el('div', 'actions');
      acts.append(
        button(t('cancel'), null, '', close),
        button(t('remove'), 'trash', 'danger', async () => {
          try {
            await api('/api/delete-chat', { project, chat: chat.id });
            close();
            if (S.chat === chat.id) {
              S.chat = null;
              S.data = null;
              S.v = 0;
              renderChat();
            }
            toast(t('removed'));
            await loadState();
          } catch (err) { toast(err.message); }
        }),
      );
      box.append(el('h3', null, t('removeTitle')), el('p', null, t('removeText')), acts);
    });
  }
  async function openChat(project, chat) {
    S.project = project;
    S.chat = chat;
    S.v = 0;
    S.cardKey = null; // forces the cards to redraw, even to none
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
  $('search').addEventListener('input', (e) => {
    S.query = e.target.value;
    renderDrawer();
  });
  $('theme-btn').addEventListener('click', () => {
    const next = { auto: 'light', light: 'dark', dark: 'auto' }[themeMode()];
    localStorage.setItem('pwa-theme', next);
    applyTheme();
    toast(t({ auto: 'themeAuto', light: 'themeLight', dark: 'themeDark' }[next]));
  });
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
    forgetSessionKey();
    closeDrawer();
    showLogin();
  });
  function closePopovers() {
    $('access-menu').hidden = true;
    $('slash').hidden = true;
    $('tools-menu').hidden = true;
    $('tools-chip').setAttribute('aria-expanded', 'false');
    S.browse = false;
    $('access-btn').setAttribute('aria-expanded', 'false');
    $('skills-btn').setAttribute('aria-expanded', 'false');
  }
  $('access-btn').addEventListener('click', (e) => {
    e.stopPropagation();
    const open = $('access-menu').hidden;
    closePopovers();
    $('access-menu').hidden = !open;
    $('access-btn').setAttribute('aria-expanded', String(open));
  });
  $('skills-btn').addEventListener('click', (e) => {
    e.stopPropagation();
    const open = $('slash').hidden;
    closePopovers();
    if (!open) return;
    S.browse = !slashQuery(input.value);
    S.slashIndex = 0;
    $('skills-btn').setAttribute('aria-expanded', 'true');
    updateSlash();
  });
  document.addEventListener('click', (e) => {
    const inside = (id) => $(id).contains(e.target);
    if (!inside('access-menu') && !inside('access-btn')) {
      $('access-menu').hidden = true;
      $('access-btn').setAttribute('aria-expanded', 'false');
    }
    if (!inside('tools-menu') && !inside('tools-chip')) {
      $('tools-menu').hidden = true;
      $('tools-chip').setAttribute('aria-expanded', 'false');
    }
    if (!inside('slash') && !inside('skills-btn') && e.target !== $('input')) {
      $('slash').hidden = true;
      S.browse = false;
      $('skills-btn').setAttribute('aria-expanded', 'false');
    }
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && (!$('access-menu').hidden || !$('slash').hidden || !$('tools-menu').hidden)) closePopovers();
  });
  document.querySelectorAll('#access-menu button').forEach((b) => b.addEventListener('click', async () => {
    closePopovers();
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
  let historyBefore = null;
  let chatGeneration = 0;
  let changingPage = false;
  async function loadChat(force, before = force ? null : historyBefore) {
    if (!S.project || !S.chat) return renderChat();
    if (!force && changingPage) return;
    const project = S.project, chat = S.chat;
    const generation = ++chatGeneration;
    changingPage = force;
    let data;
    try {
      data = await api('/api/chat', { project, chat, before, v: force ? 0 : S.v });
    } finally {
      if (generation === chatGeneration) changingPage = false;
    }
    if (generation !== chatGeneration || project !== S.project || chat !== S.chat || data.unchanged) return;
    historyBefore = data.history_end < data.history_total ? data.history_end : null;
    const stick = historyBefore === null && (force || nearBottom());
    S.v = data.v;
    S.data = data;
    renderChat();
    if (stick || force) requestAnimationFrame(() => {
      if (generation !== chatGeneration) return;
      if (stick) toBottom();
      else $('timeline').scrollTop = 0;
    });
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

  function historyNavigation(msgs, data) {
    const {history_start: start, history_end: end, history_total: total} = data;
    if (!start && !(end < total)) return;
    const nav = el('div', 'history-nav');
    const add = (key, before) => {
      const link = el('button', 'chip', t(key));
      link.type = 'button';
      link.addEventListener('click', () => loadChat(true, before).catch(err => toast(err.message)));
      nav.append(link);
    };
    if (start) add('olderMessages', start);
    nav.append(el('span', 'muted', (start + 1) + '–' + end + ' / ' + total));
    if (end < total) {
      const next = end + data.history_size;
      if (next < total) add('newerMessages', next);
      add('latestMessages', null);
    }
    msgs.append(nav);
  }

  function reportPager(meta, output) {
    const project = S.project, chat = S.chat;
    const nav = el('nav', 'rea-pages');
    nav.setAttribute('aria-label', t('reaPage'));
    const prev = el('button', 'chip', t('reaPagePrev'));
    const next = el('button', 'chip', t('reaPageNext'));
    const count = el('span');
    count.setAttribute('aria-live', 'polite');
    prev.type = next.type = 'button';
    let page = 0;
    function refresh() {
      prev.disabled = page === 0;
      next.disabled = page + 1 >= meta.pages;
      count.textContent = (page + 1) + ' / ' + meta.pages;
    }
    async function load(target) {
      if (target < 0 || target >= meta.pages || (prev.disabled && next.disabled)) return;
      prev.disabled = next.disabled = true;
      try {
        const data = await api('/api/rea-page', { project, chat, index: meta.index, version: meta.version, page: target });
        if (!nav.isConnected || S.project !== project || S.chat !== chat) return;
        output.textContent = data.content;
        output.scrollTop = output.scrollLeft = 0;
        page = target;
      } catch (error) {
        if (nav.isConnected) toast(error.message);
      } finally { refresh(); }
    }
    prev.addEventListener('click', () => load(page - 1));
    next.addEventListener('click', () => load(page + 1));
    nav.append(prev, count, next);
    refresh();
    return nav;
  }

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
    historyNavigation(msgs, d);
    for (const m of d.messages) {
      if (m.role === 'user') {
        msgs.append(el('div', 'msg user', m.content));
      } else if (m.role === 'assistant') {
        const box = el('div', 'msg assistant');
        markdown(m.content, box);
        msgs.append(box);
      } else if (m.changes) {
        // An edit: which files changed, how much, and the change itself.
        const patch = parsePatch(m.changes);
        const det = el('details', 'tool');
        const sum = el('summary');
        const names = patch.files.map((f) => f.path.split('/').pop()).join(', ');
        const counts = el('span', 'counts');
        counts.append(el('b', 'plus', '+' + patch.added), el('b', 'minus', '−' + patch.removed));
        sum.append(icon('pencil'), el('span', null, t('apply_patch') + ' · ' + names), counts);
        det.append(sum, diffView(m.changes));
        msgs.append(det);
      } else {
        if (m.method_view) {
          const view = m.method_view;
          const panel = el('section', 'rea-preview');
          const row = el('div', 'rea-preview-head');
          const kind = t(view.kind);
          row.append(el('span', 'muted', kind + (view.partial ? ' · ' + t('reaPartial') : '')));
          row.append(button(t('reaCopy'), 'copy', '', async () => toast((await copyText(view.text)) ? t('copied') : t('copyFail'))));
          panel.append(el('strong', null, view.title));
          if (view.references) panel.append(el('div', 'muted rea-references', t('reaReferences') + '\n' + view.references));
          if (view.register_code) {
            const heading = el('div', 'rea-preview-head');
            heading.append(el('span', 'muted', t('reaRegisters')));
            heading.append(button(t('reaCopy'), 'copy', '', async () => toast((await copyText(view.register_code)) ? t('copied') : t('copyFail'))));
            panel.append(heading, el('pre', null, view.register_code));
          }
          panel.append(row, el('pre', null, view.text));
          msgs.append(panel);
        }
        const det = el('details', 'tool' + (m.failed ? ' failed' : ''));
        const sum = el('summary');
        const first = (m.content.split('\n')[0] || '').slice(0, 120);
        const inspection = ['inspect_binary', 'inspect_javascript', 'search_binary_strings'].includes(m.name);
        const reportTitle = inspection && !m.failed && m.content.trimStart().startsWith('{')
          ? t('reaTechnicalReport') : (T[m.name] ? t(m.name) : m.name) + ' · ' + first;
        sum.append(icon(TOOL_ICON[m.name] || 'wrench'), el('span', null, reportTitle));
        const output = el('pre', null, m.content);
        det.append(sum);
        if (m.report_page) det.append(reportPager(m.report_page, output));
        det.append(output);
        const methods = m.method_view?.kind === 'reaAssembly' ? m.method_view.targets : m.methods;
        if (methods?.length) {
          const choices = el('div', 'rea-files');
          const uses = {previous_refs:'reaPrevUses', next_refs:'reaNextUses', call:'reaCall', construct:'reaConstruct', reference:'reaUsage', write:'reaWrite', read_write:'reaReadWrite', declaration:'reaBack'};
          choices.append(el('div', 'muted', t(methods[0].kind === 'bundle_executable' ? 'reaExecutable' : uses[methods[0].kind] ? 'reaReferences' : methods[0].kind?.endsWith('_excerpt') ? 'reaSource' : m.name === 'inspect_javascript' ? 'reaDeclarations' : m.method_view?.kind === 'reaAssembly' ? 'reaAddresses' : 'reaMethods')));
          for (const method of methods) {
            const prefix = uses[method.kind] ? t(uses[method.kind]) : method.kind === 'previous_excerpt' ? t('reaPrevExcerpt')
              : method.kind === 'next_excerpt' ? t('reaNextExcerpt')
              : method.kind === 'dex_batch' ? t('reaDexBatch')
              : method.kind === 'dex_caller' ? t('reaDexCaller')
              : method.kind === 'dex_call' ? t('reaDexCall')
              : method.kind === 'launcher' ? t('reaLauncher')
              : method.kind === 'module' ? t('reaModule') : method.kind === 'browse' ? t('reaBrowse') : method.kind === 'next' ? t('reaNext') : method.kind === 'pending' ? t('reaPending') : '';
            const label = method.kind === 'address' ? `${t('reaOpenBlock')} ${method.label}`
              : [prefix, method.label].filter(Boolean).join(' · ');
            const button = el('button', 'rea-file', label);
            button.type = 'button';
            button.title = method.command.trim();
            button.addEventListener('click', () => {
              if (input.value.trim()) return toast(t('reaDraft'));
              input.value = method.command;
              autosize();
              input.focus();
              input.setSelectionRange(input.value.length, input.value.length);
              toast(t('reaOpenSelection'));
            });
            choices.append(button);
          }
          msgs.append(choices);
        }
        msgs.append(det);
      }
    }
    if (d.history_end < d.history_total) historyNavigation(msgs, d);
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
    else if (key) cards.append(promptCard(d.pending_prompt, d.pending_kind === 'results'));
  }

  function cardHead(label, detail) {
    const head = el('div', 'card-head');
    const left = el('span', 'micro');
    left.append(el('b', null, label));
    if (detail) left.append(' · ' + detail);
    head.append(left);
    return head;
  }

  function promptCard(prompt, results) {
    const card = el('div', 'card');
    const head = cardHead(results ? t('resultsReady') : t('promptReady'), t('promptSize', { n: prompt.length.toLocaleString() }));
    const view = el('div', 'prompt-view', prompt);
    view.hidden = !S.promptOpen;
    const toggle = el('button', 'micro', S.promptOpen ? t('hide') : t('view'));
    toggle.type = 'button';
    toggle.addEventListener('click', () => {
      S.promptOpen = !S.promptOpen;
      view.hidden = !S.promptOpen;
      toggle.textContent = S.promptOpen ? t('hide') : t('view');
    });
    head.append(toggle);
    const copy = el('div', 'actions');
    copy.append(button(results ? t('copyResults') : t('copy'), 'copy', 'solid', async () => toast((await copyText(prompt)) ? t('copied') : t('copyFail'))));
    const body = el('div', 'card-body');
    const label = el('label', 'micro field-label', t('replyLabel'));
    const area = el('textarea', 'reply-box');
    area.id = 'reply-' + S.chat;
    label.htmlFor = area.id;
    area.placeholder = t('replyHint');
    area.value = S.reply;
    area.addEventListener('input', () => { S.reply = area.value; });
    body.append(view, label, area);
    const replyActions = el('div', 'actions');
    replyActions.append(
      button(t('process'), 'reply', 'solid', async (e) => {
        const text = area.value.trim();
        if (!text) return area.focus();
        const b = e.currentTarget;
        b.disabled = true;
        try {
          await api('/api/reply', { project: S.project, chat: S.chat, text });
          S.reply = '';
          S.cardKey = null; // forces the cards to redraw, even to none
          toast(t('processed'));
          await loadChat(true);
          loadState().catch(() => {});
        } catch (err) {
          toast(err.message);
          S.cardKey = null; // forces the cards to redraw, even to none
          loadChat(true).catch(() => {});
        } finally { b.disabled = false; }
      }),
      button(t('paste'), 'clip', '', async () => {
        // Some phones ask for permission or do not allow reading the clipboard.
        let text = '';
        try { text = navigator.clipboard ? await navigator.clipboard.readText() : ''; } catch { text = null; }
        if (text === null || (text === '' && !navigator.clipboard)) {
          toast(t('pasteManual'));
          area.focus();
          return;
        }
        if (!text.trim()) return toast(t('clipboardEmpty'));
        area.value = text;
        S.reply = text;
      }),
      button(t('cancelTurn'), 'x', 'danger', async () => {
        try {
          await api('/api/cancel', { project: S.project, chat: S.chat });
          S.reply = '';
          await loadChat(true);
        } catch (err) { toast(err.message); }
      }),
    );
    card.append(head, copy, body, replyActions);
    return card;
  }

  // The files in a patch (*** Add/Update/Delete File) and its added and removed lines.
  function parsePatch(text) {
    const files = [];
    let added = 0;
    let removed = 0;
    for (const line of text.split('\n')) {
      const head = line.match(/^\*\*\* (Add|Update|Delete) File: (.+)$/);
      if (head) files.push({ kind: head[1], path: head[2].trim() });
      else if (line.startsWith('+') && !line.startsWith('+++')) added++;
      else if (line.startsWith('-') && !line.startsWith('---')) removed++;
    }
    return { files, added, removed };
  }
  function diffView(text) {
    const box = el('div', 'diff');
    const lines = text.split('\n');
    if (!/^\*\*\* (Begin Patch|(Add|Update|Delete) File:)/m.test(text)) {
      // Not a patch (a command, a plan): show it as it is.
      for (const line of lines.slice(0, 400)) box.append(el('div', '', line || ' '));
      return box;
    }
    let count = 0;
    for (const line of lines) {
      if (count++ > 1500) break;
      if (/^\*\*\* (Begin|End) Patch/.test(line)) continue;
      const head = line.match(/^\*\*\* (Add|Update|Delete) File: (.+)$/);
      if (head) {
        const file = el('div', 'file');
        file.append(icon('file'), el('span', null, head[2].trim()), el('em', null, t({ Add: 'added', Update: 'updated', Delete: 'deleted' }[head[1]])));
        box.append(file);
        continue;
      }
      const cls = line.startsWith('***') || line.startsWith('@@') ? 'meta' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : '';
      box.append(el('div', cls, line || ' '));
    }
    return box;
  }

  function reviewCard(review) {
    const card = el('div', 'card');
    const waiting = review.steps.filter((s) => s.state === 'approval').length;
    card.append(cardHead(waiting ? t('wantsChanges') : t('running'), waiting ? t('pending', { n: waiting }) : ''));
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
          button(t('approve'), 'check', 'solid', () => act('/api/decide', { index: s.index, approve: true })),
          button(t('skip'), 'x', '', () => act('/api/decide', { index: s.index, approve: false })),
        );
        step.append(acts);
      }
      if (s.state === 'done' && s.result) step.append(el('div', 'step-result', s.result));
      card.append(step);
    }
    if (waiting > 1) {
      const all = el('div', 'actions');
      all.append(button(t('approveAll'), 'check', 'solid', () => act('/api/approve-all', {})));
      card.append(all);
    }
    return card;
  }

  async function act(path, extra) {
    try {
      await api(path, Object.assign({ project: S.project, chat: S.chat }, extra));
      S.cardKey = null; // forces the cards to redraw, even to none
      await loadChat(true);
    } catch (err) { toast(err.message); }
  }

  // ---------- composer and slash skills ----------
  const input = $('input');
  const fine = window.matchMedia('(pointer: fine)').matches;
  function updateReaSuggestions() {
    const row = $('rea-suggestions');
    const selected = reaCommandTarget(input.value);
    row.hidden = !selected && !/^@rea +"\/workspace\/[^"\r\n]+"$/.test(input.value.trim());
    row.replaceChildren();
    if (row.hidden) return;
    const change = el('button', 'chip', t('reaChangeFile'));
    change.type = 'button';
    change.addEventListener('click', () => openReaPicker('/workspace'));
    row.append(change);
    if (selected) {
      const clear = el('button', 'chip', t('reaClearCommand'));
      clear.type = 'button';
      clear.addEventListener('click', () => {
        input.value = selected + ' ';
        autosize();
        input.focus();
      });
      row.append(clear);
      return;
    }
    const options = [];
    const target = input.value.trimEnd();
    if (/\.(exe|dll|so|elf|dylib|macho)"$/i.test(target) || /\/[^/."]+"$/.test(target)) options.push(['reaDeps', '/dependencies']);
    if (/\.(apk|dex)"$/i.test(target)) options.push(['reaListMethods', '/method *']);
    if (/\.apk"$/i.test(target)) options.push(['reaOverlayList', '/overlays']);
    options.push(['reaSummary'], ['reaEntry'], ['reaStorage']);
    for (const [key, command] of options) {
      const option = el('button', 'chip', t(key));
      option.type = 'button';
      option.title = t(key + 'Prompt');
      option.addEventListener('click', () => {
        input.value = input.value.trimEnd() + ' ' + (command || option.title);
        if (command) toast(option.title);
        autosize();
        input.focus();
        if (command === '/method *') {
          input.setSelectionRange(input.value.length - 1, input.value.length);
        }
      });
      row.append(option);
    }
  }
  function autosize() {
    updateReaSuggestions();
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
  function reaQuery(text) {
    const match = text.match(/(^|\s)(@[^\s]*)$/);
    if (!match || !'rea'.startsWith(match[2].slice(1).toLowerCase())) return null;
    return { start: text.length - match[2].length, query: match[2].slice(1).toLowerCase() };
  }
  async function updateSlash() {
    const rea = !S.browse && reaQuery(input.value);
    const q = rea || (S.browse ? { start: 0, query: '' } : slashQuery(input.value));
    const box = $('slash');
    if (!q) {
      box.hidden = true;
      return;
    }
    let list;
    if (rea) list = [{ name: '@rea', description: t('reaHint') }];
    else { try { list = await skills(); } catch (err) { toast(err.message); return; } }
    if (!S.browse && (rea ? reaQuery(input.value)?.query : slashQuery(input.value)?.query) !== q.query) return;
    S.slash = list
      .filter((s) => rea || !q.query || s.name.toLowerCase().includes(q.query) || s.description.toLowerCase().includes(q.query))
      .sort((a, b) => Number(!a.name.toLowerCase().startsWith(q.query)) - Number(!b.name.toLowerCase().startsWith(q.query)) || a.name.localeCompare(b.name));
    S.slashIndex = Math.min(S.slashIndex, Math.max(0, S.slash.length - 1));
    const title = el('div', 'micro pop-title');
    title.append(el('span', null, t(rea ? 'tools' : 'skills')), el('span', null, t('count', { n: S.slash.length })));
    $('access-menu').hidden = true;
    box.replaceChildren(title);
    if (!S.slash.length) box.append(el('div', 'muted', t('noSkills')));
    S.slash.forEach((s, i) => {
      const b = el('button', i === S.slashIndex ? 'on' : '');
      b.type = 'button';
      b.setAttribute('role', 'option');
      b.append(el('b', null, s.name.startsWith('@') ? s.name : '/' + s.name), el('small', null, s.description));
      b.addEventListener('click', () => pickSkill(i));
      box.append(b);
    });
    box.hidden = false;
  }
  function pickSkill(i) {
    const s = S.slash[i];
    if (!s) return;
    const q = s.name === '@rea' ? reaQuery(input.value) : slashQuery(input.value);
    const name = s.name.startsWith('@') ? s.name : '/' + s.name;
    if (S.browse || !q) input.value = name + ' ' + input.value.trimStart();
    else input.value = input.value.slice(0, q.start) + name + ' ';
    closePopovers();
    S.slashIndex = 0;
    autosize();
    if (name === '@rea' && S.project) return openReaPicker('/workspace');
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }
  input.addEventListener('input', () => {
    S.slashIndex = 0;
    S.browse = false;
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
      S.cardKey = null; // forces the cards to redraw, even to none
      S.reply = '';
      const copied = r.prompt ? await copyText(r.prompt) : false;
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
  // The launch animation plays once per visit, like the desktop app.
  const started = Date.now();
  const played = sessionStorage.getItem('intro') === '1';
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const introMs = played || reduced ? 0 : 2350;
  if (introMs) {
    sessionStorage.setItem('intro', '1');
    $('boot').classList.add('play');
  }
  (async () => {
    let signedIn = false;
    try {
      await api('/api/session');
      // A session without its key (a cleared browser) cannot talk to the app.
      signedIn = !!localStorage.getItem('pwa-key');
    } catch { signedIn = false; }
    await new Promise((r) => setTimeout(r, Math.max(0, introMs - (Date.now() - started))));
    $('boot').classList.add('done');
    if (signedIn) showApp().catch((err) => toast(err.message));
    else showLogin();
  })();
})();

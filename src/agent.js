// domlite — agent injecté dans chaque document, avant les scripts de la page.
// Rôles : index sémantique des éléments interactifs, détection des changements
// (MutationObserver), actions directes sans souris, attentes événementielles.
(() => {
  'use strict';
  const W = window;
  if (W.__domlite) return;
  const D = document;
  const oPN = performance.now.bind(performance);
  const oDN = Date.now;
  const now = () => oPN();
  const TOP = W === W.top;
  const oAdd = EventTarget.prototype.addEventListener;
  const listen = (t, ev, fn, o) => oAdd.call(t, ev, fn, o);
  const oST = W.setTimeout.bind(W);
  const oRAF0 = W.requestAnimationFrame.bind(W);
  const oCT = W.clearTimeout.bind(W);
  const DOC_ID = Math.random().toString(36).slice(2, 10);
  let TRACE = false;

  // ---------------------------------------------------------------- hooks précoces
  // Éléments qui reçoivent un écouteur de clic (div cliquables des SPA).
  const CLICKY = new Set(['click', 'mousedown', 'pointerdown', 'mouseup', 'pointerup', 'touchstart']);
  const tracked = new WeakSet();
  let clickRefs = [];
  try {
    EventTarget.prototype.addEventListener = function (type, fn, opts) {
      try {
        if (CLICKY.has(type) && this && this.nodeType === 1 && !tracked.has(this)) {
          const tag = this.tagName;
          if (tag !== 'HTML' && tag !== 'BODY') { tracked.add(this); clickRefs.push(new WeakRef(this)); }
        }
      } catch (_) {}
      return oAdd.call(this, type, fn, opts);
    };
  } catch (_) {}

  // Shadow roots, y compris fermés.
  let shadowRefs = [];
  const knownRoots = new WeakSet();
  const addRoot = (r) => { if (r && !knownRoots.has(r)) { knownRoots.add(r); shadowRefs.push(new WeakRef(r)); return true; } return false; };
  try {
    const oAttach = Element.prototype.attachShadow;
    Element.prototype.attachShadow = function (init) {
      const r = oAttach.call(this, init);
      addRoot(r);
      return r;
    };
  } catch (_) {}
  // Shadow DOM déclaratif (`<template shadowrootmode="open">`, rendu serveur : MDN, Lit SSR) : créé par
  // l'analyseur HTML, sans attachShadow. Un seul parcours par document, une fois l'analyse finie
  // (~10 ms pour 28 000 éléments) ; les racines trouvées restent connues si leur hôte est déplacé.
  let dsdDone = false;
  function findDsd() {
    if (dsdDone || D.readyState === 'loading') return;
    dsdDone = true;
    const walk = (root) => { for (const e of root.querySelectorAll('*')) { const sr = e.shadowRoot; if (sr) { addRoot(sr); walk(sr); } } };
    try { walk(D); } catch (_) {}
  }

  // Requêtes réseau en cours (fetch / XHR).
  const inflight = new Map();
  let reqSeq = 0;
  const netBegin = () => { const id = ++reqSeq; inflight.set(id, now()); return id; };
  // Requêtes lancées par une action (ou par ce qu'elle a déclenché) : seules leurs réponses font attendre le
  // rendu qui suit (lecture du corps, timer court). Le chargement d'une page (pubs, mesure d'audience) n'en fait
  // pas partie : sinon chaque `goto` attendait les timers de centaines de requêtes.
  let lastNetEnd = -1e9; // fin de la dernière requête d'une action
  const actResp = new WeakSet();
  const netEnd = (id, act) => { if (inflight.delete(id) && act) lastNetEnd = now(); };
  let oRespText = null; // Response.prototype.text d'origine
  try {
    const oFetch = W.fetch;
    if (oFetch) {
      W.fetch = function (...a) {
        const id = netBegin();
        const act = capture;
        try {
          const p = oFetch.apply(this, a);
          p.then((r) => {
            netEnd(id, act);
            if (act && r && typeof r === 'object') actResp.add(r);
            try {
              const ct = r.headers.get('content-type') || '';
              // Copie lue par l'agent avec la méthode d'origine : pas comptée comme lecture de la page.
              if (ct.includes('json')) { const c = r.clone(); (oRespText ? oRespText.call(c) : c.text()).then((b) => keepJson(r.url, r.status, b), () => {}); }
            } catch (_) {}
          }, () => netEnd(id));
          return p;
        }
        catch (e) { netEnd(id); throw e; }
      };
    }
    // Lecture du corps d'une réponse (`r.json()`, `r.text()`…) : une tâche à part, après la fin de fetch ;
    // comptée comme requête en cours, sinon settle pouvait rendre la main avant le rendu qui en dépend.
    const RP = W.Response && W.Response.prototype;
    if (RP) {
      for (const m of ['text', 'json', 'arrayBuffer', 'blob', 'formData', 'bytes']) {
        const o = RP[m];
        if (typeof o !== 'function') continue;
        if (m === 'text') oRespText = o;
        RP[m] = function () {
          const p = o.apply(this, arguments);
          if (!p || typeof p.then !== 'function' || !actResp.has(this)) return p;
          const id = netBegin();
          p.then(() => netEnd(id, true), () => netEnd(id, true));
          return p;
        };
      }
    }
    const XP = W.XMLHttpRequest && W.XMLHttpRequest.prototype;
    if (XP) {
      const oSend = XP.send;
      XP.send = function (...a) {
        const id = netBegin();
        const act = capture;
        listen(this, 'loadend', () => {
          netEnd(id, act);
          try {
            const ct = this.getResponseHeader('content-type') || '';
            if (ct.includes('json')) {
              const b = this.responseType === 'json' ? JSON.stringify(this.response) : (this.responseType === '' || this.responseType === 'text') ? this.responseText : '';
              keepJson(this.responseURL, this.status, b);
            }
          } catch (_) {}
        }, { once: true });
        return oSend.apply(this, a);
      };
    }
  } catch (_) {}
  // Réponses JSON reçues par la page (données déjà structurées : résultats, prix, listes…).
  const jsonLog = [];
  function keepJson(url, status, body) {
    if (!body || body.length > 2e6) return;
    let data;
    try { data = JSON.parse(body); } catch (_) { return; }
    jsonLog.push({ url: String(url).startsWith('data:') ? 'data:(inline)' : String(url).slice(0, 200), status, size: body.length, data, t: oDN() });
    if (jsonLog.length > 20) jsonLog.shift();
  }
  // Aperçu compact : tableaux réduits à 3 éléments, chaînes coupées, profondeur limitée.
  function summ(v, depth) {
    if (v === null || typeof v !== 'object') return typeof v === 'string' && v.length > 120 ? v.slice(0, 117) + '…' : v;
    if (depth > 4) return Array.isArray(v) ? `[…${v.length}]` : '{…}';
    if (Array.isArray(v)) { const a = v.slice(0, 3).map((x) => summ(x, depth + 1)); if (v.length > 3) a.push(`…+${v.length - 3}`); return a; }
    const o = {}; let k = 0;
    for (const key of Object.keys(v)) { if (k++ >= 25) { o['…'] = `+${Object.keys(v).length - 25} clés`; break; } o[key] = summ(v[key], depth + 1); }
    return o;
  }
  function net(o) {
    o = o || {};
    const f = (o.filter || '').toLowerCase();
    const items = jsonLog.filter((x) => !f || x.url.toLowerCase().includes(f));
    const max = +o.max || 3000;
    return items.slice(-(+o.last || 5)).map((x) => {
      let j = JSON.stringify(o.full ? x.data : summ(x.data, 0));
      if (j.length > max) j = j.slice(0, max) + '…';
      return { url: x.url, status: x.status, size: x.size, json: j };
    });
  }

  // Les requêtes de plus de 2 s (long-polling, websockets déguisés) sont ignorées.
  const netBusy = (t) => { for (const s of inflight.values()) if (t - s < 2000) return true; return false; };

  // Horloge de la page : un timer avancé (voir plus bas) fait comme si son délai s'était écoulé.
  // La page voit l'heure de son échéance, puis le temps reste figé jusqu'à ce que l'heure réelle la
  // rattrape : jamais en arrière, jamais plus en avance que le timer avancé (pas de dérive).
  let vt = 0;
  const pageNow = () => Math.max(oPN(), vt);
  const advance = (due) => { if (due > vt) vt = due; };
  try {
    performance.now = function () { return pageNow(); };
    // Avance de l'horloge (≥ 0) ajoutée à l'heure réelle : Date.now reste entier et ne recule jamais.
    let last = 0;
    // Avance arrondie au-dessus : `Date.now()` est arrondi en dessous ; arrondir l'avance au plus proche
    // pouvait montrer 399 ms écoulées à un timer de 400 ms (impossible dans un vrai navigateur), 2 % des fois.
    const dnow = () => { const v = oDN() + Math.ceil(pageNow() - oPN()); if (v > last) last = v; return last; };
    Date.now = function () { return dnow(); };
    const ODate = Date;
    W.Date = new Proxy(ODate, {
      construct(t, a, nt) { return Reflect.construct(t, a.length ? a : [dnow()], nt); },
      apply() { return new ODate(dnow()).toString(); },
    });
  } catch (_) {}

  // Timers courts créés pendant une action (rendu différé, debounce…).
  let capture = false;
  const timers = new Map();
  // Timers longs (1–30 s) créés par une action : laissés tels quels, sauf si un indicateur de
  // chargement est affiché et que c'est tout ce qui reste à attendre (voir settle).
  const slow = new Map();
  const ivals = new Map(); // setInterval d'une action → début
  try {
    // Un timer créé par le rappel d'un timer suivi est suivi aussi (debounce puis rendu), sur 3 niveaux
    // au plus : une boucle de scrutation (setTimeout qui se relance) n'est pas déroulée à vide.
    let gen = 0;
    const follow = (g, fn) => function () { const c = capture, g0 = gen; capture = true; gen = g; try { return fn.apply(this, arguments); } finally { capture = c; gen = g0; } };
    W.setTimeout = function (fn, ms, ...rest) {
      const d = +ms || 0;
      if (capture && gen < 3 && typeof fn === 'function') fn = follow(gen + 1, fn);
      if (capture && gen >= 3) return oST(fn, ms, ...rest);
      if (capture && typeof fn === 'function' && d > 1000 && d <= 30000) {
        const that = this;
        const id = oST(function () { slow.delete(id); return fn.apply(that, rest); }, ms);
        slow.set(id, { fn, rest, due: pageNow() + d });
        return id;
      }
      // Rendu différé juste après une réponse réseau (`fetch().then(… setTimeout(rendu, 50))`) : attendu à
      // son vrai délai, sans avance ni suivi des timers qu'il crée (une boucle d'animation ne bloque pas).
      if (!capture && typeof fn === 'function' && d <= 100 && now() - lastNetEnd < 100) {
        const id = oST(function () { timers.delete(id); return fn.apply(this, arguments); }, d, ...rest);
        timers.set(id, now() + d);
        return id;
      }
      if (!capture || typeof fn !== 'function' || d > 1000) return oST(fn, ms, ...rest);
      // Avance rapide : un timer court déclenché par une action part tout de suite.
      const due = pageNow() + d;
      const id = oST(function () { timers.delete(id); advance(due); return fn.apply(this, arguments); }, 0, ...rest);
      timers.set(id, now());
      return id;
    };
    W.clearTimeout = function (id) { timers.delete(id); slow.delete(id); return oCT(id); };
    // setInterval lancé par une action (progression, compte à rebours) : attendu à son vrai rythme jusqu'à ce
    // que la page l'arrête, 1 s au plus (au-delà : animation sans fin, carrousel).
    const oSI = W.setInterval.bind(W), oCI = W.clearInterval.bind(W);
    W.setInterval = function (fn, ms, ...rest) {
      const id = oSI(fn, ms, ...rest);
      if (capture && typeof fn === 'function' && (+ms || 0) <= 1000) ivals.set(id, now());
      return id;
    };
    W.clearInterval = function (id) { ivals.delete(id); return oCI(id); };
  } catch (_) {}

  // Travail lié au rendu : rappels requestAnimationFrame en attente, observateurs de géométrie.
  // Sans eux, attendre une frame n'apporte rien (settle démarre tout de suite).
  const rafs = new Set();
  let geoObs = false;
  try {
    const oRAF = W.requestAnimationFrame.bind(W), oCAF = W.cancelAnimationFrame.bind(W);
    W.requestAnimationFrame = function (fn) {
      const id = oRAF(function (ts) { rafs.delete(id); return fn.call(this, ts); });
      rafs.add(id);
      return id;
    };
    W.cancelAnimationFrame = function (id) { rafs.delete(id); return oCAF(id); };
    for (const C of [W.IntersectionObserver, W.ResizeObserver]) {
      if (!C) continue;
      const oObs = C.prototype.observe;
      C.prototype.observe = function (...a) { geoObs = true; return oObs.apply(this, a); };
    }
  } catch (_) {}

  // Animations et transitions coupées : l'interface est dans son état final immédiatement.
  const NO_MOTION = '*,*::before,*::after{transition-duration:0s!important;transition-delay:0s!important;' +
    'animation-duration:1ms!important;animation-delay:0s!important;animation-iteration-count:1!important;' +
    'scroll-behavior:auto!important;caret-color:auto}';
  const addNoMotion = () => {
    try { const st = D.createElement('style'); st.textContent = NO_MOTION; st.setAttribute('data-domlite', ''); (D.head || D.documentElement).appendChild(st); } catch (_) {}
  };
  if (D.documentElement) addNoMotion(); else listen(D, 'readystatechange', addNoMotion, { once: true });

  // Dialogues bloquants neutralisés, popups ramenées dans l'onglet.
  const dialogs = [];
  const say = (k, m) => { dialogs.push(k + ': ' + String(m ?? '').slice(0, 200)); };
  try {
    W.alert = (m) => { say('alert', m); };
    W.confirm = (m) => { say('confirm', m); return true; };
    W.prompt = (m, d) => { say('prompt', m); return d ?? ''; };
    if (TOP) {
      W.open = function (u) {
        if (u) { try { W.location.href = new URL(String(u), W.location.href).href; } catch (_) {} }
        return null;
      };
    }
  } catch (_) {}

  // Navigation déclenchée par une action (API Navigation, synchrone).
  let pendingNav = null;
  try {
    if (W.navigation) {
      listen(W.navigation, 'navigate', (e) => {
        if (!e.destination.sameDocument && !e.hashChange && !e.downloadRequest) pendingNav = e;
      });
    }
  } catch (_) {}
  let submitted = null;
  listen(D, 'submit', (e) => { submitted = e; }, true);
  // Un envoi de formulaire planifie sa navigation dans une tâche suivante : on la laisse démarrer.
  async function navAfter() {
    let u = navPending();
    if (!u && submitted && !submitted.defaultPrevented) {
      await new Promise((r) => oST(r, 0));
      u = navPending();
      if (!u) { await new Promise((r) => oST(r, 15)); u = navPending(); }
    }
    submitted = null;
    return u;
  }
  const navPending = () => {
    const e = pendingNav;
    if (!e || e.defaultPrevented) return null;
    if (W.navigation && W.navigation.transition) return null; // interceptée par un routeur SPA
    return e.destination.url;
  };

  // ---------------------------------------------------------------- mutations
  let dirty = true;
  let lastStruct = now();
  const ATTRS = ['class', 'style', 'hidden', 'disabled', 'readonly', 'inert', 'open', 'href', 'role', 'type',
    'value', 'checked', 'selected', 'placeholder', 'tabindex', 'contenteditable', 'aria-hidden', 'aria-expanded',
    'aria-checked', 'aria-selected', 'aria-pressed', 'aria-disabled', 'aria-label', 'aria-busy', 'id'];
  // Scripts et feuilles de style ajoutés à la page (modules chargés à la demande par un routeur SPA,
  // modules de Wikipédia…) : comptés comme des requêtes en cours jusqu'à leur `load` / `error`.
  const loadingRes = new WeakSet();
  const JS_TYPES = /^(|module|text\/javascript|application\/javascript)$/i;
  function trackRes(n) {
    if (loadingRes.has(n)) return;
    const tag = n.nodeName;
    if (tag === 'SCRIPT') { if (!n.src || n.noModule || !JS_TYPES.test(n.type || '')) return; }
    else if (tag === 'LINK') { if (!/\bstylesheet\b/i.test(n.rel || '') || !n.href || n.disabled) return; }
    else return;
    loadingRes.add(n);
    const id = netBegin();
    const end = () => netEnd(id);
    listen(n, 'load', end, { once: true });
    listen(n, 'error', end, { once: true });
  }
  // Nœuds jamais affichés : ajouter ou retirer un script (chargeur de modules, JSONP, traqueur qui réessaie
  // un script bloqué en boucle) ne change pas la page. Son chargement compte déjà comme une requête
  // (trackRes), et ce qu'il modifie ensuite dans la page est vu comme toute autre mutation.
  const silent = (n) => {
    const t = n.nodeName;
    return t === 'SCRIPT' || t === 'META' || t === 'NOSCRIPT' || t === 'TEMPLATE' || (t === 'LINK' && !/\bstylesheet\b/i.test(n.rel || ''));
  };
  const silentRec = (r) => {
    if (r.type !== 'childList') return false;
    for (const n of r.addedNodes) if (!silent(n)) return false;
    for (const n of r.removedNodes) if (!silent(n)) return false;
    return true;
  };
  let moCount = 0; // nombre de lots de mutations reçus (validité des caches)
  // Zones « vivantes » (horloge, compteur, animation, carrousel) : un nœud dont seuls le texte ou les attributs
  // changent, dans au moins LIVE lots de mutations sans pause de plus d'une seconde. Ses changements ne
  // retardent plus le calme (sinon `settle` allait jusqu'à sa limite) ; un ajout d'élément compte toujours.
  const LIVE = 8;
  const live = new WeakMap(); // nœud → [lots, dernier lot, dernier instant]
  let lastSolid = now();      // dernier changement hors zones vivantes
  const lightRec = (r) => {
    if (r.type !== 'childList') return true;
    for (const n of r.addedNodes) if (n.nodeType !== 3) return false;
    for (const n of r.removedNodes) if (n.nodeType !== 3) return false;
    return true;
  };
  const onRecs = (recs) => {
    moCount++;
    if (!consentDone) scheduleConsent();
    let st = false;
    for (const r of recs) {
      if (r.type === 'childList') for (const n of r.addedNodes) if (n.nodeName === 'SCRIPT' || n.nodeName === 'LINK') trackRes(n);
      if (silentRec(r)) continue;
      dirty = true;
      if (r.type === 'attributes' && r.attributeName === 'style') continue;
      const t = now();
      if (!st) { lastStruct = t; st = true; }
      if (!lightRec(r)) { lastSolid = t; continue; }
      const key = r.type === 'characterData' ? r.target.parentNode || r.target : r.target;
      let e = live.get(key);
      if (!e || t - e[2] > 1000) { e = [0, -1, t]; live.set(key, e); }
      if (e[1] !== moCount) { e[0]++; e[1] = moCount; }
      e[2] = t;
      if (e[0] < LIVE) lastSolid = t;
    }
  };
  const mo = new MutationObserver(onRecs);
  // Mutations faites mais pas encore livrées (même tâche) : traitées tout de suite.
  function flushMo() { const r = mo.takeRecords(); if (r.length) onRecs(r); }
  const watched = new WeakSet();
  const mark = () => { dirty = true; };
  function watch(root) {
    if (watched.has(root)) return;
    watched.add(root);
    try {
      mo.observe(root, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });
      listen(root, 'input', mark, true);
      listen(root, 'change', mark, true);
    } catch (_) {}
  }
  watch(D);
  listen(W, 'pageshow', (e) => { if (e.persisted) { reported = null; dirty = true; } });

  // ---------------------------------------------------------------- registre d'éléments
  const idOf = new WeakMap();
  const byId = new Map();
  let seq = 0;
  function idFor(el) {
    let id = idOf.get(el);
    if (!id) { id = ++seq; idOf.set(el, id); byId.set(id, new WeakRef(el)); }
    else if (!byId.has(id)) byId.set(id, new WeakRef(el));
    return id;
  }
  function get(id) {
    const r = byId.get(+id);
    const el = r && r.deref();
    if (!el || !el.isConnected) throw new Error(`élément [${id}] introuvable (obsolète ou inconnu)`);
    return el;
  }

  // ---------------------------------------------------------------- sémantique
  const ROLES = new Set(['button', 'link', 'checkbox', 'radio', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio',
    'option', 'switch', 'combobox', 'textbox', 'searchbox', 'slider', 'spinbutton', 'treeitem']);
  const SEL = ['a[href]', 'button', 'input:not([type=hidden])', 'select', 'textarea', 'summary',
    '[contenteditable=""]', '[contenteditable=true]', '[onclick]', '[tabindex]:not([tabindex="-1"])',
    ...[...ROLES].map((r) => `[role=${r}]`)].join(',');
  const CLICK_PARENT = 'a[href],button,[role=button],[role=link],[role=menuitem],[role=tab],[role=option],[role=treeitem]';
  const NATIVE = new Set(['A', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA']);
  const BTN_TYPES = new Set(['button', 'submit', 'reset', 'image']);
  const FORM_CTL = new Set(['INPUT', 'SELECT', 'TEXTAREA', 'BUTTON']);

  const norm = (s) => (s == null ? '' : String(s)).replace(/\s+/g, ' ').trim();
  const clip = (s, n) => (s.length > n ? s.slice(0, n - 1) + '…' : s);

  function roleOf(el) {
    const ar = el.getAttribute('role');
    switch (el.tagName) {
      case 'A': return ar && ROLES.has(ar) ? ar : 'link';
      case 'BUTTON': return ar && ROLES.has(ar) ? ar : 'button';
      case 'SELECT': return 'select';
      case 'TEXTAREA': return 'textarea';
      case 'SUMMARY': return 'summary';
      case 'INPUT': {
        const t = (el.type || 'text').toLowerCase();
        if (t === 'hidden') return null;
        if (BTN_TYPES.has(t)) return 'button';
        if (t === 'checkbox' || t === 'radio') return t;
        if (t === 'range') return 'slider';
        if (t === 'file') return 'file';
        return 'input';
      }
    }
    if (ar && ROLES.has(ar)) return ar;
    if (el.isContentEditable) return 'textbox';
    return 'clickable';
  }

  function hrefLabel(el) {
    try { const u = new URL(el.href); let p = u.pathname + u.search; try { p = decodeURIComponent(p); } catch (_) {} return clip(p, 60); } catch (_) { return ''; }
  }

  // Texte d'un <label> sans celui des contrôles qu'il contient (options d'un select…).
  function labelText(lab) {
    if (!lab.querySelector('select,textarea,input')) return lab.innerText;
    let s = '';
    for (const c of lab.childNodes) {
      if (c.nodeType === 3) s += c.textContent + ' ';
      else if (c.nodeType === 1 && !c.matches('select,textarea,input') && !c.querySelector('select,textarea,input')) s += c.innerText + ' ';
    }
    return s;
  }

  // Contexte pour distinguer des éléments au libellé identique (« Ajouter au panier » ×3).
  function contextOf(el, label) {
    let p = el.parentElement;
    for (let k = 0; p && k < 6; k++, p = p.parentElement) {
      const t = norm(p.innerText);
      if (t.length > label.length + 2) {
        const rest = norm(t.replace(label, ' '));
        return rest ? clip(rest, 50) : '';
      }
    }
    return '';
  }

  function slotText(n, depth) {
    if (depth > 6) return '';
    let t = '';
    for (const c of n.childNodes) {
      if (c.nodeType === 3) t += c.data;
      else if (c.nodeType !== 1) continue;
      else if (c.tagName === 'SLOT') {
        const a = c.assignedNodes({ flatten: true });
        for (const x of a.length ? a : c.childNodes) t += ' ' + (x.nodeType === 3 ? x.data : x.nodeType === 1 ? (x.innerText || slotText(x, depth + 1)) : '');
      } else if (c.tagName !== 'STYLE' && c.tagName !== 'SCRIPT') t += ' ' + slotText(c, depth + 1);
      if (t.length > 200) break;
    }
    return t;
  }
  function labelOf(el) {
    const tag = el.tagName;
    let s = el.getAttribute('aria-label');
    if (!s) {
      const lb = el.getAttribute('aria-labelledby');
      // Dans un shadow root, les id se cherchent dans la racine de l'élément, pas dans le document.
      const rt = el.getRootNode ? el.getRootNode() : el.ownerDocument;
      const byIdIn = (i) => (rt.getElementById ? rt.getElementById(i) : null) || el.ownerDocument.getElementById(i);
      if (lb) s = lb.split(/\s+/).map((i) => { const e = byIdIn(i); return e ? norm(e.innerText) || norm(slotText(e, 0)) || e.textContent : ''; }).join(' ');
    }
    if (!s && el.labels && el.labels.length) s = labelText(el.labels[0]);
    if (!s && (tag === 'INPUT' || tag === 'TEXTAREA')) {
      s = el.placeholder || el.getAttribute('aria-placeholder');
      const t = (el.type || '').toLowerCase();
      if (!s && BTN_TYPES.has(t)) s = el.value || (t === 'image' ? el.alt : t === 'submit' ? 'Envoyer' : '');
    }
    if (!s && tag !== 'SELECT' && tag !== 'INPUT' && tag !== 'TEXTAREA') s = el.innerText;
    // Chaque repli n'est essayé que si le libellé normalisé est encore vide (une seule normalisation par étape).
    s = norm(s);
    // Composant web : le texte est projeté par un <slot> (`<mdn-button>Exécuter</mdn-button>`) ; innerText
    // et textContent du bouton sont vides, le texte affiché est celui des nœuds assignés au slot.
    if (!s && el.querySelector && el.querySelector('slot')) s = norm(slotText(el, 0));
    if (!s) s = norm(el.getAttribute('title') || el.getAttribute('alt'));
    if (!s && el.querySelector) {
      const g = el.querySelector('img[alt],svg[aria-label],[title]');
      if (g) s = norm(g.getAttribute('alt') || g.getAttribute('aria-label') || g.getAttribute('title'));
    }
    // Case / bouton radio sans libellé associé : le texte de son conteneur (« Acheter du pain »).
    if (!s && tag === 'INPUT' && (el.type === 'checkbox' || el.type === 'radio') && el.parentElement) {
      const t = norm(el.parentElement.innerText);
      if (t && t.length <= 80) s = t;
    }
    if (!s) s = norm(el.getAttribute('name') || el.id || '');
    if (!s && tag === 'A') s = norm(hrefLabel(el));
    return clip(s, 80);
  }

  let shownEl = null, shownRect = null; // dernier rectangle mesuré par shown (réutilisé par collect)
  function shown(el) {
    if (el.checkVisibility && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return false;
    const r = el.getBoundingClientRect();
    shownEl = el; shownRect = r;
    if (r.width < 2 || r.height < 2) return false; // sr-only, éléments repliés
    if (r.right <= 0) return false; // « skip links » rejetés hors écran
    return true;
  }
  function visible(el, role) {
    if (shown(el)) return true;
    // Cases à cocher / fichiers stylés : l'input natif est caché, le <label> est visible.
    if (role === 'checkbox' || role === 'radio' || role === 'file' || role === 'input') {
      const L = el.labels;
      if (L) for (const l of L) if (shown(l)) return true;
      // Case transparente posée sur un dessin CSS (opacity: 0) : elle reçoit bien les clics.
      if (el.checkVisibility && el.checkVisibility({ checkVisibilityCSS: true })) {
        const r = el.getBoundingClientRect();
        if (r.width >= 8 && r.height >= 8) return true;
      }
    }
    return false;
  }

  function describe(el, role, it) {
    const n = { i: idFor(el), r: role, l: labelOf(el) };
    const tag = el.tagName;
    if (tag === 'INPUT') {
      const t = (el.type || 'text').toLowerCase();
      if (t === 'checkbox' || t === 'radio') n.c = el.checked ? 1 : 0;
      else if (role === 'input' || role === 'slider') {
        if (role === 'input' && t !== 'text') n.t = t;
        if (el.value) n.v = t === 'password' ? '••••' : clip(el.value, 60);
      }
    } else if (tag === 'TEXTAREA') {
      if (el.value) n.v = clip(norm(el.value), 60);
    } else if (tag === 'SELECT') {
      const o = el.selectedOptions;
      if (o && o.length) n.v = clip(norm(o[0].text), 40);
      const opts = el.options;
      n.o = Array.from(opts).slice(0, 12).map((x) => clip(norm(x.text), 30));
      if (opts.length > 12) n.on = opts.length;
    } else {
      const ac = el.getAttribute('aria-checked') || el.getAttribute('aria-pressed');
      if (ac === 'true' || ac === 'false') n.c = ac === 'true' ? 1 : 0;
      const ex = el.getAttribute('aria-expanded');
      if (ex === 'true' || ex === 'false') n.x = ex === 'true' ? 1 : 0;
      if (tag === 'DETAILS' || tag === 'SUMMARY') { const d = el.closest('details'); if (d) n.x = d.open ? 1 : 0; }
      if (el.getAttribute('aria-selected') === 'true') n.s = 1;
      if (el.isContentEditable) { const tx = norm(el.innerText); if (tx) n.v = clip(tx, 60); }
    }
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') n.d = 1;
    if (el.required || el.getAttribute('aria-required') === 'true') n.q = 1;
    if (el.readOnly && (tag === 'INPUT' || tag === 'TEXTAREA')) n.ro = 1;
    const cur = el.getAttribute('aria-current');
    if (cur && cur !== 'false') n.cu = 1;
    // Champ invalide : message du navigateur ou message d'erreur relié (aria-errormessage / describedby).
    const inv = el.getAttribute('aria-invalid') === 'true' || (FORM_CTL.has(tag) && el.matches(':invalid') && (el.value || el.checked));
    if (inv) {
      let m = el.validationMessage || '';
      const ref = el.getAttribute('aria-errormessage') || el.getAttribute('aria-describedby');
      if (ref) for (const i of ref.split(/\s+/)) { const e = el.ownerDocument.getElementById(i); if (e && norm(e.innerText)) { m = e.innerText; break; } }
      n.e = clip(norm(m) || 'invalide', 80);
    }
    if (tag === 'A') { const h = hostOf(el); if (h && h !== location.host) n.h = h.replace(/^www\./, ''); }
    const g = groupOf(it || el);
    if (g) n.g = g;
    return n;
  }

  // Hôte d'un lien. Adresse relative : celui de l'URL de base du document, sans analyser l'adresse
  // (l'accès à `a.host` analyse l'URL : ~2 ms pour les 1 100 liens d'un article).
  // Adresse à analyser vraiment : schéma, « // » ou « \\ » (même hôte ou non), blancs que l'analyseur retire.
  const ABS_URL = /^[a-z][a-z0-9+.-]*:|^[\/\\][\/\\]|^[\x00-\x20]|[\t\n\r]/i;
  let baseKey = null, baseHost = null;
  function hostOf(a) {
    const raw = a.getAttribute('href');
    if (raw == null || a.ownerDocument !== D || ABS_URL.test(raw)) return a.host;
    if (baseKey !== D.baseURI) { baseKey = D.baseURI; try { baseHost = new URL(baseKey).host; } catch (_) { baseHost = null; } }
    return baseHost == null ? a.host : baseHost;
  }

  // Zone de l'élément : en-tête, navigation, formulaire, modale… (mise en cache par scan).
  let gcache = new Map();
  const LANDMARK = { HEADER: 'header', NAV: 'nav', MAIN: 'main', ASIDE: 'aside', FOOTER: 'footer', FORM: 'form', DIALOG: 'dialog' };
  const ROLE_LM = { banner: 'header', navigation: 'nav', main: 'main', complementary: 'aside', contentinfo: 'footer',
    form: 'form', search: 'search', dialog: 'dialog', alertdialog: 'dialog', menu: 'menu', menubar: 'menu', listbox: 'list', tablist: 'tabs' };
  function landmarkName(a, kind) {
    let nm = a.getAttribute('aria-label');
    if (!nm) { const lb = a.getAttribute('aria-labelledby'); if (lb) { const e = a.ownerDocument.getElementById(lb.split(/\s+/)[0]); if (e) nm = e.innerText; } }
    if (!nm && (kind === 'nav' || kind === 'dialog' || kind === 'aside')) { const h = a.querySelector('h1,h2,h3,h4,legend'); if (h) nm = h.innerText; }
    return clip(norm(nm), 40);
  }
  function groupOf(el) {
    const chain = [];
    let a = el.parentElement, g = '';
    while (a) {
      if (gcache.has(a)) { g = gcache.get(a); break; }
      chain.push(a);
      const kind = ROLE_LM[a.getAttribute('role')] || LANDMARK[a.tagName];
      if (kind && !(kind === 'header' || kind === 'footer') || (kind && !a.parentElement.closest('article,section,main'))) {
        const nm = landmarkName(a, kind);
        g = nm ? kind + ' ' + nm : kind;
        break;
      }
      a = a.parentElement;
    }
    for (const c of chain) gcache.set(c, g);
    return g;
  }

  // Item de liste : l'ancêtre le plus proche (≤ 8 niveaux) qui a au moins 2 frères de même forme
  // (même balise, même classe) : carte produit, résultat de recherche, ligne de tableau, commentaire…
  let icache = new Map();
  const ITEM_STOP = new Set(['BODY', 'HTML', 'MAIN', 'NAV', 'HEADER', 'FOOTER', 'ASIDE', 'DIALOG', 'TABLE', 'UL', 'OL']);
  let shapes = new Map(); // parent -> Map(forme -> nombre d'enfants), calculé une fois par scan
  const shape = (c) => c.tagName + '.' + (typeof c.className === 'string' ? c.className : '');
  function repeated(a) {
    const p = a.parentElement;
    if (!p || p.childElementCount < 3) return false;
    let m = shapes.get(p);
    if (!m) {
      m = new Map();
      for (const c of p.children) { const k = shape(c); m.set(k, (m.get(k) || 0) + 1); }
      shapes.set(p, m);
    }
    return m.get(shape(a)) >= 3;
  }
  function itemOf(el) {
    const chain = [];
    let a = el.parentElement, it = null;
    for (let k = 0; a && k < 8 && !ITEM_STOP.has(a.tagName); k++, a = a.parentElement) {
      if (icache.has(a)) { it = icache.get(a); break; }
      chain.push(a);
      // Une cellule n'est pas un item : c'est la ligne qui l'est.
      if (a.tagName !== 'TD' && a.tagName !== 'TH' && repeated(a)) { it = a; break; }
    }
    for (const c of chain) icache.set(c, it);
    return it;
  }
  let itemKeys = new WeakMap(), itemSeq = 0;
  function itemKey(a) { let k = itemKeys.get(a); if (!k) { k = ++itemSeq; itemKeys.set(a, k); } return k; }
  const ELLIPSIS = /(\.\.\.|…)$/;

  // ---------------------------------------------------------------- bandeaux de consentement
  // Refus automatique (choix le plus protecteur) : règles des gestionnaires courants, puis repli par
  // texte dans un bandeau « cookies ». Jamais « accepter ». Désactivé par DOMLITE_KEEP_CONSENT.
  const CMP = [
    ['Didomi', '#didomi-notice-disagree-button'], ['Didomi', '.didomi-continue-without-agreeing'],
    ['OneTrust', '#onetrust-reject-all-handler'], ['Cookiebot', '#CybotCookiebotDialogBodyButtonDecline'],
    ['Axeptio', '#axeptio_btn_dismiss'], ['Google', '.fc-cta-do-not-consent'], ['CookieYes', '.cky-btn-reject'],
    ['Complianz', '.cmplz-btn.cmplz-deny'], ['iubenda', '.iubenda-cs-reject-btn'], ['Osano', '.osano-cm-denyAll'],
    ['Klaro', '.cm-btn-decline'], ['tarteaucitron', '#tarteaucitronAllDenied2'], ['TrustArc', '#truste-consent-required'],
    ['Cookie Notice', '#cn-refuse-cookie'], ['Borlabs', '[data-cookie-refuse]'], ['Shopify', '.shopify-pc__banner__btn-decline'],
  ];
  const CMP_SEL = CMP.map((c) => c[1]).join(',');
  const PAYWALL = /abonn|subscri|souscri|payer|paiement|\bpay\b|premium|\u20ac|\$|s'inscrire|inscription|sign up|log ?in|connect/;
  const REJECT = /^(tout refuser|refuser tout|tout rejeter|rejeter tout|refuser|je refuse|refuser les cookies|refuser et fermer|continuer sans accepter|reject all|reject|reject all cookies|decline|decline all|deny|deny all|refuse|refuse all|necessary only|only necessary|essential only|only essential cookies|use necessary cookies only|accept only necessary|uniquement les cookies necessaires|cookies necessaires uniquement|necessaires uniquement|alle ablehnen|ablehnen|nur notwendige|rechazar todo|rechazar|rifiuta tutto|rifiuta)$/;
  const BANNER_SEL = '[id*=cookie i],[class*=cookie i],[id*=consent i],[class*=consent i],[id*=gdpr i],[class*=gdpr i],' +
    '[id*=rgpd i],[class*=rgpd i],[id*=privacy i],[class*=privacy i],[aria-label*=cookie i],[aria-label*=consent i],[id*=cmp i]';
  const BANNER_TXT = /cookie|consent|traceur|donnees personnelles|confidentialite|privacy|partenaires/;
  const KEEP_CONSENT = !!W.__dlKeepConsent || !TOP;
  let consentDone = KEEP_CONSENT, consentNote = null, consentSaid = false, consentPending = false, consentLast = 0;
  const consentT0 = now();
  function rejectIn(root) {
    for (const b of root.querySelectorAll('button,a,[role=button],input[type=button],input[type=submit]')) {
      const t = fold(b.innerText || b.value || b.getAttribute('aria-label') || '').replace(/^[^a-z]+|[^a-z]+$/g, '');
      if (t.length < 40 && REJECT.test(t) && shown(b)) return b;
    }
    return null;
  }
  function consentScan() {
    if (consentDone) return;
    if (now() - consentT0 > 20000) { consentDone = true; return; }
    consentLast = now();
    let hit = null, who = '';
    const el = CMP_SEL && D.querySelector(CMP_SEL);
    if (el && shown(el)) { hit = el; who = (CMP.find((c) => el.matches(c[1])) || [''])[0]; }
    if (!hit) {
      const uc = D.querySelector('#usercentrics-root,#usercentrics-cmp-ui');
      const b = uc && uc.shadowRoot && uc.shadowRoot.querySelector('[data-testid=uc-deny-all-button]');
      if (b) { hit = b; who = 'Usercentrics'; }
    }
    if (!hit && /^consent\./.test(location.hostname)) { hit = rejectIn(D); who = location.hostname; }
    if (!hit) {
      // Bandeau dans un shadow DOM (<ikea-cookie-consent>, composants web) : l'hôte porte le nom.
      findDsd();
      for (const r of shadowRefs) {
        const sr = r.deref();
        const h = sr && sr.host;
        if (!h || !h.isConnected) continue;
        watch(sr);
        if (!(/cookie|consent|gdpr|rgpd|cmp|privacy/i.test(h.tagName) || h.matches(BANNER_SEL))) continue;
        if (!BANNER_TXT.test(fold((sr.textContent || '').slice(0, 5000)))) continue;
        const b = rejectIn(sr);
        if (b) { hit = b; who = h.tagName.toLowerCase(); break; }
      }
    }
    if (!hit) {
      const seen = new Set();
      for (const c of D.querySelectorAll(BANNER_SEL)) {
        // Le plus haut conteneur « cookies » visible, dont le texte parle bien de consentement.
        let box = c;
        while (box.parentElement && box.parentElement !== D.body && box.parentElement.matches(BANNER_SEL)) box = box.parentElement;
        if (seen.has(box)) continue;
        seen.add(box);
        if (box === D.body || box === D.documentElement || !shown(box)) continue;
        const txt = fold((box.innerText || '').slice(0, 3000));
        if (!BANNER_TXT.test(txt)) continue;
        const b = rejectIn(box);
        if (b) { hit = b; who = 'bandeau'; break; }
      }
    }
    if (!hit) return;
    consentDone = true;
    // « Payer ou accepter » (20 Minutes : bouton Didomi « Refuser et s'abonner ») : refuser mène à une page
    // d'abonnement. On ne clique pas ; l'IA voit le bandeau et décide.
    const ht = fold(hit.innerText || hit.value || hit.getAttribute('aria-label') || '');
    if (PAYWALL.test(ht)) { consentNote = `bandeau cookies « payer ou accepter » laissé ouvert (refuser = « ${clip(norm(hit.innerText || ''), 40)} »)`; dirty = true; return; }
    try { press(hit); } catch (_) {}
    consentNote = `cookies refusés automatiquement (${who})`;
    dirty = true;
  }
  function scheduleConsent() {
    if (consentDone || consentPending) return;
    consentPending = true;
    // Au plus un examen toutes les 150 ms tant que la page se construit.
    oST(() => { consentPending = false; consentScan(); }, Math.max(0, consentLast + 150 - now()));
  }
  if (!KEEP_CONSENT) {
    listen(D, 'DOMContentLoaded', scheduleConsent);
    listen(W, 'load', scheduleConsent);
    // Bandeau qui apparaît en fondu : visible seulement à la fin de la transition.
    listen(D, 'transitionend', scheduleConsent, true);
    listen(D, 'animationend', scheduleConsent, true);
  }

  // Messages : alertes, statuts, zones live (erreurs de formulaire, toasts…).
  let saidMsgs = new Set();
  function messages() {
    const out = [];
    for (const m of D.querySelectorAll('[role=alert],[role=status],[aria-live=assertive],[aria-live=polite],.error-message,.invalid-feedback,.alert')) {
      const t = clip(norm(m.innerText), 160);
      if (t && shown(m)) out.push(t);
    }
    const fresh = out.filter((t) => !saidMsgs.has(t));
    saidMsgs = new Set(out);
    if (consentNote && !consentSaid) { consentSaid = true; fresh.push(consentNote); }
    return fresh;
  }

  function modalName() {
    for (const d of D.querySelectorAll('dialog[open],[role=dialog][aria-modal=true],[role=alertdialog],[aria-modal=true]')) {
      if (shown(d)) return landmarkName(d, 'dialog') || 'sans titre';
    }
    return null;
  }

  function pageInfo(full) {
    const se = D.scrollingElement || D.documentElement;
    const max = Math.max(0, se.scrollHeight - W.innerHeight);
    const info = { scroll: max > 0 ? Math.round(100 * se.scrollTop / max) : -1, focus: idOf.get(D.activeElement) || null, modal: modalName() };
    if (full) {
      try { const nav = performance.getEntriesByType('navigation')[0]; if (nav && nav.responseStatus) info.status = nav.responseStatus; } catch (_) {}
    }
    return info;
  }

  // ---------------------------------------------------------------- scan
  function ext() {
    findDsd();
    clickRefs = clickRefs.filter((r) => r.deref());
    shadowRefs = shadowRefs.filter((r) => r.deref());
    return { clicks: clickRefs, roots: shadowRefs };
  }

  // Tous les éléments candidats, une fois chacun : document, racines shadow, éléments à écouteur de clic,
  // cadres de même origine.
  function eachEl(fn) {
    const seen = new Set();
    const one = (el) => { if (!seen.has(el)) { seen.add(el); fn(el); } };
    const visitDoc = (doc, x) => {
      watch(doc);
      for (const el of doc.querySelectorAll(SEL)) one(el);
      if (x) {
        for (const r of x.roots) {
          const sr = r.deref();
          if (sr && sr.host && sr.host.isConnected) { watch(sr); for (const el of sr.querySelectorAll(SEL)) one(el); }
        }
        for (const r of x.clicks) { const el = r.deref(); if (el && el.isConnected) one(el); }
      }
      for (const f of doc.querySelectorAll('iframe,frame')) {
        let d = null, w = null;
        try { w = f.contentWindow; d = f.contentDocument; } catch (_) {}
        if (d && d.documentElement && shown(f)) {
          let sub = null;
          try { sub = w.__domlite && w.__domlite._ext ? w.__domlite._ext() : null; } catch (_) {}
          visitDoc(d, sub);
        }
      }
    };
    visitDoc(D, ext());
  }

  // L'élément (de rôle `role`) figure-t-il dans l'index ? (hors règle « clickable sans libellé »)
  function admissible(el, role) {
    if (el.closest('[inert]')) return false;
    if (!visible(el, role)) return false;
    if (!NATIVE.has(el.tagName)) {
      // Élément imbriqué dans un lien / bouton : c'est le parent qu'on clique.
      const p = el.parentElement && el.parentElement.closest(CLICK_PARENT);
      if (p) return false;
    }
    if (role === 'clickable') {
      // Div « cliquable » générique : on exige un curseur main, un libellé,
      // et on écarte les grands conteneurs qui contiennent déjà des contrôles.
      if (el.querySelector(SEL)) return false;
      const cs = el.ownerDocument.defaultView.getComputedStyle(el);
      if (cs.cursor !== 'pointer') return false;
      const r = el.getBoundingClientRect();
      if (r.width * r.height > 0.4 * W.innerWidth * W.innerHeight) return false;
    }
    return true;
  }

  let lastVp = [];
  function collect() {
    const out = [];
    const vw = W.innerWidth, vh = W.innerHeight;
    const vp = [];
    gcache = new Map();
    icache = new Map();
    shapes = new Map();
    const itemEl = new Map(); // id -> conteneur d'item
    eachEl((el) => {
      const role = roleOf(el);
      if (!role || !admissible(el, role)) return;
      const it = itemOf(el);
      const n = describe(el, role, it);
      if (role === 'clickable' && !n.l) return;
      if (it) itemEl.set(n.i, it);
      if (el.ownerDocument === D) { const r = shownEl === el ? shownRect : el.getBoundingClientRect(); if (r.bottom > 0 && r.top < vh && r.right > 0 && r.left < vw) vp.push(n.i); }
      out.push(n);
    });
    // Items : un item n'en est un que s'il a ≥ 2 éléments ou du texte en plus du libellé.
    const members = new Map();
    for (const n of out) { const it = itemEl.get(n.i); if (it) { if (!members.has(it)) members.set(it, []); members.get(it).push(n); } }
    const drop = new Set();
    for (const [it, ns] of members) {
      // Liens vers la même adresse dans un même item (image + titre) : on garde le libellé le plus complet.
      const byHref = new Map();
      if (ns.length > 1) for (const n of ns) {
        const el = byId.get(n.i).deref();
        const href = el && el.tagName === 'A' && el.href;
        if (!href) continue;
        const prev = byHref.get(href);
        if (!prev) { byHref.set(href, n); continue; }
        // Vrai doublon seulement : un lien sans texte (image) ou un libellé qui contient l'autre (« poster de X » / « X »).
        // Deux textes distincts vers la même adresse (HN : « 43 minutes ago » et « 45 comments ») restent deux liens :
        // sinon le second libellé disparaissait aussi du texte de l'item.
        const pel = byId.get(prev.i).deref();
        const fa = fold(prev.l || ''), fb = fold(n.l || '');
        if (pel && norm(el.textContent || '') && norm(pel.textContent || '') && fa && fb && !fa.includes(fb) && !fb.includes(fa)) continue;
        const better = (ELLIPSIS.test(prev.l) && !ELLIPSIS.test(n.l)) || (n.l.length > prev.l.length && !ELLIPSIS.test(n.l));
        if (better) prev.l = n.l;
        drop.add(n.i);
      }
      const kept = ns.filter((n) => !drop.has(n.i));
      // Texte de l'item sans ses libellés (sans calcul de mise en page). Seuls ~90 caractères sont gardés :
      // on traite un préfixe, et le texte entier seulement si le préfixe ne suffit pas.
      const raw = it.textContent;
      const strip = (t) => {
        for (const n of ns) if (n.l) t = t.replace(n.l, ' ');
        // Restes de ponctuation une fois les libellés retirés : « ( ) », « | » en bout de ligne.
        return norm(norm(t).replace(/[(\[]\s*[)\]]/g, ' ').replace(/(^|\s)[|·•,;:—–-](?=\s|$)/g, ' '));
      };
      let tx = raw.length > 1200 ? strip(norm(raw.slice(0, 800))) : null;
      if (tx === null || tx.length < 200) tx = strip(norm(raw));
      if (kept.length < 2 && (tx.length < 3 || /^[\d.\s]+$/.test(tx))) continue;
      const key = itemKey(it), ix = tx ? clip(tx, 90) : '';
      for (const n of kept) { n.it = key; if (ix) n.ix = ix; }
    }
    if (drop.size) { const kept = out.filter((n) => !drop.has(n.i)); out.length = 0; out.push(...kept); }
    // Libellés en double : on ajoute un contexte tiré du conteneur le plus proche.
    const count = new Map();
    for (const n of out) count.set(n.r + n.l, (count.get(n.r + n.l) || 0) + 1);
    for (const n of out) {
      if (count.get(n.r + n.l) > 1 && !n.it) {
        const el = byId.get(n.i).deref();
        const c = el && contextOf(el, n.l);
        if (c) n.k = c;
      }
    }
    lastVp = vp;
    lastNodes = out;
    return out;
  }
  let lastNodes = [];

  let reported = null; // Map id -> signature
  function takeDialogs() { return dialogs.splice(0, dialogs.length); }

  let lastSeq = '';
  function observe(full) {
    const base = { doc: DOC_ID, url: location.href, title: D.title };
    if (reported === null) full = true;
    if (!full && !dirty) return { ...base, full: false, add: [], rem: [], chg: [], n: reported.size, vp: lastVp, page: pageInfo(false), msgs: messages(), dialogs: takeDialogs() };
    dirty = false;
    const nodes = collect();
    const next = new Map();
    const add = [], chg = [], rem = [];
    for (const n of nodes) {
      const s = JSON.stringify(n);
      next.set(n.i, s);
      if (full) { add.push(n); continue; }
      const old = reported.get(n.i);
      if (old === undefined) add.push(n);
      else if (old !== s) chg.push(n);
    }
    if (!full) for (const id of reported.keys()) if (!next.has(id)) rem.push(id);
    reported = next;
    // Ordre de la page (tri, insertion au milieu…) : envoyé seulement s'il a changé.
    const seq = nodes.map((n) => n.i).join(',');
    const ord = full || seq !== lastSeq ? nodes.map((n) => n.i) : undefined;
    lastSeq = seq;
    return { ...base, full: !!full, add, rem, chg, ord, n: next.size, vp: lastVp, page: pageInfo(full), msgs: messages(), dialogs: takeDialogs() };
  }

  // Ciblage par libellé : "Rechercher", {l:"Ajouter au panier", n:2}. Le type d'action restreint les rôles.
  const KIND_ROLES = {
    fill: new Set(['input', 'textarea', 'textbox', 'searchbox', 'combobox', 'spinbutton', 'slider']),
    select: new Set(['select', 'combobox', 'listbox']),
    check: new Set(['checkbox', 'radio', 'switch', 'menuitemcheckbox', 'menuitemradio']),
  };
  const ROLE_WORDS = { champ: 'input', 'zone de texte': 'textarea', textbox: 'input', bouton: 'button', lien: 'link',
    case: 'checkbox', 'case a cocher': 'checkbox', liste: 'select', dropdown: 'select', menu: 'select', radio: 'radio' };
  const NON_ASCII = /[^\x00-\x7f]/;
  // Minuscules sans accents, pour un texte déjà normalisé (libellé) : la décomposition NFD n'est faite
  // que s'il y a des caractères non ASCII.
  const foldN = (x) => { const l = x.toLowerCase(); return NON_ASCII.test(l) ? l.normalize('NFD').replace(/[\u0300-\u036f]/g, '') : l; };
  const fold = (x) => foldN(norm(x));
  const ATTR_NAMES = ['placeholder', 'title', 'aria-label', 'name', 'id', 'value'];
  // Score d'un libellé (4 exact, 3 début, 2 contient) ou, à défaut, d'un autre nom de l'élément.
  function labelScore(l, el, want) {
    let sc = l === want ? 4 : l.startsWith(want) ? 3 : l.includes(want) ? 2 : 0;
    if (!sc && el && el.getAttribute) {
      for (const a of ATTR_NAMES) {
        const raw = el.getAttribute(a);
        if (!raw) continue;
        const v = fold(raw);
        if (v && (v === want ? (sc = 3.75) : v.includes(want) ? (sc = 1.75) : 0)) break;
      }
    }
    return sc;
  }
  // Chemin rapide de `resolve`, sans scan complet : seuls les libellés sont comparés, la visibilité n'est
  // vérifiée que pour les candidats. Même choix que le scan complet tant que le meilleur score est ≥ 2 (les
  // contextes et textes d'item ne valent que 1) : bonus si visible à l'écran, puis ordre du document.
  // Renvoie l'élément, null (aucun candidat ≥ 2) ou undefined (scan complet nécessaire).
  function quickFind(want, kind, r) {
    const roles = KIND_ROLES[kind];
    let best = 2, hits = [];
    eachEl((el) => {
      const role = roleOf(el);
      if (!role || (roles && !roles.has(role)) || (r && role !== r)) return;
      const lab = labelOf(el);
      const sc = labelScore(foldN(lab), el, want), f = Math.floor(sc);
      if (f < best || !admissible(el, role) || (role === 'clickable' && !lab)) return;
      if (f > best) { best = f; hits = []; }
      hits.push([sc, el]);
    });
    if (!hits.length) return null;
    if (hits.length === 1 && hits[0][1].tagName !== 'A') return hits[0][1];
    // Liens d'un même item vers la même adresse (image + titre d'une carte) : le scan complet les fusionne
    // (et peut changer le libellé gardé) ; dans ce cas on le laisse choisir.
    gcache = new Map(); icache = new Map(); shapes = new Map();
    const vh = W.innerHeight, vw = W.innerWidth;
    let pick = null;
    for (const h of hits) {
      const el = h[1];
      if (el.tagName === 'A') {
        const it = itemOf(el);
        if (it) {
          const href = el.href;
          let k = 0;
          for (const a of it.querySelectorAll('a[href]')) if (a.href === href && ++k > 1) return undefined;
        }
      }
      if (el.ownerDocument === D) { const b = el.getBoundingClientRect(); if (b.bottom > 0 && b.top < vh && b.right > 0 && b.left < vw) h[0] += 0.5; }
      if (!pick || h[0] > pick[0]) pick = h;
    }
    return pick[1];
  }
  let lastFull = 0;
  function resolve(t, kind, quick) {
    if (typeof t === 'number' || /^\d+$/.test(String(t))) return get(t);
    const q = typeof t === 'object' && t ? t : { l: String(t) };
    const want = fold(q.l || '');
    if (!want) throw new Error('cible vide');
    if (!q.n && (dirty || !lastNodes.length)) {
      const el = quickFind(want, kind, q.r);
      if (el) { resolved.push(idFor(el)); return el; }
      // Page qui bouge encore : pas de scan complet à chaque essai (il ralentirait la page elle-même).
      if (quick && el === null) throw new Error(`aucun élément ${kind ? '(' + kind + ') ' : ''}ne correspond à « ${q.l} »`);
    }
    if (dirty || !lastNodes.length) { collect(); lastFull = now(); }
    const roles = KIND_ROLES[kind];
    const vp = new Set(lastVp);
    const scored = [];
    for (const n of lastNodes) {
      if (roles && !roles.has(n.r)) continue;
      if (q.r && n.r !== q.r) continue;
      const l = foldN(n.l), k = fold((n.k || '') + ' ' + (n.ix || ''));
      let sc = l === want ? 4 : l.startsWith(want) ? 3 : l.includes(want) ? 2 : (k.includes(want) || (l + ' ' + k).includes(want)) ? 1 : 0;
      if (!sc && (ROLE_WORDS[want] === n.r || want === n.r || (n.t && want === n.t))) sc = 0.9; // « input », « bouton »…
      if (!sc) {
        // Autres noms visibles ou techniques : placeholder, title, aria-label, name, id.
        sc = labelScore('', byId.get(n.i) && byId.get(n.i).deref(), want);
      }
      if (!sc) continue;
      if (vp.has(n.i)) sc += 0.5;
      scored.push([sc, n.i]);
    }
    if (!scored.length && (kind === 'click' || kind === 'hover') && !q.r) {
      // Repli : un élément visible dont le texte est exactement celui demandé
      // (en-tête de colonne triable, onglet en <span>, clic délégué au conteneur…).
      const el = byText(want);
      if (el) { resolved.push(idFor(el)); return el; }
    }
    if (!scored.length) throw new Error(`aucun élément ${kind ? '(' + kind + ') ' : ''}ne correspond à « ${q.l} »`);
    const best = Math.max(...scored.map((x) => Math.floor(x[0])));
    const top = scored.filter((x) => Math.floor(x[0]) === best);
    const pick = q.n ? top[q.n - 1] : top.sort((a, b) => b[0] - a[0])[0];
    if (!pick) throw new Error(`« ${q.l} » : seulement ${top.length} correspondance(s)`);
    resolved.push(pick[1]);
    return get(pick[1]);
  }
  let resolved = [];
  function byText(want) {
    const walker = D.createTreeWalker(D.body, NodeFilter.SHOW_TEXT);
    let best = null;
    for (let t = walker.nextNode(), k = 0; t && k < 20000; t = walker.nextNode(), k++) {
      if (fold(norm(t.data)) !== want) continue;
      let el = t.parentElement;
      // Remonte jusqu'à l'élément qui porte tout le texte (ex. <th><span>Due</span></th> → th).
      while (el.parentElement && fold(norm(el.parentElement.innerText || '')) === want) el = el.parentElement;
      if (shown(el)) { best = el; break; }
    }
    return best;
  }
  let optDepth = 0;
  // Libellés les plus proches de `t` (bigrammes communs + mots entiers) : « [12] button "Ajouter" ».
  function near(t, kind) {
    const q = typeof t === 'object' && t ? t : { l: String(t) };
    const want = fold(q.l || '');
    if (!want) return '';
    if (dirty || !lastNodes.length) { collect(); lastFull = now(); }
    const bi = (x) => { const m = new Map(); for (let i = 0; i < x.length - 1; i++) { const b = x.slice(i, i + 2); m.set(b, (m.get(b) || 0) + 1); } return m; };
    const wb = bi(want), wn = Math.max(1, want.length - 1);
    const words = want.split(/[^a-z0-9]+/).filter((w) => w.length >= 3);
    const roles = KIND_ROLES[kind];
    const sc = [];
    for (const n of lastNodes) {
      if (!n.l) continue;
      const l = foldN(n.l).slice(0, 80), lb = bi(l);
      let inter = 0;
      for (const [b, c] of wb) inter += Math.min(c, lb.get(b) || 0);
      let s = (2 * inter) / (wn + Math.max(1, l.length - 1));
      for (const w of words) if (l.includes(w)) s += 0.3;
      if (roles && roles.has(n.r)) s += 0.15;
      if (s >= 0.4) sc.push([s, n]);
    }
    if (!sc.length && roles) {
      // Rien d'approchant : les éléments du bon type (champs, listes, cases), s'il y en a peu.
      const same = lastNodes.filter((n) => roles.has(n.r));
      if (same.length && same.length <= 6) return ' · éléments de ce type : ' + same.map((n) => `[${n.i}] ${n.r} "${(n.l || '').slice(0, 40)}"`).join(' · ');
    }
    if (!sc.length) return ' · aucun libellé proche';
    sc.sort((a, b) => b[0] - a[0]);
    return ' · proches : ' + sc.slice(0, 4).map(([, n]) => `[${n.i}] ${n.r} "${n.l.length > 40 ? n.l.slice(0, 39) + '…' : n.l}"`).join(' · ');
  }
  // Signal interne : une navigation a commencé pendant l'attente d'une cible.
  const NAV = { nav: true };
  const ACTIVE = new Set(['click', 'fill', 'select', 'check']);
  let inRun = false; // NAV n'est attrapé que par run()
  // Comme resolve, mais attend (jusqu'à 3 s) qu'un élément correspondant apparaisse.
  async function target(t, kind) {
    const t0 = now();
    for (;;) {
      let el = null;
      const n0 = now();
      // Tant que la page bouge, le scan complet (repli pour les cibles ambiguës) n'est refait que toutes les 100 ms.
      const quick = !(n0 - lastStruct > 250 && !netBusy(n0) && D.readyState !== 'loading') && n0 - lastFull < 100;
      try { el = resolve(t, kind, quick); }
      catch (e) {
        const n = now();
        const stable = n - lastStruct > 250 && !netBusy(n) && D.readyState !== 'loading';
        const nowait = t && typeof t === 'object' && t.w === 0; // page déjà stable : réponse immédiate
        if (nowait || typeof t === 'number' || /^\d+$/.test(String(t)) || n - t0 > 3000 || (stable && n - t0 > 60)) {
          // Libellé introuvable : les libellés proches, pour corriger sans relire tout l'index.
          if (!nowait && !optDepth && e && /ne correspond/.test(e.message || '')) { try { e.message += near(t, kind); } catch (_) {} }
          throw e;
        }
        // La page part ailleurs (navigation lancée par un timer de l'action précédente) : on rend la main.
        if (inRun && navPending()) throw NAV;
        kickSlow();
        await new Promise((r) => oST(r, 5));
        continue;
      }
      // Élément trouvé mais désactivé (activé après une requête, une validation…) : on attend jusqu'à 3 s.
      const off = el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true');
      // Seules les actions qui « utilisent » l'élément attendent qu'il s'active (survol, focus, défilement : non).
      if (!off || !ACTIVE.has(kind)) return el;
      if (now() - t0 > 3000) throw new Error(`[${idOf.get(el)}] désactivé (toujours inactif après 3 s)`);
      if (inRun && navPending()) throw NAV;
      if (!(typeof t === 'number' || /^\d+$/.test(String(t)))) resolved.pop();
      dirty = true;
      kickSlow();
      await new Promise((r) => oST(r, 10));
    }
  }

  // ---------------------------------------------------------------- actions directes
  function viewOf(el) { return el.ownerDocument.defaultView || W; }

  function retarget(el) {
    const a = el.closest && el.closest('a[target]');
    if (a && a.target && a.target !== '_self') a.target = '_self';
    const f = el.form || (el.closest && el.closest('form'));
    if (f && f.target && f.target !== '_self') f.target = '_self';
  }

  function press(el) {
    const v = viewOf(el);
    const r = el.getBoundingClientRect();
    const base = { bubbles: true, cancelable: true, composed: true, view: v, button: 0,
      clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
    const ptr = { pointerId: 1, pointerType: 'mouse', isPrimary: true };
    try { el.dispatchEvent(new v.PointerEvent('pointerdown', { ...base, ...ptr, buttons: 1 })); } catch (_) {}
    el.dispatchEvent(new v.MouseEvent('mousedown', { ...base, buttons: 1 }));
    if (el.focus) try { el.focus({ preventScroll: true }); } catch (_) {}
    try { el.dispatchEvent(new v.PointerEvent('pointerup', { ...base, ...ptr, buttons: 0 })); } catch (_) {}
    el.dispatchEvent(new v.MouseEvent('mouseup', { ...base, buttons: 0 }));
    el.click(); // fonctionne même si l'élément est caché ou hors écran
  }

  function hover(el) {
    const v = viewOf(el);
    const r = el.getBoundingClientRect();
    const o = { bubbles: true, composed: true, view: v, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
    for (const t of ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'pointermove', 'mousemove']) {
      const C = t.startsWith('pointer') ? v.PointerEvent : v.MouseEvent;
      try { el.dispatchEvent(new C(t, { ...o, bubbles: !t.endsWith('enter') })); } catch (_) {}
    }
  }

  function setValue(el, text) {
    const v = viewOf(el);
    if (el.isContentEditable) {
      el.focus();
      const doc = el.ownerDocument;
      doc.execCommand('selectAll', false, null);
      // Comme la frappe : là où le blanc est compacté (`white-space: normal`), les espaces consécutives,
      // initiale et finale deviennent insécables, sinon elles disparaissaient à l'affichage et dans innerText.
      let t = text;
      if (t && /^(normal|nowrap)$/.test(v.getComputedStyle(el).whiteSpace)) t = t.replace(/ (?= )/g, '\u00a0').replace(/^ | $/g, '\u00a0');
      if (t) doc.execCommand('insertText', false, t); else doc.execCommand('delete', false, null);
      return;
    }
    const tag = el.tagName;
    if (tag !== 'INPUT' && tag !== 'TEXTAREA') throw new Error(`[${idOf.get(el)}] n'est pas un champ de saisie`);
    try { el.focus({ preventScroll: true }); } catch (_) {}
    const proto = tag === 'TEXTAREA' ? v.HTMLTextAreaElement.prototype : v.HTMLInputElement.prototype;
    // Setter natif : contourne le suivi de valeur de React/Vue pour qu'ils voient le changement.
    Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, text);
    el.dispatchEvent(new v.InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data: text }));
    el.dispatchEvent(new v.Event('change', { bubbles: true }));
  }

  function choose(el, want) {
    if (el.tagName !== 'SELECT') throw new Error(`[${idOf.get(el)}] n'est pas un <select> natif : utiliser click`);
    const w = String(want);
    const lw = norm(w).toLowerCase();
    const opts = Array.from(el.options);
    const opt = opts.find((o) => o.value === w) || opts.find((o) => norm(o.text).toLowerCase() === lw)
      || opts.find((o) => norm(o.text).toLowerCase().includes(lw));
    if (!opt) throw new Error(`option « ${w} » absente de [${idOf.get(el)}]`);
    const v = viewOf(el);
    el.focus();
    el.selectedIndex = opt.index;
    el.dispatchEvent(new v.Event('input', { bubbles: true }));
    el.dispatchEvent(new v.Event('change', { bubbles: true }));
    return norm(opt.text);
  }

  function checkedOf(el) {
    if ('checked' in el && (el.type === 'checkbox' || el.type === 'radio')) return el.checked;
    return (el.getAttribute('aria-checked') || el.getAttribute('aria-pressed')) === 'true';
  }

  function until(test, timeout) {
    return new Promise((res, rej) => {
      const t0 = now();
      const tick = () => {
        let ok = false;
        try { ok = test(); } catch (_) {}
        if (ok) return res(Math.round(now() - t0));
        if (now() - t0 > timeout) return rej(new Error(`délai dépassé (${timeout} ms)`));
        oST(tick, 50);
      };
      tick();
    });
  }

  function waitFor(v) {
    const o = typeof v === 'object' && v !== null ? v : { text: String(v) };
    const timeout = +o.timeout || 10000;
    if (o.gone != null) return until(() => { const r = byId.get(+o.gone); const el = r && r.deref(); return !el || !el.isConnected || !shown(el); }, timeout);
    if (o.selector) return until(() => { const el = D.querySelector(o.selector); return el && shown(el); }, timeout);
    const t = String(o.text || '').toLowerCase();
    return until(() => (D.body ? D.body.innerText.toLowerCase().includes(t) : false), timeout);
  }

  function scroll(v) {
    if (typeof v === 'number' || /^\d+$/.test(String(v))) { get(v).scrollIntoView({ block: 'center' }); return; }
    const h = W.innerHeight * 0.85;
    switch (String(v || 'down')) {
      case 'up': W.scrollBy(0, -h); break;
      case 'top': W.scrollTo(0, 0); break;
      case 'bottom': W.scrollTo(0, D.documentElement.scrollHeight); break;
      default: W.scrollBy(0, h);
    }
  }

  // Un utilisateur ne peut pas écrire dans un champ en lecture seule : l'action échoue au lieu de « réussir ».
  function writable(el) {
    if (el.readOnly && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA')) throw new Error(`[${idOf.get(el)}] en lecture seule`);
    return el;
  }

  async function act(a) {
    const op = Object.keys(a)[0];
    const v = a[op];
    const arr = Array.isArray(v) ? v : [v];
    switch (op) {
      // Étape facultative : cible absente → ignorée (bandeau, fenêtre surgissante qui n'apparaît pas toujours).
      case 'opt': {
        optDepth++;
        try { return await act(v); }
        catch (e) { if (/ne correspond|introuvable|correspondance/.test(String((e && e.message) || e))) return { absent: true }; throw e; }
        finally { optDepth--; }
      }
      case 'click': { const el = (await target(arr[0], 'click')); retarget(el); press(el); return null; }
      case 'hover': hover((await target(arr[0], 'hover'))); return null;
      case 'focus': (await target(arr[0])).focus(); return null;
      case 'fill': {
        const el = writable(await target(arr[0], 'fill'));
        let want = String(arr[1] ?? '');
        // Comme au clavier : pas plus de caractères que maxlength.
        if (el.maxLength > 0 && want.length > el.maxLength) want = want.slice(0, el.maxLength);
        setValue(el, want);
        // Valeur ramenée par le champ (curseur borné, pas, nombre invalide) : on dit laquelle a été retenue.
        return 'value' in el && el.value !== String(arr[1] ?? '') && !el.isContentEditable ? `valeur retenue : ${el.value}` : null;
      }
      case 'clear': setValue(writable(await target(arr[0], 'fill')), ''); return null;
      case 'select': return choose((await target(arr[0], 'select')), arr[1]);
      case 'check': {
        const el = (await target(arr[0], 'check'));
        const want = arr.length > 1 ? !!arr[1] : true;
        if (checkedOf(el) !== want) press(el);
        return null;
      }
      case 'submit': {
        const el = (await target(arr[0]));
        const f = el.tagName === 'FORM' ? el : el.form || el.closest('form');
        if (!f) throw new Error(`[${idOf.get(el)}] n'est dans aucun formulaire`);
        retarget(f);
        if (f.requestSubmit) f.requestSubmit(); else f.submit();
        return null;
      }
      case 'scroll': if (typeof v === 'number' || /^\d+$/.test(String(v)) || (typeof v === 'object' && v)) (await target(v)).scrollIntoView({ block: 'center' }); else scroll(v); return null;
      case 'wait_for': await waitFor(v); return null;
      case 'text': return text(typeof v === 'object' && v ? v : { max: +v || 3000 });
      default: throw new Error(`action inconnue : ${op}`);
    }
  }

  async function run(actions) {
    inRun = true;
    try { return await runIn(actions); } finally { inRun = false; }
  }
  async function runIn(actions) {
    const tin = performance.timeOrigin + now();
    pendingNav = null;
    submitted = null;
    timers.clear(); ivals.clear();
    slow.clear();
    markLoaders();
    resolved = [];
    const results = [], tm = [];
    for (let k = 0; k < actions.length; k++) {
      let r;
      const ta = now();
      // Une lecture après une action attend que la page ait fini de réagir (rendu, réseau, chargement).
      if (k > 0 && ('text' in actions[k] || 'wait_for' in actions[k])) await settle(10, 3000, true);
      // Navigation lancée après coup par l'action précédente (timer, promesse) : la suite vise la nouvelle page.
      if (k > 0) { const nav = navPending(); if (nav) return { results, tm, tin, tout: performance.timeOrigin + now(), nav }; }
      capture = true;
      try { r = await act(actions[k]); }
      catch (e) {
        capture = false;
        if (e === NAV) { resolved = []; return { results, tm, tin, tout: performance.timeOrigin + now(), nav: navPending() || W.location.href }; }
        return { results, tm, error: { at: k, msg: String((e && e.message) || e) } };
      }
      capture = false;
      tm.push(Math.round((now() - ta) * 10) / 10);
      if (resolved.length) { r = r == null ? { at: resolved[resolved.length - 1] } : { at: resolved[resolved.length - 1], v: r }; resolved = []; }
      results.push(r);
      if (actions[k].text === undefined) dirty = true;
      const nav = await navAfter();
      if (nav) return { results, tm, tin, tout: performance.timeOrigin + now(), nav };
      if (k + 1 < actions.length) await new Promise((res) => oST(res, 0));
    }
    return { results, tm, tin, tout: performance.timeOrigin + now(), nav: null };
  }

  // Cadres de contenu (frameset, grandes iframes de même origine) encore en chargement.
  function framesLoading() {
    for (const f of D.querySelectorAll('frame,iframe')) {
      let d = null;
      try { d = f.contentDocument; } catch (_) { continue; }
      if (!d) continue;
      // Juste après la navigation, un cadre contient encore son about:blank initial (« complete »).
      const src = f.getAttribute('src');
      const blank = d.URL === 'about:blank' && src && !/^(about:|javascript:)/i.test(src);
      if (d.readyState === 'complete' && !blank) continue;
      if (f.tagName === 'FRAME') return true;
      const r = f.getBoundingClientRect();
      if (r.width > 200 && r.height > 100 && shown(f)) return true;
    }
    return false;
  }

  // Indicateurs de chargement apparus depuis le début de l'action : spinner, « Loading… », aria-busy.
  const LOADER_SEL = '[aria-busy="true"],[role=progressbar],[class*="spinner" i],[class*="loader" i],' +
    '[class*="loading" i],[id*="loading" i],[id*="loader" i],[id*="spinner" i]';
  const LOAD_TXT = /^\s*(loading|chargement|please wait|wait for it|veuillez patienter|cargando|wird geladen)\b[\s.…!]*$/i;
  const LOAD_WORD = /loading|chargement|please wait|wait for it|veuillez patienter|cargando|wird geladen/i;
  const SKIP_TXT = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'TEXTAREA']);
  let loaderBase = new Set();
  // Candidats (avant le test de visibilité), recalculés seulement si le DOM a changé : le sélecteur
  // parcourt toute la page (~3,5 ms sur un gros article), à chaque lot d'actions et à chaque touche.
  let loaderCand = [], loaderAt = -1;
  function loaders() {
    flushMo();
    if (loaderAt !== moCount) { loaderCand = loaderCandidates().filter((el) => !neverDone(el)); loaderAt = moCount; }
    return loaderCand.filter((el) => shown(el));
  }
  // Indicateurs qui ne finiront jamais ici : emplacement publicitaire (régies bloquées) ou lecteur vidéo
  // (médias bloqués). Ex. Le Monde : <div class="dfp-slot … adm-ad-loading"><div class="loader">.
  const NEVER_DONE = /(^|[\s_-])(dfp|gpt|ads?|adv|adverts?|advertising|adslot|adunit|pub|publicite|banniere|sponsor|sponsored|taboola|outbrain|teads|player|video)([\s_-]|$)/i;
  function neverDone(el) {
    for (let a = el, k = 0; a && a.nodeType === 1 && k < 6; a = a.parentElement, k++) {
      const c = typeof a.className === 'string' ? a.className : (a.className && a.className.baseVal) || '';
      if (NEVER_DONE.test(a.id + ' ' + c)) return true;
    }
    return false;
  }
  function loaderCandidates() {
    const out = [];
    let k = 0;
    for (const el of D.querySelectorAll(LOADER_SEL)) {
      if (++k > 60) break;
      out.push(el);
    }
    // Texte seul (« Loading... ») dans un petit élément visible. Pré-filtre : une seule recherche dans le
    // texte brut de la page ; les nœuds texte ne sont parcourus que si l'un de ces mots y figure.
    const root = D.body || D.documentElement;
    if (root && LOAD_WORD.test(root.textContent)) {
      const w = D.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      let j = 0;
      for (let n = w.nextNode(); n && j < 20; n = w.nextNode()) {
        const d = n.data;
        if (d.length >= 30 || !LOAD_WORD.test(d)) continue;
        const el = n.parentElement;
        if (!el || SKIP_TXT.has(el.tagName)) continue;
        j++;
        const t = el.textContent;
        if (t.length < 30 && LOAD_TXT.test(t)) out.push(el);
      }
    }
    return out;
  }
  // Déclenche tout de suite le plus proche des timers longs de l'action (chargement simulé).
  function fireSlow() {
    let first = null;
    for (const [id, x] of slow) if (!first || x.due < first[1].due) first = [id, x];
    if (!first) return false;
    slow.delete(first[0]); oCT(first[0]);
    advance(first[1].due);
    try { first[1].fn.apply(W, first[1].rest); } catch (_) {}
    return true;
  }
  // Pendant l'attente d'une cible : même règle que settle (indicateur de chargement + timer long).
  function kickSlow() { if (slow.size && !netBusy(now()) && loadingNow()) fireSlow(); }
  function markLoaders() { loaderBase = new Set(loaders()); }
  // `near` : seulement les indicateurs à moins de deux écrans du haut (plus bas : contenu chargé au défilement).
  function loadingNow(near) {
    for (const el of loaders()) if (!loaderBase.has(el) && (!near || el.getBoundingClientRect().top < 2 * W.innerHeight)) return true;
    return false;
  }

  // Attend : une frame affichée, puis DOM calme `quiet` ms, aucune requête en cours, timers d'action écoulés.
  function settle(quiet, max, noframe) {
    quiet = quiet ?? 20; max = max ?? 3000;
    const t0 = now();
    let why = '';
    let idle = 0; // début du calme complet (réseau, DOM, timers) alors qu'un indicateur reste affiché
    const acc = {}; let tprev = 0, wprev = 'frame';
    return new Promise((res) => {
      const tick = () => {
        const t = now();
        if (TRACE) { acc[wprev] = Math.round((acc[wprev] || 0) + t - (tprev || t0)); tprev = t; }
        let tm = false;
        for (const due of timers.values()) if (due > t - 50) { tm = true; break; }
        if (!tm) for (const [id, s0] of ivals) { if (t - s0 < 1000) { tm = true; break; } ivals.delete(id); }
        const net = netBusy(t);
        // Rien n'a bougé depuis le début de l'attente (une frame est passée) : stable.
        // Calme : plus rien ne bouge, ou seules des zones vivantes bougent — déjà vivantes avant l'attente
        // (horloge, carrousel), ou depuis 1 s (une progression plus courte que ça est attendue jusqu'au bout).
        const calm = lastStruct < t0 || t - lastStruct >= quiet || (t - lastSolid >= quiet && (lastSolid < t0 || t - lastSolid >= 1000));
        // Fin du chargement (`load`) attendue aussi : beaucoup de pages initialisent alors leurs composants
        // (carrousels de Le Parisien : ~40 ms après `load`). Sans effet sur une page déjà chargée.
        let done = calm && !tm && !net && D.readyState === 'complete' && !framesLoading();
        let lim = max;
        if (!done) idle = 0;
        else if (!idle) idle = t;
        // Un indicateur de chargement est affiché : si un timer long de l'action reste en attente, on le
        // déclenche tout de suite ; sinon on n'attend sa fin que tant que la page vit encore (800 ms de
        // calme complet au plus) : un loader figé (pub, widget) ne bloque pas 15 s.
        // Timer long connu : on l'avance. Sinon, on attend tant que la page vit (≤ 800 ms de calme complet),
        // pour un indicateur proche du haut de la page seulement.
        if (done && ((slow.size && loadingNow(false)) || (t - t0 > 30 && t - idle < 800 && loadingNow(true)))) {
          done = false; lim = Math.max(max, 15000);
          why = 'chargement';
          if (fireSlow()) idle = 0;
        } else {
          why = !calm ? 'dom' : tm ? 'timer' : net ? 'net:' + [...inflight.keys()].length : D.readyState !== 'complete' ? 'load' : '';
        }
        if (TRACE) wprev = why || 'ok';
        if (done || t - t0 >= lim) return res(TRACE ? { ms: Math.round(t - t0), timeout: !done, why, acc } : { ms: Math.round(t - t0), timeout: !done, why });
        oST(tick, 5);
      };
      let go = false;
      const start = () => { if (!go) { go = true; tick(); } };
      // Entre deux actions, ou si rien n'attend le rendu : les mutations suffisent, pas besoin d'une frame.
      if (noframe || (!rafs.size && !geoObs)) { oST(start, 0); return; }
      try { oRAF0(() => oST(start, 0)); } catch (_) {}
      oST(start, 40); // page sans rendu (onglet caché) : pas de frame
    });
  }

  // Lecture : contenu principal sans la « coquille » (navigation, menus, boutons, formulaires).
  const NOISE = 'nav,aside,footer,[role=navigation],[role=complementary],[role=contentinfo],[role=banner],[role=search],' +
    '[role=menu],[role=menubar],[role=toolbar],[role=tablist],[aria-hidden=true],button,select,input,textarea,label,' +
    '.mw-editsection,.navbox,.sr-only,.visually-hidden,noscript';
  let hideStyle = null;
  function text(o) {
    o = o || {};
    let root;
    if (o.id != null) root = get(o.id);
    else if (o.selector) root = D.querySelector(o.selector);
    else {
      // checkVisibility ne demande que le style : pas de mise en page avant le masquage du bruit.
      // Onglet de lecture encore masqué : style de la seule chaîne d'ancêtres (pas de style de toute la page).
      const vis = o.once && W.__dlhide
        ? (e) => { if (getComputedStyle(e).visibility === 'hidden') return false; for (let x = e; x && x !== D.documentElement; x = x.parentElement) if (getComputedStyle(x).display === 'none') return false; return true; }
        : (e) => !e.checkVisibility || e.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
      const cands = [...D.querySelectorAll('article,[itemprop=articleBody],main,[role=main],#content,#main,.mw-body-content')].filter(vis);
      // textContent : taille sans calcul de mise en page (calculée une fois par candidat).
      const lens = new Map();
      const len = (e) => { let n = lens.get(e); if (n === undefined) { n = (e.textContent || '').length; lens.set(e, n); } return n; };
      root = cands.sort((x, y) => len(y) - len(x))[0] || D.body;
      // L'élément le plus profond qui garde l'essentiel du texte (évite les en-têtes de page).
      const total = len(root);
      for (const c of cands) if (root.contains(c) && c !== root && len(c) > 0.75 * total) root = c;
    }
    if (!root) throw new Error('aucun contenu');
    const marked = [];
    if (!o.raw) {
      if (!hideStyle) { hideStyle = D.createElement('style'); hideStyle.textContent = '[data-dl-hide]{display:none!important}'; }
      (D.head || D.documentElement).appendChild(hideStyle);
      for (const n of root.querySelectorAll(NOISE)) {
        // On garde les en-têtes d'article et les libellés de contenu.
        if (n.tagName === 'LABEL' && !n.querySelector('input,select,textarea')) continue;
        n.setAttribute('data-dl-hide', ''); marked.push(n);
      }
      // Lecture unique (onglet jetable) : tout ce qui est hors de la racine est masqué aussi,
      // la mise en page ne porte alors que sur le contenu lu.
      if (o.once && o.id == null && !o.selector) {
        for (let a = root; a && a !== D.body && a.parentElement; a = a.parentElement) {
          for (const sib of a.parentElement.children) {
            if (sib !== a && !SKIP_TXT.has(sib.tagName) && sib.tagName !== 'IFRAME' && sib.tagName !== 'FRAME' && sib.tagName !== 'FRAMESET') { sib.setAttribute('data-dl-hide', ''); marked.push(sib); }
          }
        }
      }
    }
    const from = +o.from || 0, max = +o.max || 3000;
    // Lecture unique d'une longue page : seul le début utile est mis en page, la suite est masquée
    // (la mise en page d'un long article coûte bien plus que la lecture de ses premiers paragraphes).
    const tail = [];
    if (o.once && !o.raw) {
      const need = from + max;
      const tlen = (e) => (e.textContent || '').length;
      // Parcours dans l'ordre : on descend dans l'élément qui franchit le budget, tout ce qui suit est masqué.
      const cut = (box, budget, depth) => {
        for (const k of box.children) {
          if (SKIP_TXT.has(k.tagName) || k.hasAttribute('data-dl-hide')) continue;
          if (budget <= 0) { k.setAttribute('data-dl-hide', ''); marked.push(k); tail.push(k); continue; }
          const L = tlen(k);
          if (L > budget && L > 4000 && k.childElementCount && depth < 12) budget = cut(k, budget, depth + 1);
          else budget -= L;
        }
        return budget;
      };
      cut(root, 2 * need + 2000, 0);
    }
    // Onglet de lecture : la page était masquée depuis le début (aucune mise en page jusqu'ici) ;
    // les cadres aussi, le script de masquage s'exécutant dans chaque document.
    if (o.once) {
      const unhide = (w, depth) => {
        try {
          const sh = w.__dlhide, d = w.document;
          if (sh) d.adoptedStyleSheets = d.adoptedStyleSheets.filter((x) => x !== sh);
          if (depth < 3) for (const f of d.querySelectorAll('iframe,frame')) if (f.contentWindow) unhide(f.contentWindow, depth + 1);
        } catch (_) {}
      };
      unhide(W, 0);
    }
    const clean = (x) => x.replace(/[ \t\u00a0]+/g, ' ').replace(/ ?\n[\s]*/g, '\n').trim();
    let s, rest = 0;
    try {
      s = root.innerText || '';
      if (tail.length) {
        if (clean(s).length < from + max) {
          // Moins de texte visible que prévu : on lit tout.
          for (const k of tail) k.removeAttribute('data-dl-hide');
          tail.length = 0;
          s = root.innerText || '';
        } else {
          // Reste estimé : taille brute de la partie masquée × rapport texte visible / texte brut de la partie lue.
          let raw = 0;
          for (const k of tail) {
            raw += (k.textContent || '').length;
            // Ni scripts / styles, ni bruit déjà masqué (références, navigation…).
            for (const x of k.querySelectorAll('style,script,noscript,template,[data-dl-hide]')) if (!x.parentElement.closest('[data-dl-hide]') || x.parentElement === k) raw -= (x.textContent || '').length;
          }
          const head = Math.max(1, (root.textContent || '').length - raw);
          rest = Math.round(raw * Math.min(1, clean(s).length / head));
        }
      }
    }
    finally { for (const n of marked) n.removeAttribute('data-dl-hide'); if (hideStyle) hideStyle.remove(); }
    // Cadres de même origine (frameset, iframes de contenu) : leur texte suit celui de la page.
    if (o.id == null && !o.selector && !tail.length) {
      for (const f of D.querySelectorAll('iframe,frame')) {
        let d = null;
        try { d = f.contentDocument; } catch (_) {}
        if (!d || !d.body || (f.tagName === 'IFRAME' && !shown(f))) continue;
        const sub = [d.body];
        for (const g of d.querySelectorAll('frame,iframe')) { try { if (g.contentDocument && g.contentDocument.body) sub.push(g.contentDocument.body); } catch (_) {} }
        for (const b of sub) { const t = norm(b.innerText || ''); if (t) s += `\n[cadre${f.name ? ' ' + f.name : ''}] ` + t; }
      }
    }
    s = clean(s);
    const total = s.length + rest;
    s = s.slice(from, from + max);
    if (from + max < total) s += `\n…(${rest ? '~' : ''}${total - from - max} caractères restants, from=${from + max})`;
    return s;
  }

  async function prep(id) {
    resolved = [];
    const el = writable(await target(id, 'fill'));
    retarget(el);
    if (el.isContentEditable) { el.focus(); el.ownerDocument.execCommand('selectAll', false, null); el.ownerDocument.execCommand('delete', false, null); }
    else { setValue(el, ''); el.focus(); }
    return null;
  }

  async function center(id) {
    resolved = [];
    const el = await target(id);
    el.scrollIntoView({ block: 'center', inline: 'center' });
    const r = el.getBoundingClientRect();
    let x = r.left + r.width / 2, y = r.top + r.height / 2;
    let w = viewOf(el);
    while (w && w !== W) {
      const fe = w.frameElement;
      if (!fe) break;
      const fr = fe.getBoundingClientRect();
      x += fr.left + fe.clientLeft; y += fr.top + fe.clientTop;
      w = w.parent;
    }
    return { x, y };
  }

  // Sortie vers le moteur : toujours du JSON ; au-delà de 512 caractères, en base64 de l'UTF-8. CDP renvoie
  // lentement les caractères qu'il doit échapper (guillemets, accents) : index d'un article de 89 Ko
  // en 14,7 ms brut contre 5,5 ms en base64.
  const TE = new TextEncoder();
  const B64 = typeof Uint8Array.prototype.toBase64 === 'function';
  const enc = (v) => { const s = JSON.stringify(v === undefined ? null : v); return s.length < 512 || !B64 ? s : 'b64:' + TE.encode(s).toBase64(); };
  const out = (v) => (v && typeof v.then === 'function' ? v.then(enc) : enc(v));

  const api = {
    version: 1,
    out,
    observe, run, settle,
    observeJson: (full, timed) => {
      const a0 = now(); if (timed && D.body) void D.body.offsetHeight; const lay = now() - a0;
      const a = now(); const v = observe(full); if (timed) v.lay = +lay.toFixed(1);
      // Texte d'item envoyé une fois par item (et non sur chacun de ses éléments) : chaque octet
      // renvoyé par CDP coûte (~25 ms par Mo, ×6 pour les caractères accentués).
      const ixs = {};
      const slim = (n) => { if (n.ix === undefined) return n; ixs[n.it] = n.ix; const { ix, ...m } = n; return m; };
      v.add = v.add.map(slim); v.chg = v.chg.map(slim); v.ixs = ixs; if (timed) { v.js = +(now() - a).toFixed(1); v.tin = performance.timeOrigin + a; v.tout = performance.timeOrigin + now(); } return v; }, text, prep, center, net,
    // Lecture d'un onglet jetable : titre et texte en un seul aller-retour.
    read: (o) => { const a = now(); const r = text({ ...o, once: true }); return [D.title, r, +(now() - a).toFixed(1)]; },
    focus: async (id) => { resolved = []; (await target(id)).focus(); return resolved[0] || null; },
    // Encadrent les actions passées par CDP (touches, frappe, vrai clic).
    arm: () => { capture = true; timers.clear(); slow.clear(); ivals.clear(); markLoaders(); pendingNav = null; submitted = null; dirty = true; return null; },
    disarm: async () => { capture = false; dirty = true; return navAfter(); },
    _ext: ext,
    // Page encore vide après le chargement (défi anti-robot qui redirige en JS, application qui rend plus tard) :
    // attend du texte ou un élément ; une navigation interrompt l'évaluation (le moteur la suit alors).
    blank: (ms) => until(() => D.body && (norm(D.body.innerText || '') || D.body.querySelector(SEL)), ms).then(() => true, () => false),
    _trace: (on) => { TRACE = !!on; return null; },
    _state: () => ({ capture, timers: [...timers.values()].map((d) => Math.round(d - now())), inflight: inflight.size, dirty, sinceStruct: Math.round(now() - lastStruct) }),
  };
  Object.defineProperty(W, '__domlite', { value: Object.freeze(api), enumerable: false, configurable: false, writable: false });
})();

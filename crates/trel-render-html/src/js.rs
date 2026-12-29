//! Client script embedded in interactive previews (`trel preview --serve`).
//! It delegates clicks/typing, serializes actions through a queue, and morphs the page
//! from the HTML returned by the preview server after each action.

pub(crate) const INTERACTIVE_JS: &str = r##"(() => {
  'use strict';

  const REQUEST_TIMEOUT_MS = 15000;
  const MODAL_SELECTOR = [
    '[role="dialog"][aria-modal="true"]',
    '[role="alertdialog"][aria-modal="true"]',
    '.dialog',
    '.drawer',
    '.sheet',
    '.confirm-dialog',
    '.trel-command[role="dialog"]'
  ].join(', ');
  const FOCUSABLE_SELECTOR = [
    'a[href]',
    'button:not(:disabled)',
    'input:not(:disabled):not([type="hidden"])',
    'textarea:not(:disabled)',
    'select:not(:disabled)',
    '[tabindex]:not([tabindex="-1"])',
    '[contenteditable="true"]'
  ].join(', ');

  // ---- Action queue and structured errors ------------------------------------
  const queue = [];
  let busy = false;
  let requestSeq = 0;
  let appliedSeq = 0;
  let applyingSeq = 0;
  let errorTimer = 0;
  let errorState = null;
  let lastContextMenu = null;

  // Dirty text/range controls keyed by data-node: { value, committed }.
  const pending = new Map();
  // Opt-in Enter-to-submit configuration emitted by RenderOptions::submit_on_enter.
  // submitActions maps editable node ids to their preferred press/click action.
  let submitOnEnter = false;
  let submitActions = Object.create(null);
  let composingTarget = null;
  // Locator for the control that opened the current modal.
  let lastTrigger = null;
  let lastModalKey = null;
  // Elements marked inert/aria-hidden while a modal is open: element -> previous state.
  let backgroundState = new Map();

  function enqueue(task) {
    queue.push({ run: task, coalesceKey: null });
    if (!busy) drain();
  }

  // Coalesce queued value commits for the same node+action so rapid edits only send the latest.
  // The coalesced item moves to the tail so queue order follows the newest edit time.
  function enqueueAction(node, action, arg) {
    const key = node + '\u0000' + action;
    for (let i = queue.length - 1; i >= 0; i -= 1) {
      const queued = queue[i];
      if (queued && queued.coalesceKey === key) {
        queue.splice(i, 1);
        break;
      }
    }
    const item = {
      coalesceKey: key,
      arg: arg,
      run: null
    };
    item.run = () => postAction(node, action, item.arg);
    queue.push(item);
    if (!busy) drain();
  }

  async function drain() {
    busy = true;
    try {
      while (queue.length) {
        const task = queue.shift();
        try {
          await task.run();
        } catch (error) {
          showError({ code: 'preview/client', message: String((error && error.message) || error) });
        }
      }
    } finally {
      busy = false;
      if (queue.length) drain();
    }
  }

  // Pending control metadata: value is the local edit, committed marks a change/commit,
  // and seq identifies the request that actually sent this exact value (0 when unsent).
  function setPendingValue(node, value, committed) {
    if (!node) return null;
    const text = String(value === undefined || value === null ? '' : value);
    const existing = pending.get(node);
    if (!existing) {
      const entry = { value: text, committed: !!committed, seq: 0 };
      pending.set(node, entry);
      return entry;
    }
    if (String(existing.value) !== text) {
      existing.value = text;
      existing.committed = !!committed;
      existing.seq = 0;
    } else if (committed) {
      existing.committed = true;
    }
    return existing;
  }

  function readSubmitConfig() {
    submitOnEnter = false;
    submitActions = Object.create(null);
    const body = document.body;
    if (!body || body.getAttribute('data-trel-submit-on-enter') !== 'true') return;
    submitOnEnter = true;
    const raw = body.getAttribute('data-trel-submit-actions');
    if (!raw) return;
    try {
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed === 'object') {
        Object.keys(parsed).forEach((node) => {
          const action = parsed[node];
          if (action === 'press' || action === 'click') submitActions[node] = action;
        });
      }
    } catch (error) {
      submitActions = Object.create(null);
    }
  }

  function isComposingEnter(event, target) {
    if (event.isComposing || event.keyCode === 229 || event.which === 229) return true;
    return !!(composingTarget && target && composingTarget === target);
  }

  function flushDraftForSubmit(target, node) {
    const editAction = target.getAttribute('data-trel-action');
    if (editAction !== 'set-text' && editAction !== 'set-value') return;
    const entry = pending.get(node);
    if (!entry) return;
    const value = target.value;
    if (entry.committed && String(entry.value) === String(value)) return;
    setPendingValue(node, value, true);
    enqueueAction(node, editAction, value);
  }

  function submitNodeOnEnter(target) {
    const node = target.getAttribute('data-node');
    if (!node || isDisabledControl(target)) return;
    const action = submitActions[node];
    if (action !== 'press' && action !== 'click') return;
    flushDraftForSubmit(target, node);
    enqueue(() => postAction(node, action));
  }

  function clearError() {
    if (errorTimer) {
      window.clearTimeout(errorTimer);
      errorTimer = 0;
    }
    errorState = null;
    document.querySelectorAll('.live-error').forEach((el) => el.remove());
  }

  function showError(info) {
    const code = info && info.code ? String(info.code) : 'preview/error';
    const message = info && info.message ? String(info.message) : 'Action failed';
    const host = activeModal() || document.body;
    let box = document.querySelector('.live-error');
    const duplicate = !!(box && errorState && errorState.code === code && errorState.message === message && box.parentElement === host);
    if (!duplicate) {
      if (!box) {
        box = document.createElement('div');
        const newCode = document.createElement('span');
        newCode.className = 'live-error-code';
        const newMessage = document.createElement('span');
        newMessage.className = 'live-error-message';
        box.appendChild(newCode);
        box.appendChild(newMessage);
      }
      box.className = 'live-error';
      box.setAttribute('role', 'alert');
      box.setAttribute('aria-live', 'assertive');
      box.setAttribute('aria-atomic', 'true');
      box.setAttribute('data-error-code', code);
      box.setAttribute('data-trel-client', 'error');
      const codeEl = box.querySelector('.live-error-code');
      const messageEl = box.querySelector('.live-error-message');
      if (codeEl) {
        codeEl.className = 'live-error-code';
        codeEl.textContent = code;
      }
      if (messageEl) {
        messageEl.className = 'live-error-message';
        messageEl.textContent = message;
      }
      if (box.parentElement !== host) host.appendChild(box);
    }
    errorState = { code, message };
    if (errorTimer) window.clearTimeout(errorTimer);
    errorTimer = window.setTimeout(() => {
      errorTimer = 0;
      errorState = null;
      if (box && box.isConnected) box.remove();
    }, 6000);
  }

  function errorFromPayload(data, response, status) {
    const error = data && typeof data === 'object' ? data.error : null;
    if (error && typeof error === 'object') {
      return {
        code: String(error.code || ('preview/http-' + status)),
        message: String(error.message || ('Preview request failed (HTTP ' + status + ')'))
      };
    }
    if (typeof error === 'string' && error) {
      return { code: 'preview/http-' + status, message: error };
    }
    if (data && typeof data.message === 'string' && data.message) {
      return { code: 'preview/http-' + status, message: data.message };
    }
    const statusText = response && response.statusText ? ' ' + response.statusText : '';
    return {
      code: 'preview/http-' + status,
      message: 'Preview request failed (HTTP ' + status + statusText + ')'
    };
  }

  async function fetchWithTimeout(url, options) {
    const controller = typeof AbortController === 'function' ? new AbortController() : null;
    const timer = controller
      ? window.setTimeout(() => {
          try {
            controller.abort();
          } catch (error) {
            /* ignore abort failures */
          }
        }, REQUEST_TIMEOUT_MS)
      : 0;
    try {
      const init = Object.assign({}, options);
      if (controller) init.signal = controller.signal;
      return await fetch(url, init);
    } catch (error) {
      const aborted = !!(error && (error.name === 'AbortError' || (controller && controller.signal && controller.signal.aborted)));
      const wrapped = new Error(aborted ? 'timeout' : 'network');
      wrapped.trelKind = aborted ? 'timeout' : 'network';
      throw wrapped;
    } finally {
      if (timer) window.clearTimeout(timer);
    }
  }

  async function readJsonResponse(response) {
    let text = '';
    try {
      text = await response.text();
    } catch (error) {
      return { failed: true, data: null, invalid: false };
    }
    if (!text) return { failed: false, data: null, invalid: false };
    try {
      return { failed: false, data: JSON.parse(text), invalid: false };
    } catch (error) {
      return { failed: false, data: null, invalid: true };
    }
  }

  function previewToken() {
    const meta = document.querySelector('meta[name="trel-preview-token"]');
    return meta ? (meta.getAttribute('content') || '') : '';
  }

  function requestHeaders() {
    const headers = { 'Content-Type': 'application/json', 'Accept': 'application/json' };
    const token = previewToken();
    if (token) headers['X-Trel-Preview-Token'] = token;
    return headers;
  }

  function showRequestFailure(error, prefix) {
    if (error && error.trelKind === 'timeout') {
      showError({
        code: 'preview/timeout',
        message: (prefix || 'Action') + ' timed out after ' + Math.round(REQUEST_TIMEOUT_MS / 1000) + 's. The page state was kept; try again.'
      });
    } else {
      showError({
        code: 'preview/network',
        message: 'Network error: could not reach the preview server. The page state was kept.'
      });
    }
  }

  async function postAction(node, action, arg) {
    const payload = { node, action };
    if (arg !== undefined && arg !== null) payload.arg = String(arg);
    const seq = ++requestSeq;
    const pendingEntry = pending.get(node);
    if (
      pendingEntry &&
      arg !== undefined &&
      arg !== null &&
      String(pendingEntry.value) === String(arg)
    ) {
      pendingEntry.seq = seq;
      pendingEntry.committed = true;
    }
    let response;
    try {
      response = await fetchWithTimeout('/action', {
        method: 'POST',
        headers: requestHeaders(),
        body: JSON.stringify(payload),
        credentials: 'same-origin',
        cache: 'no-store'
      });
    } catch (error) {
      showRequestFailure(error, 'Action');
      return false;
    }
    const status = typeof response.status === 'number' ? response.status : 0;
    const okStatus = typeof response.ok === 'boolean' ? response.ok : (status >= 200 && status < 300);
    const read = await readJsonResponse(response);
    if (read.failed) {
      showError({ code: 'preview/response', message: 'Could not read the response from the preview server. The page state was kept.' });
      return false;
    }
    if (!okStatus) {
      showError(errorFromPayload(read.data, response, status));
      return false;
    }
    if (read.invalid || !read.data || typeof read.data !== 'object') {
      showError({
        code: 'preview/invalid-response',
        message: 'The preview server returned a non-JSON response (HTTP ' + status + '). The page state was kept.'
      });
      return false;
    }
    // Sequential queue plus sequence guard: never let a stale response overwrite newer state.
    if (seq < appliedSeq) return false;
    const data = read.data;
    if (data.ok && typeof data.html === 'string' && data.html) {
      clearError();
      applyingSeq = seq;
      try {
        if (!morph(data.html)) {
          showError({ code: 'preview/invalid-response', message: 'The preview server returned an empty document. The page state was kept.' });
          return false;
        }
        appliedSeq = seq;
        return true;
      } catch (error) {
        showError({ code: 'preview/render', message: 'Could not apply the updated preview: ' + String((error && error.message) || error) });
        return false;
      } finally {
        applyingSeq = 0;
      }
    }
    if (data.ok) {
      appliedSeq = seq;
      clearError();
      showError({ code: 'preview/no-html', message: 'The session accepted the action, but no preview HTML was returned.' });
      return false;
    }
    // Application-level error: render the returned error state when present, then report the error.
    if (typeof data.html === 'string' && data.html) {
      clearError();
      applyingSeq = seq;
      try {
        if (morph(data.html)) appliedSeq = seq;
      } catch (error) {
        showError({ code: 'preview/render', message: 'Could not apply the updated preview: ' + String((error && error.message) || error) });
        return false;
      } finally {
        applyingSeq = 0;
      }
    }
    showError(errorFromPayload(data, response, status));
    return false;
  }

  async function reloadPage() {
    const seq = ++requestSeq;
    let response;
    try {
      response = await fetchWithTimeout('/', {
        method: 'GET',
        headers: { 'Accept': 'text/html' },
        credentials: 'same-origin',
        cache: 'no-store'
      });
    } catch (error) {
      showRequestFailure(error, 'Reload');
      return false;
    }
    const status = typeof response.status === 'number' ? response.status : 0;
    const okStatus = typeof response.ok === 'boolean' ? response.ok : (status >= 200 && status < 300);
    if (!okStatus) {
      showError({ code: 'preview/http-' + status, message: 'Could not reload the preview (HTTP ' + status + '). The page state was kept.' });
      return false;
    }
    let text = '';
    try {
      text = await response.text();
    } catch (error) {
      showError({ code: 'preview/response', message: 'Could not read the reloaded preview. The page state was kept.' });
      return false;
    }
    if (seq < appliedSeq) return false;
    if (!text) {
      showError({ code: 'preview/invalid-response', message: 'The preview server returned an empty document. The page state was kept.' });
      return false;
    }
    clearError();
    applyingSeq = seq;
    try {
      if (!morph(text)) {
        showError({ code: 'preview/invalid-response', message: 'The preview server returned an empty document. The page state was kept.' });
        return false;
      }
      appliedSeq = seq;
      return true;
    } catch (error) {
      showError({ code: 'preview/render', message: 'Could not apply the reloaded preview: ' + String((error && error.message) || error) });
      return false;
    } finally {
      applyingSeq = 0;
    }
  }

  // ---- Element locators, focus and scroll preservation -----------------------
  function escapeSelector(value) {
    if (window.CSS && typeof window.CSS.escape === 'function') return window.CSS.escape(String(value));
    return String(value).replace(/["\\]/g, '\\$&');
  }

  function describeElement(el) {
    if (!el || el.nodeType !== 1 || !el.tagName) return null;
    const loc = { tag: el.tagName.toLowerCase() };
    if (el.id) loc.id = el.id;
    const node = el.getAttribute('data-node');
    if (node) loc.node = node;
    const arg = el.getAttribute('data-trel-arg');
    if (arg !== null) loc.arg = arg;
    const label = el.getAttribute('aria-label');
    if (label) loc.label = label;
    const name = el.getAttribute('name');
    if (name) loc.name = name;
    if (!loc.id && !loc.node && !loc.name) {
      const classes = el.classList
        ? Array.from(el.classList).filter((c) => c && c.indexOf('is-') !== 0 && c.indexOf('trel--') !== 0)
        : [];
      if (classes.length) loc.classes = classes;
    }
    if (!loc.id && !loc.node && !loc.name && !loc.classes) return null;
    return loc;
  }

  function findElement(loc) {
    if (!loc) return null;
    let selector = null;
    if (loc.id) selector = '[id="' + escapeSelector(loc.id) + '"]';
    else if (loc.node) selector = '[data-node="' + escapeSelector(loc.node) + '"]';
    else if (loc.name) selector = '[name="' + escapeSelector(loc.name) + '"]';
    else if (loc.classes && loc.classes.length) selector = '.' + loc.classes.map((c) => escapeSelector(c)).join('.');
    if (!selector) return null;
    let candidates = Array.from(document.querySelectorAll(selector));
    if (!candidates.length) return null;
    const filter = (test) => {
      const matched = candidates.filter(test);
      if (matched.length) candidates = matched;
    };
    if (loc.tag) filter((el) => el.tagName && el.tagName.toLowerCase() === loc.tag);
    if (loc.arg !== undefined) filter((el) => el.getAttribute('data-trel-arg') === loc.arg);
    if (loc.label) filter((el) => el.getAttribute('aria-label') === loc.label);
    return candidates[0] || null;
  }

  function isVisible(el) {
    if (!el || !el.isConnected) return false;
    if (el.hidden || el.getAttribute('aria-hidden') === 'true') return false;
    if (el.closest && el.closest('[hidden], [inert]')) return false;
    const style = window.getComputedStyle ? window.getComputedStyle(el) : null;
    if (style && (style.display === 'none' || style.visibility === 'hidden')) return false;
    return true;
  }

  function focusableIn(root) {
    if (!root) return [];
    // Filter all descendants so traversal order stays document order even in engines that group selector lists.
    return Array.from(root.querySelectorAll('*')).filter((el) => el.matches(FOCUSABLE_SELECTOR) && !el.disabled && isVisible(el));
  }

  function focusElement(el, selection) {
    if (!el || typeof el.focus !== 'function') return false;
    if (!el.matches('button, input, textarea, select, a[href], [tabindex], [contenteditable="true"]')) {
      try {
        el.setAttribute('tabindex', '-1');
      } catch (error) {
        /* ignore */
      }
    }
    try {
      el.focus({ preventScroll: true });
    } catch (error) {
      try {
        el.focus();
      } catch (fallbackError) {
        return false;
      }
    }
    if (selection && typeof el.setSelectionRange === 'function' && isTextControl(el)) {
      const length = typeof el.value === 'string' ? el.value.length : 0;
      const start = Math.max(0, Math.min(Number(selection.start) || 0, length));
      const end = Math.max(0, Math.min(Number(selection.end) || 0, length));
      try {
        el.setSelectionRange(start, end, selection.dir || undefined);
      } catch (error) {
        /* ignore selection restore failures */
      }
    }
    return document.activeElement === el;
  }

  function captureFocus() {
    const active = document.activeElement;
    if (!active || active === document.body || active === document.documentElement) return null;
    const loc = describeElement(active);
    if (!loc) return null;
    const snapshot = { loc, selection: null };
    try {
      if (isTextControl(active) && typeof active.selectionStart === 'number' && typeof active.selectionEnd === 'number') {
        snapshot.selection = {
          start: active.selectionStart,
          end: active.selectionEnd,
          dir: active.selectionDirection || undefined
        };
      }
    } catch (error) {
      /* ignore selection capture failures */
    }
    return snapshot;
  }

  function captureScroll() {
    const snapshot = { x: window.scrollX || 0, y: window.scrollY || 0, elements: [] };
    if (!document.body) return snapshot;
    const nodes = document.body.querySelectorAll('*');
    for (const el of Array.from(nodes)) {
      if (!el.scrollTop && !el.scrollLeft) continue;
      const loc = describeElement(el);
      if (!loc) continue;
      snapshot.elements.push({ loc, top: el.scrollTop, left: el.scrollLeft });
    }
    return snapshot;
  }

  function restoreScroll(snapshot) {
    if (!snapshot) return;
    try {
      window.scrollTo(snapshot.x, snapshot.y);
    } catch (error) {
      /* ignore */
    }
    for (const item of snapshot.elements) {
      const el = findElement(item.loc);
      if (!el) continue;
      if (el.scrollTop !== item.top) el.scrollTop = item.top;
      if (el.scrollLeft !== item.left) el.scrollLeft = item.left;
    }
  }

  // Native <details open>, <dialog open> and [popover] open state are client-owned; keep them
  // across morphs even though the server HTML does not echo them.
  function captureNativeState() {
    const state = [];
    const collect = (selector, kind) => {
      const list = Array.from(document.querySelectorAll(selector));
      list.forEach((el, index) => {
        let open = false;
        if (kind === 'details') open = !!el.open;
        else if (kind === 'dialog') open = el.hasAttribute('open');
        else {
          try {
            open = typeof el.matches === 'function' && el.matches(':popover-open');
          } catch (error) {
            open = false;
          }
        }
        if (!open) return;
        state.push({ kind, loc: describeElement(el), index });
      });
    };
    collect('details', 'details');
    collect('dialog', 'dialog');
    collect('[popover]', 'popover');
    document.querySelectorAll('[data-trel-popover].is-open').forEach((el) => {
      state.push({ kind: 'popover-open', loc: describeElement(el), index: 0 });
    });
    return state;
  }

  function restoreNativeState(items) {
    if (!items || !items.length) return;
    for (const item of items) {
      let el = item.loc ? findElement(item.loc) : null;
      if (!el) {
        const selector = item.kind === 'popover' ? '[popover]' : item.kind;
        el = document.querySelectorAll(selector)[item.index] || null;
      }
      if (!el) continue;
      if (item.kind === 'popover-open') {
        if (el.hasAttribute && el.hasAttribute('data-trel-popover')) setPopoverOpen(el, true);
      } else if (item.kind === 'details') {
        if (!el.open) el.open = true;
      } else if (item.kind === 'dialog') {
        if (!el.hasAttribute('open')) el.setAttribute('open', '');
      } else {
        try {
          if (typeof el.matches === 'function' && !el.matches(':popover-open') && typeof el.showPopover === 'function') {
            el.showPopover();
          }
        } catch (error) {
          /* ignore popover API limitations */
        }
      }
    }
  }

  // ---- Modal state: background inert/aria-hidden, initial focus, trap, restore ----
  function modalKey(modal) {
    if (!modal) return null;
    const node = modal.getAttribute('data-node');
    if (node) return 'node:' + node;
    if (modal.id) return 'id:' + modal.id;
    const classes = Array.from(modal.classList || [])
      .filter((c) => c.indexOf('is-') !== 0)
      .sort()
      .join('.');
    return 'class:' + classes;
  }

  function activeModal() {
    const modals = Array.from(document.querySelectorAll(MODAL_SELECTOR));
    for (let i = modals.length - 1; i >= 0; i -= 1) {
      const modal = modals[i];
      if (modal.isConnected && !modal.hidden) return modal;
    }
    return null;
  }

  function focusInitial(modal) {
    if (!modal) return false;
    const firstVisible = (selector) => {
      const nodes = Array.from(modal.querySelectorAll('*'));
      for (const node of nodes) {
        if (!node.matches || !node.matches(selector)) continue;
        if (!node.disabled && isVisible(node)) return node;
      }
      return null;
    };
    let target = null;
    if (modal.matches && modal.matches('.trel-command')) target = firstVisible('.trel-command-input');
    if (!target) target = firstVisible('[autofocus]');
    if (!target) {
      target = firstVisible(
        'input:not([type="hidden"]):not([type="checkbox"]):not([type="radio"]):not(:disabled), textarea:not(:disabled), select:not(:disabled)'
      );
    }
    if (!target && modal.matches && modal.matches('[role="alertdialog"], .confirm-dialog, .confirm-wrap')) {
      target = firstVisible('.btn--primary:not(:disabled), .btn:not(:disabled), button:not(:disabled)');
    }
    if (!target) target = firstVisible(FOCUSABLE_SELECTOR);
    if (target) return focusElement(target, null);
    return focusElement(modal, null);
  }

  function rememberTrigger(target) {
    if (!target || target.nodeType !== 1) return;
    // Actions inside an open modal keep the original opener for focus restoration.
    if (activeModal()) return;
    const loc = describeElement(target);
    if (loc) lastTrigger = loc;
  }

  function restoreTriggerFocus() {
    const trigger = findElement(lastTrigger);
    if (trigger) {
      if (focusElement(trigger, null)) return true;
      const child = trigger.querySelector('button:not(:disabled), a[href], input:not(:disabled), [tabindex]:not([tabindex="-1"])');
      if (child && focusElement(child, null)) return true;
    }
    const fallback = document.querySelector(
      '.trel-appbar .btn--primary:not(:disabled), .trel-appbar .icon-btn:not(:disabled), .toolbar .btn--primary:not(:disabled), .toolbar .btn:not(:disabled), main .btn--primary:not(:disabled)'
    );
    return fallback ? focusElement(fallback, null) : false;
  }

  function markBackground(el) {
    if (!el || el.nodeType !== 1 || backgroundState.has(el)) return;
    const prev = {
      inert: el.hasAttribute('inert'),
      ariaHidden: el.hasAttribute('aria-hidden') ? el.getAttribute('aria-hidden') : null
    };
    backgroundState.set(el, prev);
    el.setAttribute('inert', '');
    try {
      el.inert = true;
    } catch (error) {
      /* ignore inert property support */
    }
    el.setAttribute('aria-hidden', 'true');
  }

  function syncModalBackground(modal) {
    const previous = backgroundState;
    backgroundState = new Map();
    previous.forEach((prev, el) => {
      if (!el.isConnected) return;
      if (prev.inert) {
        el.setAttribute('inert', '');
        try {
          el.inert = true;
        } catch (error) {
          /* ignore */
        }
      } else {
        el.removeAttribute('inert');
        try {
          el.inert = false;
        } catch (error) {
          /* ignore */
        }
      }
      if (prev.ariaHidden === null) el.removeAttribute('aria-hidden');
      else el.setAttribute('aria-hidden', prev.ariaHidden);
    });
    if (!modal || !document.body) return;
    let node = modal;
    while (node && node !== document.body && node.parentElement) {
      const parent = node.parentElement;
      for (const sibling of Array.from(parent.children)) {
        if (sibling === node) continue;
        if (sibling.tagName === 'SCRIPT' || sibling.tagName === 'STYLE' || sibling.tagName === 'LINK') continue;
        markBackground(sibling);
      }
      node = parent;
    }
  }

  function syncScrollLock(modal) {
    const root = document.documentElement;
    if (!root || !root.classList) return;
    if (modal) root.classList.add('trel-scroll-lock');
    else root.classList.remove('trel-scroll-lock');
  }

  function applyModalState(options) {
    const opts = options || {};
    const beforeKey = Object.prototype.hasOwnProperty.call(opts, 'beforeKey') ? opts.beforeKey : lastModalKey;
    const focusSnap = opts.focusSnap || null;
    const modal = activeModal();
    const nextKey = modalKey(modal);
    const opening = !!modal && nextKey !== beforeKey;
    const closing = !modal && !!beforeKey;
    let focused = false;
    if (modal) {
      if (opening) {
        // Clear any previous modal's background before moving focus into the new modal.
        syncModalBackground(null);
        focused = focusInitial(modal);
      } else if (focusSnap && focusSnap.loc) {
        const restored = findElement(focusSnap.loc);
        if (restored && modal.contains(restored) && isVisible(restored)) {
          focused = focusElement(restored, focusSnap.selection);
        }
      }
      if (!focused) {
        const active = document.activeElement;
        const inside = !!active && active !== document.body && modal.contains(active);
        if (!inside) focused = focusInitial(modal);
      }
      syncModalBackground(modal);
    } else {
      // Remove inert/aria-hidden before restoring focus to a background trigger.
      syncModalBackground(null);
      if (closing) {
        focused = restoreTriggerFocus();
      } else if (focusSnap && focusSnap.loc) {
        const restored = findElement(focusSnap.loc);
        if (restored) focused = focusElement(restored, focusSnap.selection);
      }
    }
    lastModalKey = nextKey;
    syncScrollLock(modal);
    return { modal, nextKey, opening, closing, focused };
  }

  function findCloseControl(modal) {
    const selectors = [
      '[data-node$="/cancel"]',
      '[data-node*="/cancel"]',
      '[data-node$="/close"]',
      '[data-node*="/close"]',
      '[data-node$="/dismiss"]',
      '[data-node*="/dismiss"]',
      '[data-trel-action="close"]',
      '[data-trel-action="cancel"]',
      '[aria-label="Close"]',
      '[aria-label="Dismiss"]'
    ];
    for (const selector of selectors) {
      const el = modal.querySelector(selector);
      if (el && !el.disabled && el.getAttribute('aria-disabled') !== 'true') return el;
    }
    return null;
  }

  function trapFocus(event, modal) {
    const focusable = focusableIn(modal);
    if (!focusable.length) {
      event.preventDefault();
      focusInitial(modal);
      return;
    }
    const active = document.activeElement;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (!modal.contains(active) || focusable.indexOf(active) === -1) {
      event.preventDefault();
      focusElement(event.shiftKey ? last : first, null);
      return;
    }
    if (event.shiftKey) {
      if (active === first) {
        event.preventDefault();
        focusElement(last, null);
      }
    } else if (active === last) {
      event.preventDefault();
      focusElement(first, null);
    }
  }

  // ---- DOM morph -------------------------------------------------------------
  function isTextControl(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.tagName === 'TEXTAREA') return true;
    if (el.tagName !== 'INPUT') return false;
    const type = (el.getAttribute('type') || 'text').toLowerCase();
    return [
      'text',
      'search',
      'password',
      'email',
      'url',
      'tel',
      'number',
      'time',
      'date',
      'datetime-local',
      'month',
      'week'
    ].indexOf(type) !== -1;
  }

  function isPendingControl(el) {
    return isTextControl(el) || (el && el.tagName === 'INPUT' && (el.getAttribute('type') || '').toLowerCase() === 'range');
  }

  function desiredValue(to) {
    if (to.tagName === 'TEXTAREA') return to.value !== undefined ? to.value : (to.textContent || '');
    if (to.tagName === 'INPUT') {
      const attr = to.getAttribute('value');
      return attr !== null ? attr : (to.value || '');
    }
    return to.value;
  }

  function restoreControlValue(from, value, withSelection) {
    if (from.value === value) return;
    const start = withSelection ? from.selectionStart : null;
    const end = withSelection ? from.selectionEnd : null;
    const dir = withSelection ? from.selectionDirection : null;
    from.value = value;
    if (withSelection && typeof start === 'number' && typeof end === 'number' && typeof from.setSelectionRange === 'function') {
      try {
        from.setSelectionRange(start, end, dir || undefined);
      } catch (error) {
        /* ignore selection restore failures */
      }
    }
  }

  function syncSliderOut(from, value) {
    if (!from || from.tagName !== 'INPUT') return;
    if ((from.getAttribute('type') || '').toLowerCase() !== 'range') return;
    const key = from.getAttribute('data-node');
    if (!key) return;
    const out = document.querySelector('[data-slider-out="' + escapeSelector(key) + '"]');
    if (out) out.textContent = String(value) + (from.getAttribute('data-suffix') || '');
  }

  function syncSliderOutputs() {
    for (const input of Array.from(document.querySelectorAll('input[type="range"][data-node]'))) {
      syncSliderOut(input, input.value);
    }
  }

  function syncPendingControl(from, desired) {
    const key = from.getAttribute('data-node');
    if (!key || !pending.has(key)) return false;
    const entry = pending.get(key);
    // A response owns the local value only when this exact value was sent by that request.
    const owned = !!applyingSeq && entry.seq === applyingSeq;
    const stale = !!applyingSeq && !owned;
    if (!stale && (owned || entry.committed || String(entry.value) === String(desired))) {
      pending.delete(key);
      restoreControlValue(from, desired, true);
      syncSliderOut(from, desired);
    } else {
      // Preserve an in-progress edit or a newer queued/unsent value over a stale response.
      restoreControlValue(from, entry.value, true);
      syncSliderOut(from, entry.value);
    }
    return true;
  }

  function syncControlState(from, to) {
    if (!from || from.nodeType !== 1) return;
    const tag = from.tagName;
    if (tag === 'INPUT') {
      const type = (from.getAttribute('type') || 'text').toLowerCase();
      if (type === 'checkbox' || type === 'radio') {
        from.checked = to.hasAttribute('checked');
        return;
      }
      const desired = desiredValue(to);
      const key = from.getAttribute('data-node');
      if (isPendingControl(from) && key && syncPendingControl(from, desired)) return;
      restoreControlValue(from, desired, false);
      syncSliderOut(from, desired);
      return;
    }
    if (tag === 'TEXTAREA') {
      const desired = desiredValue(to);
      const key = from.getAttribute('data-node');
      if (key && syncPendingControl(from, desired)) return;
      restoreControlValue(from, desired, false);
      return;
    }
    if (tag === 'SELECT') {
      const desired = to.value;
      if (desired !== undefined && from.value !== desired) {
        from.value = desired;
        if (from.value !== desired) from.selectedIndex = to.selectedIndex;
      }
    }
  }

  function syncAttributes(from, to) {
    const nodeKey = from.tagName === 'INPUT' ? from.getAttribute('data-node') : null;
    // Never let the server's value attribute clobber a dirty control mid-edit.
    const skipValue = !!(nodeKey && pending.has(nodeKey));
    for (let i = from.attributes.length - 1; i >= 0; i -= 1) {
      const name = from.attributes[i].name;
      if (skipValue && name === 'value') continue;
      if (!to.hasAttribute(name)) from.removeAttribute(name);
    }
    for (const attr of Array.from(to.attributes)) {
      if (skipValue && attr.name === 'value') continue;
      if (from.getAttribute(attr.name) !== attr.value) from.setAttribute(attr.name, attr.value);
    }
  }

  function keyOf(node) {
    if (!node || node.nodeType !== 1) return null;
    if (node.id) return '#' + node.id;
    const explicitKey = node.getAttribute('data-trel-key');
    if (explicitKey) return 'k:' + explicitKey;
    const nodeId = node.getAttribute('data-node');
    if (!nodeId) return null;
    const arg = node.getAttribute('data-trel-arg');
    const label = node.getAttribute('aria-label');
    return '@' + nodeId + '|' + (arg === null ? '' : arg) + '|' + (label === null ? '' : label) + '|' + node.tagName;
  }

  function compatible(from, to) {
    if (!from || !to) return false;
    if (from.nodeType !== to.nodeType) return false;
    if (from.nodeType === 1 && from.tagName !== to.tagName) return false;
    return true;
  }

  function morphNode(from, to) {
    if (!compatible(from, to)) return false;
    if (from.nodeType !== 1) {
      if (from.nodeValue !== to.nodeValue) from.nodeValue = to.nodeValue;
      return true;
    }
    if (from.tagName === 'SCRIPT' || from.tagName === 'STYLE') return true;
    const control = from.tagName === 'INPUT' || from.tagName === 'TEXTAREA' || from.tagName === 'SELECT';
    if (!control && typeof from.isEqualNode === 'function' && from.isEqualNode(to)) return true;
    syncAttributes(from, to);
    if (from.tagName === 'INPUT' || from.tagName === 'TEXTAREA') {
      syncControlState(from, to);
      return true;
    }
    morphChildren(from, to);
    if (from.tagName === 'SELECT') syncControlState(from, to);
    return true;
  }

  function morphChildren(fromParent, toParent) {
    const existing = Array.from(fromParent.childNodes);
    const used = new Set();
    const keyed = new Map();
    for (const node of existing) {
      const key = keyOf(node);
      if (!key) continue;
      if (!keyed.has(key)) keyed.set(key, []);
      keyed.get(key).push(node);
    }
    const takeKeyed = (key) => {
      const list = keyed.get(key);
      if (!list) return null;
      for (const node of list) {
        if (!used.has(node)) return node;
      }
      return null;
    };
    const targets = Array.from(toParent.childNodes);
    let cursor = fromParent.firstChild;
    const inlineEditor = existing.find(
      (node) =>
        node.nodeType === 1 &&
        node.classList &&
        node.classList.contains('inline-edit') &&
        node.getAttribute('data-trel-finished') !== 'true'
    );
    for (const toChild of targets) {
      // Keep an in-progress inline cell editor alive across unrelated updates.
      if (inlineEditor && !used.has(inlineEditor)) {
        const isCellTarget =
          toChild.nodeType === 1 &&
          (toChild.tagName === 'TD' ||
            (toChild.classList && (toChild.classList.contains('cell-title') || toChild.classList.contains('cell-mono'))));
        if (isCellTarget) {
          used.add(inlineEditor);
          if (cursor === inlineEditor) cursor = cursor.nextSibling;
          continue;
        }
      }
      // Never re-inject the bootstrap script; keep the live one in place.
      if (toChild.nodeType === 1 && toChild.tagName === 'SCRIPT') {
        const script = existing.find((node) => !used.has(node) && node.nodeType === 1 && node.tagName === 'SCRIPT');
        if (script) used.add(script);
        continue;
      }
      const key = keyOf(toChild);
      let match = null;
      if (key) {
        const candidate = takeKeyed(key);
        if (candidate && compatible(candidate, toChild)) match = candidate;
      } else {
        let scan = cursor;
        while (scan) {
          if (!used.has(scan) && compatible(scan, toChild) && !keyOf(scan)) {
            match = scan;
            break;
          }
          scan = scan.nextSibling;
        }
      }
      if (!match) {
        const clone = toChild.cloneNode(true);
        fromParent.insertBefore(clone, cursor);
        used.add(clone);
        continue;
      }
      used.add(match);
      if (match !== cursor) fromParent.insertBefore(match, cursor);
      else cursor = cursor.nextSibling;
      if (!morphNode(match, toChild)) {
        const replacement = toChild.cloneNode(true);
        fromParent.insertBefore(replacement, match);
        used.add(replacement);
        match.remove();
      }
    }
    for (const node of Array.from(fromParent.childNodes)) {
      if (!used.has(node)) node.remove();
    }
  }

  function morph(html) {
    if (typeof html !== 'string' || !html) return false;
    const doc = new DOMParser().parseFromString(html, 'text/html');
    if (!doc || !doc.body || !document.body) return false;
    const focusSnap = captureFocus();
    const scrollSnap = captureScroll();
    const nativeSnap = captureNativeState();
    const beforeKey = modalKey(activeModal());
    if (doc.title) document.title = doc.title;
    if (doc.body.className !== document.body.className) document.body.className = doc.body.className;
    for (const attr of ['data-trel-submit-on-enter', 'data-trel-submit-actions']) {
      const value = doc.body.getAttribute(attr);
      if (value === null) document.body.removeAttribute(attr);
      else document.body.setAttribute(attr, value);
    }
    readSubmitConfig();
    morphChildren(document.body, doc.body);
    restoreNativeState(nativeSnap);
    syncSliderOutputs();
    initInteractiveState();
    applyModalState({ beforeKey, focusSnap });
    restoreScroll(scrollSnap);
    return true;
  }

  // ---- Click, input, change, keyboard ---------------------------------------
  function isClickableControl(target) {
    if (target.classList && target.classList.contains('trel-menu-item--static')) return false;
    return target.matches(
      'button, .btn, .icon-btn, .th-btn, .trel-segment, .trel-menu-item, .trel-crumb, .trel-chip, .tab, .trel-nav-item, .checkbox, .switch, .radio, [role="button"], [role="tab"], [role="checkbox"], [role="switch"], [role="radio"], [role="menuitem"]'
    );
  }

  function parseOptions(raw) {
    const text = (raw || '').replace(/^\s*options\s*:\s*/i, '');
    return text
      .split(',')
      .map((part) => part.trim())
      .filter(Boolean);
  }

  function nextOption(target) {
    const options = parseOptions(target.getAttribute('data-options') || target.getAttribute('title') || '');
    if (!options.length) return null;
    const valueEl = target.querySelector('.select-inline__value, .select-value');
    const current = target.classList.contains('badge') ? target.textContent.trim() : (valueEl ? valueEl.textContent.trim() : '');
    const index = options.findIndex((option) => option.toLowerCase() === current.toLowerCase());
    return options[(index + 1) % options.length];
  }

  function isDisabledControl(el) {
    if (!el || el.nodeType !== 1) return true;
    if (el.disabled === true) return true;
    if (
      el.getAttribute &&
      (el.getAttribute('aria-disabled') === 'true' ||
        !!(el.classList && el.classList.contains('is-disabled')))
    ) {
      return true;
    }
    if (el.closest) {
      const ancestor = el.closest('[disabled], [aria-disabled="true"], .is-disabled');
      if (ancestor && ancestor !== el) return true;
    }
    return false;
  }

  function startInlineEdit(cell, node, action) {
    if (action !== 'set-text' && action !== 'set-value') return false;
    if (isDisabledControl(cell)) return false;
    if (document.querySelector('.inline-edit')) return false;
    const raw = cell.getAttribute('data-value') || '';
    const cellLoc = describeElement(cell);
    const input = document.createElement('input');
    input.className = 'inline-edit';
    input.type = 'text';
    input.value = raw;
    input.setAttribute('aria-label', 'Edit value');
    cell.replaceWith(input);
    input.focus({ preventScroll: true });
    input.select();
    let finished = false;
    const cancel = () => {
      if (finished) return;
      finished = true;
      input.setAttribute('data-trel-finished', 'true');
      enqueue(async () => {
        await reloadPage();
        const restored = findElement(cellLoc);
        if (restored) focusElement(restored, null);
      });
    };
    const commit = () => {
      if (finished) return;
      finished = true;
      input.setAttribute('data-trel-finished', 'true');
      const value = input.value;
      enqueue(() => postAction(node, action, value));
    };
    input.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') {
        event.preventDefault();
        commit();
      } else if (event.key === 'Escape') {
        event.preventDefault();
        cancel();
      }
    });
    input.addEventListener('blur', () => {
      if (!finished) commit();
    });
    return true;
  }

  function activateControl(target, event) {
    if (!target || !target.matches || target.matches('input, textarea, select')) return false;
    const node = target.getAttribute('data-node');
    if (!node) return false;
    if (isDisabledControl(target)) return false;
    const explicitAction = target.getAttribute('data-trel-action');
    if (explicitAction) {
      if (event) event.preventDefault();
      if (
        target.matches('.cell-title[data-editable="true"], .cell-mono[data-editable="true"]') &&
        (explicitAction === 'set-text' || explicitAction === 'set-value')
      ) {
        return startInlineEdit(target, node, explicitAction);
      }
      rememberTrigger(target);
      // An explicit control action on the same node (for example Clear) supersedes dirty edits.
      if (pending.has(node)) pending.delete(node);
      if (explicitAction === 'set-value' && target.matches('.select-inline, .select, .badge')) {
        const next = nextOption(target);
        if (next !== null) enqueue(() => postAction(node, 'set-value', next));
        return true;
      }
      enqueue(() => postAction(node, explicitAction, target.getAttribute('data-trel-arg')));
      return true;
    }
    // Controls only send requests for actions declared in the rendered markup.
    return false;
  }

  // ---- Roving tabindex / roving helpers --------------------------------------
  function setRoving(items, active) {
    for (const item of items) {
      if (!item || !item.setAttribute) continue;
      item.setAttribute('tabindex', item === active ? '0' : '-1');
    }
  }

  function visibleTreeItems(tree) {
    if (!tree) return [];
    return Array.from(tree.querySelectorAll('.trel-tree-item, [role="treeitem"]')).filter((item) => {
      if (item.hidden) return false;
      if (item.closest && item.closest('[hidden]')) return false;
      return true;
    });
  }

  function treeGroupOf(item) {
    if (!item) return null;
    for (const child of Array.from(item.children || [])) {
      if (child.classList && child.classList.contains('trel-tree-group')) return child;
    }
    return null;
  }

  function setTreeExpanded(item, expanded) {
    const group = treeGroupOf(item);
    if (!group) return false;
    group.hidden = !expanded;
    item.setAttribute('aria-expanded', expanded ? 'true' : 'false');
    if (!expanded && group.contains(document.activeElement)) {
      try {
        item.focus({ preventScroll: true });
      } catch (error) {
        /* ignore */
      }
    }
    return true;
  }

  function handleTreeKeys(event, target) {
    const tree = target.closest('.trel-tree');
    if (!tree) return false;
    const items = visibleTreeItems(tree);
    if (!items.length) return false;
    const index = items.indexOf(target);
    if (index < 0) return false;
    const group = treeGroupOf(target);
    const expanded = group ? !group.hidden : false;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = items[Math.min(items.length - 1, index + 1)];
      setRoving(items, next);
      focusElement(next, null);
      return true;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = items[Math.max(0, index - 1)];
      setRoving(items, prev);
      focusElement(prev, null);
      return true;
    }
    if (event.key === 'Home') {
      event.preventDefault();
      setRoving(items, items[0]);
      focusElement(items[0], null);
      return true;
    }
    if (event.key === 'End') {
      event.preventDefault();
      const last = items[items.length - 1];
      setRoving(items, last);
      focusElement(last, null);
      return true;
    }
    if (event.key === 'ArrowRight') {
      if (group) {
        event.preventDefault();
        if (!expanded) {
          setTreeExpanded(target, true);
        } else {
          const child = visibleTreeItems(tree).find((item) => item !== target && item.parentElement === group);
          if (child) {
            const nextItems = visibleTreeItems(tree);
            setRoving(nextItems, child);
            focusElement(child, null);
          }
        }
        return true;
      }
      return false;
    }
    if (event.key === 'ArrowLeft') {
      if (group && expanded) {
        event.preventDefault();
        setTreeExpanded(target, false);
        return true;
      }
      const parentItem =
        target.parentElement && target.parentElement.closest
          ? target.parentElement.closest('.trel-tree-item')
          : null;
      if (parentItem) {
        event.preventDefault();
        const nextItems = visibleTreeItems(tree);
        setRoving(nextItems, parentItem);
        focusElement(parentItem, null);
        return true;
      }
      return false;
    }
    if (event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar') {
      if (group) {
        event.preventDefault();
        setTreeExpanded(target, !expanded);
        return true;
      }
      return false;
    }
    return false;
  }

  // ---- Command palette filtering + active-descendant -------------------------
  function commandItems(command) {
    if (!command) return [];
    return Array.from(
      command.querySelectorAll('[data-trel-command-item], .trel-command-list [role="menuitem"]')
    );
  }

  function commandVisibleItems(command) {
    return commandItems(command).filter(
      (item) => !item.hidden && !item.disabled && item.getAttribute('aria-disabled') !== 'true' && !isDisabledControl(item)
    );
  }

  function setCommandActive(command, item, scroll) {
    if (!command) return;
    const input = command.querySelector('.trel-command-input');
    for (const candidate of commandItems(command)) {
      if (candidate === item) candidate.classList.add('is-active');
      else candidate.classList.remove('is-active');
    }
    if (input) {
      if (item && item.id) input.setAttribute('aria-activedescendant', item.id);
      else input.removeAttribute('aria-activedescendant');
      input.setAttribute('aria-expanded', item ? 'true' : 'false');
    }
    if (item && scroll && typeof item.scrollIntoView === 'function') {
      try {
        item.scrollIntoView({ block: 'nearest' });
      } catch (error) {
        /* ignore */
      }
    }
  }

  function filterCommands(command, preferred) {
    if (!command) return null;
    const input = command.querySelector('.trel-command-input');
    const query = input ? input.value.trim().toLowerCase() : '';
    const items = commandItems(command);
    let active = preferred || null;
    for (const item of items) {
      const text = (item.textContent || '').toLowerCase();
      const show = !query || text.indexOf(query) !== -1;
      item.hidden = !show;
      item.classList.remove('is-active');
    }
    if (active && (active.hidden || active.disabled)) active = null;
    if (!active) active = commandVisibleItems(command)[0] || null;
    setCommandActive(command, active, false);
    return active;
  }

  function handleCommandKeys(event, input) {
    const command = input.closest('[data-trel-command]');
    if (!command) return false;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const items = commandVisibleItems(command);
      if (!items.length) return true;
      const current = items.find((item) => item.classList.contains('is-active')) || null;
      const index = current ? items.indexOf(current) : -1;
      const delta = event.key === 'ArrowDown' ? 1 : -1;
      setCommandActive(command, items[(index + delta + items.length) % items.length], true);
      return true;
    }
    if (event.key === 'Enter') {
      const items = commandVisibleItems(command);
      const active = items.find((item) => item.classList.contains('is-active')) || items[0];
      if (!active) return false;
      event.preventDefault();
      active.click();
      return true;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      resetCommandPalette(command);
      return true;
    }
    return false;
  }

  function resetCommandPalette(command) {
    if (!command) return false;
    const input = command.querySelector('.trel-command-input');
    if (!input) return false;
    input.value = '';
    const commandNode = input.getAttribute('data-node');
    if (commandNode) pending.delete(commandNode);
    filterCommands(command, null);
    if (document.activeElement !== input) focusElement(input, null);
    return true;
  }

  // ---- Tag input, masked input and OTP helpers -------------------------------
  function parseTagList(raw) {
    return String(raw || '')
      .split(',')
      .map((part) => part.trim())
      .filter(Boolean);
  }

  function currentTagList(container) {
    const items = Array.from(container.querySelectorAll('.trel-tag-item'));
    if (items.length) {
      return items
        .map((item) => item.getAttribute('data-tag') || (item.textContent || '').trim())
        .filter(Boolean);
    }
    return parseTagList(container.getAttribute('data-tags') || '');
  }

  function tagInputContext(container) {
    if (!container) return null;
    const input = container.querySelector('.trel-tag-field');
    if (!input) return null;
    const node = input.getAttribute('data-node');
    if (!node) return null;
    if (input.getAttribute('data-trel-action') !== 'set-text') return null;
    if (isDisabledControl(input) || isDisabledControl(container)) return null;
    return { input: input, node: node };
  }

  function submitTagList(container, tags) {
    const context = tagInputContext(container);
    if (!context) return null;
    const normalized = [];
    for (const tag of tags) {
      const clean = String(tag || '').trim();
      if (clean && normalized.indexOf(clean) === -1) normalized.push(clean);
    }
    const raw = normalized.join(', ');
    container.setAttribute('data-tags', raw);
    for (const item of Array.from(container.querySelectorAll('.trel-tag-item'))) item.remove();
    for (const tag of normalized) {
      const span = document.createElement('span');
      span.className = 'trel-tag-item';
      span.setAttribute('data-tag', tag);
      const label = document.createElement('span');
      label.className = 'trel-tag-label';
      label.textContent = tag;
      span.appendChild(label);
      const button = document.createElement('button');
      button.className = 'trel-tag-remove';
      button.type = 'button';
      button.setAttribute('data-tag-remove', '');
      button.setAttribute('data-node', context.node);
      button.setAttribute('data-trel-action', 'set-text');
      button.setAttribute('aria-label', 'Remove ' + tag);
      button.textContent = '×';
      span.appendChild(button);
      if (context.input && context.input.parentElement === container) container.insertBefore(span, context.input);
      else container.appendChild(span);
    }
    enqueueAction(context.node, 'set-text', raw);
    return raw;
  }

  function handleTagKeys(event, input) {
    const container = input.closest('[data-trel-tag-input]');
    if (!container) return false;
    if (!tagInputContext(container)) return false;
    if (event.key === 'Enter' || event.key === ',' || event.key === '，') {
      event.preventDefault();
      const parts = parseTagList(input.value);
      if (parts.length) {
        const tags = currentTagList(container);
        for (const part of parts) tags.push(part);
        const raw = submitTagList(container, tags);
        if (raw !== null) input.value = '';
      }
      return true;
    }
    if (event.key === 'Backspace' && !input.value) {
      event.preventDefault();
      const tags = currentTagList(container);
      if (tags.length) {
        tags.pop();
        submitTagList(container, tags);
      }
      return true;
    }
    return false;
  }

  function maskCharKind(ch) {
    if (ch === 'X' || ch === 'x') return 'alnum';
    if (ch === '9' || ch === '0') return 'digit';
    if (ch === 'A' || ch === 'a') return 'alpha';
    return 'literal';
  }

  function maskCharMatches(kind, ch) {
    if (kind === 'digit') return /[0-9]/.test(ch);
    if (kind === 'alpha') return /[A-Za-z]/.test(ch);
    if (kind === 'alnum') return /[A-Za-z0-9]/.test(ch);
    return false;
  }

  function applyMask(mask, raw) {
    const pattern = Array.from(String(mask || ''));
    const source = Array.from(String(raw || ''));
    if (!pattern.length) return source.join('');
    let out = '';
    let p = 0;
    let s = 0;
    while (p < pattern.length) {
      const kind = maskCharKind(pattern[p]);
      if (kind === 'literal') {
        const remaining = source.slice(s).some((ch) => /[A-Za-z0-9]/.test(ch));
        if (!remaining) break;
        out += pattern[p];
        if (s < source.length && source[s] === pattern[p]) s += 1;
        p += 1;
        continue;
      }
      while (s < source.length && !maskCharMatches(kind, source[s])) s += 1;
      if (s >= source.length) break;
      const ch = source[s];
      out += kind === 'alpha' || kind === 'alnum' ? ch.toUpperCase() : ch;
      s += 1;
      p += 1;
    }
    return out;
  }

  function formatMaskedInput(el) {
    const mask = el.getAttribute('data-mask') || '';
    if (!mask) return;
    const raw = el.value || '';
    const formatted = applyMask(mask, raw);
    if (formatted === raw) return;
    const caret = typeof el.selectionStart === 'number' ? el.selectionStart : raw.length;
    let consumed = 0;
    for (let i = 0; i < raw.length && i < caret; i += 1) {
      if (/[A-Za-z0-9]/.test(raw[i])) consumed += 1;
    }
    el.value = formatted;
    let position = 0;
    let count = 0;
    for (const ch of Array.from(formatted)) {
      if (count >= consumed) break;
      if (/[A-Za-z0-9]/.test(ch)) count += 1;
      position += ch.length;
    }
    if (typeof el.setSelectionRange === 'function') {
      try {
        el.setSelectionRange(position, position);
      } catch (error) {
        /* ignore */
      }
    }
  }

  function sanitizeOtpValue(value, length) {
    const digits = String(value || '').replace(/[^0-9]/g, '');
    const limit = Number(length) > 0 ? Number(length) : 64;
    return digits.slice(0, limit);
  }

  function moveOtpCaret(el, position) {
    if (typeof el.setSelectionRange !== 'function') return;
    const length = el.value.length;
    const pos = Math.max(0, Math.min(Number(position) || 0, length));
    try {
      el.setSelectionRange(pos, pos);
    } catch (error) {
      /* ignore */
    }
  }

  function sanitizeOtpInput(el) {
    const limit = Number(el.getAttribute('data-otp-length') || el.getAttribute('maxlength')) || 64;
    const raw = el.value || '';
    const clean = sanitizeOtpValue(raw, limit);
    if (clean === raw) return;
    const caret = typeof el.selectionStart === 'number' ? el.selectionStart : raw.length;
    let kept = 0;
    for (let i = 0; i < raw.length && i < caret; i += 1) {
      if (/[0-9]/.test(raw[i])) kept += 1;
    }
    el.value = clean;
    moveOtpCaret(el, kept);
  }

  function handleOtpKey(event, el) {
    const limit = Number(el.getAttribute('data-otp-length') || el.getAttribute('maxlength')) || el.value.length;
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      let start = typeof el.selectionStart === 'number' ? el.selectionStart : 0;
      let end = typeof el.selectionEnd === 'number' ? el.selectionEnd : start;
      if (start !== end) {
        start = event.key === 'ArrowLeft' ? start : end;
      } else {
        start += event.key === 'ArrowLeft' ? -1 : 1;
      }
      moveOtpCaret(el, start);
      return true;
    }
    if (event.key === 'Home' || event.key === 'End' || event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      moveOtpCaret(el, event.key === 'End' || event.key === 'ArrowDown' ? limit : 0);
      return true;
    }
    if (event.key === 'Backspace' || event.key === 'Delete') {
      const start = typeof el.selectionStart === 'number' ? el.selectionStart : el.value.length;
      const end = typeof el.selectionEnd === 'number' ? el.selectionEnd : start;
      if (start !== end) return false;
      event.preventDefault();
      if (event.key === 'Backspace') {
        if (start <= 0) return true;
        el.value = el.value.slice(0, start - 1) + el.value.slice(start);
        moveOtpCaret(el, start - 1);
      } else {
        if (start >= el.value.length) return true;
        el.value = el.value.slice(0, start) + el.value.slice(start + 1);
        moveOtpCaret(el, start);
      }
      if (typeof Event === 'function') el.dispatchEvent(new Event('input', { bubbles: true }));
      return true;
    }
    return false;
  }

  function handleOtpPaste(event, el) {
    const data = event.clipboardData ? event.clipboardData.getData('text') : '';
    if (typeof data !== 'string') return;
    event.preventDefault();
    const limit = Number(el.getAttribute('data-otp-length') || el.getAttribute('maxlength')) || 64;
    const start = typeof el.selectionStart === 'number' ? el.selectionStart : el.value.length;
    const end = typeof el.selectionEnd === 'number' ? el.selectionEnd : start;
    const incoming = sanitizeOtpValue(data, limit);
    const next = sanitizeOtpValue((el.value || '').slice(0, start) + incoming + (el.value || '').slice(end), limit);
    el.value = next;
    moveOtpCaret(el, Math.min(start + incoming.length, next.length));
    if (typeof Event === 'function') el.dispatchEvent(new Event('input', { bubbles: true }));
  }

  // ---- Upload, context menu and popover helpers ------------------------------
  function describeFiles(files) {
    const names = [];
    for (const file of Array.from(files || [])) {
      if (file && file.name) names.push(String(file.name));
      else if (typeof file === 'string' && file) names.push(file);
    }
    if (!names.length) return '';
    const summary = names.join(', ');
    return summary.length > 240 ? summary.slice(0, 237) + '...' : summary;
  }

  function uploadActionAllowed(root) {
    if (!root || isDisabledControl(root)) return false;
    return !!root.getAttribute('data-trel-action');
  }

  function openUploadPicker(root) {
    if (!uploadActionAllowed(root)) return;
    const input = root.querySelector('[data-trel-upload-input], input[type="file"]');
    if (input && typeof input.click === 'function') {
      try {
        input.click();
      } catch (error) {
        /* ignore */
      }
    }
  }

  function submitUpload(root, files) {
    if (!uploadActionAllowed(root)) return false;
    const action = root.getAttribute('data-trel-action');
    const node = root.getAttribute('data-node');
    const summary = describeFiles(files);
    if (!action || !node || !summary) return false;
    let selected = root.querySelector('.trel-upload-selected');
    if (!selected) {
      selected = document.createElement('span');
      selected.className = 'trel-upload-selected';
      root.appendChild(selected);
    }
    selected.textContent = summary;
    enqueueAction(node, action, summary);
    return true;
  }

  function contextMenuItems(menu) {
    if (!menu) return [];
    return Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
  }

  function openContextMenu(menu, x, y) {
    if (!menu) return false;
    menu.hidden = false;
    menu.classList.add('is-open');
    menu.setAttribute('data-context-open', 'true');
    menu.style.position = 'fixed';
    const vw = window.innerWidth || (document.documentElement && document.documentElement.clientWidth) || 0;
    const vh = window.innerHeight || (document.documentElement && document.documentElement.clientHeight) || 0;
    const width = menu.offsetWidth || 220;
    const height = menu.offsetHeight || 160;
    const left = Math.max(4, Math.min(Number(x) || 0, Math.max(4, vw - width - 4)));
    const top = Math.max(4, Math.min(Number(y) || 0, Math.max(4, vh - height - 4)));
    menu.style.left = left + 'px';
    menu.style.top = top + 'px';
    const items = contextMenuItems(menu);
    setRoving(items, items[0] || null);
    if (items[0]) focusElement(items[0], null);
    lastContextMenu = menu;
    return true;
  }

  function closeContextMenu() {
    const menu = lastContextMenu;
    lastContextMenu = null;
    if (!menu) return;
    menu.classList.remove('is-open');
    menu.removeAttribute('data-context-open');
    menu.hidden = true;
  }

  function setPopoverOpen(popover, open) {
    if (!popover || !popover.classList) return;
    popover.classList.toggle('is-open', !!open);
    popover.setAttribute('data-trel-popover-open', open ? 'true' : 'false');
  }

  function togglePopover(popover) {
    setPopoverOpen(popover, !popover.classList.contains('is-open'));
  }

  function initRoving() {
    document.querySelectorAll('.tabs, .trel-segmented').forEach((group) => {
      const items = Array.from(group.querySelectorAll('.tab:not(:disabled), .trel-segment:not(:disabled)'));
      if (!items.length) return;
      const focused = items.find((item) => item === document.activeElement);
      const selected = items.find(
        (item) => item.getAttribute('aria-selected') === 'true' || item.getAttribute('aria-pressed') === 'true'
      );
      setRoving(items, focused || selected || items.find((item) => item.getAttribute('tabindex') === '0') || items[0]);
    });
    document.querySelectorAll('.trel-menu').forEach((menu) => {
      const items = Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
      if (!items.length) return;
      const focused = items.find((item) => item === document.activeElement);
      setRoving(items, focused || items.find((item) => item.getAttribute('tabindex') === '0') || items[0]);
    });
    document.querySelectorAll('.trel-tree').forEach((tree) => {
      const items = visibleTreeItems(tree);
      if (!items.length) return;
      const focused = items.find((item) => item === document.activeElement);
      setRoving(items, focused || items.find((item) => item.getAttribute('tabindex') === '0') || items[0]);
    });
    document.querySelectorAll('.trel-rating').forEach((group) => {
      const items = Array.from(group.querySelectorAll('.trel-star:not(:disabled)'));
      if (!items.length) return;
      const focused = items.find((item) => item === document.activeElement);
      const tabbable = items.find((item) => item.getAttribute('tabindex') === '0');
      const activeItems = items.filter((item) => item.classList.contains('is-active'));
      const active = activeItems.length ? activeItems[activeItems.length - 1] : null;
      setRoving(items, focused || tabbable || active || items[0]);
    });
    const radioGroups = new Map();
    document.querySelectorAll('.radio:not(:disabled), [role="radio"]:not(:disabled)').forEach((radio) => {
      const container = radio.parentElement && radio.parentElement.parentElement ? radio.parentElement.parentElement : radio.parentElement;
      if (!container) return;
      if (!radioGroups.has(container)) radioGroups.set(container, []);
      radioGroups.get(container).push(radio);
    });
    radioGroups.forEach((list) => {
      const items = Array.from(new Set(list));
      const focused = items.find((item) => item === document.activeElement);
      const checked = items.find((item) => item.getAttribute('aria-checked') === 'true');
      setRoving(items, focused || checked || items[0]);
    });
    document.querySelectorAll('.trel-multiselect-list').forEach((list) => {
      const items = Array.from(
        new Set(
          Array.from(
            list.querySelectorAll('.checkbox:not(:disabled), [role="checkbox"]:not(:disabled), button:not(:disabled)')
          )
        )
      );
      if (!items.length) return;
      const focused = items.find((item) => item === document.activeElement);
      const checked = items.find((item) => item.getAttribute('aria-checked') === 'true');
      setRoving(items, focused || checked || items[0]);
    });
  }

  function initInteractiveState() {
    if (lastContextMenu && !lastContextMenu.isConnected) lastContextMenu = null;
    document.querySelectorAll('[data-trel-popover]').forEach((popover) => {
      if (!popover.hasAttribute('data-trel-popover-open')) {
        popover.setAttribute('data-trel-popover-open', popover.classList.contains('is-open') ? 'true' : 'false');
      }
    });
    initRoving();
    document.querySelectorAll('[data-trel-command]').forEach((command) => {
      const active = commandItems(command).find((item) => item.classList.contains('is-active')) || null;
      filterCommands(command, active);
    });
  }

  // ---- Markdown code block copy buttons --------------------------------------
  function setCopyFeedback(button, label, stateClass) {
    if (!button) return;
    if (button._trelCopyTimer) {
      window.clearTimeout(button._trelCopyTimer);
      button._trelCopyTimer = 0;
    }
    button.textContent = label;
    button.classList.remove('is-copied', 'is-copy-failed');
    if (stateClass) button.classList.add(stateClass);
    button._trelCopyTimer = window.setTimeout(() => {
      button._trelCopyTimer = 0;
      if (!button.isConnected) return;
      button.textContent = 'Copy';
      button.classList.remove('is-copied', 'is-copy-failed');
    }, 1500);
  }

  function handleCopyCode(button) {
    if (!button || isDisabledControl(button)) return false;
    const block = button.closest('[data-trel-codeblock]');
    const code = block ? block.querySelector('pre code') : null;
    const text = code ? (code.textContent || '') : '';
    const nav = window.navigator || (typeof navigator !== 'undefined' ? navigator : null);
    const clipboard = nav && nav.clipboard;
    if (clipboard && typeof clipboard.writeText === 'function') {
      try {
        Promise.resolve(clipboard.writeText(text)).then(
          () => setCopyFeedback(button, 'Copied', 'is-copied'),
          () => setCopyFeedback(button, 'Copy failed', 'is-copy-failed')
        );
      } catch (error) {
        setCopyFeedback(button, 'Copy failed', 'is-copy-failed');
      }
      return true;
    }
    if (typeof document.execCommand === 'function') {
      const area = document.createElement('textarea');
      area.value = text;
      area.setAttribute('readonly', '');
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      try {
        area.select();
        const ok = !!document.execCommand('copy');
        setCopyFeedback(button, ok ? 'Copied' : 'Copy failed', ok ? 'is-copied' : 'is-copy-failed');
      } catch (error) {
        setCopyFeedback(button, 'Copy failed', 'is-copy-failed');
      } finally {
        area.remove();
      }
      return true;
    }
    setCopyFeedback(button, 'Copy failed', 'is-copy-failed');
    return true;
  }

  document.addEventListener('click', (event) => {
    const raw = event.target;
    if (raw && raw.closest) {
      const copyButton = raw.closest('[data-trel-copy-code]');
      if (copyButton) {
        event.preventDefault();
        handleCopyCode(copyButton);
        return;
      }
      if (raw.closest('[data-trel-upload-input]')) return;
      const upload = raw.closest('[data-trel-upload]');
      if (upload && uploadActionAllowed(upload)) {
        // Descendant interactive controls inside Upload keep their own activation flow;
        // only the Upload surface itself (or non-interactive chrome) opens the picker.
        const interactive = raw.closest(
          'button, a[href], input, select, textarea, [role="button"], [role="link"], [role="checkbox"], [role="switch"], [role="radio"], [role="menuitem"], [data-trel-action]'
        );
        const descendantControl = !!(interactive && interactive !== upload && upload.contains(interactive));
        if (!descendantControl) {
          event.preventDefault();
          openUploadPicker(upload);
          return;
        }
      }
      const tagRemove = raw.closest('.trel-tag-remove');
      if (tagRemove) {
        const container = tagRemove.closest('[data-trel-tag-input]');
        if (container) {
          event.preventDefault();
          if (isDisabledControl(tagRemove) || !tagInputContext(container)) return;
          const tags = currentTagList(container);
          const item = tagRemove.closest('.trel-tag-item');
          const tag = item ? item.getAttribute('data-tag') : null;
          const index = tag === null ? -1 : tags.indexOf(tag);
          if (index >= 0) tags.splice(index, 1);
          else tags.pop();
          submitTagList(container, tags);
          return;
        }
      }
      if (lastContextMenu && lastContextMenu.isConnected && !lastContextMenu.contains(raw)) {
        closeContextMenu();
      }
      const popover = raw.closest('[data-trel-popover]');
      if (popover && (raw === popover || raw.closest('.trel-popover-title, .trel-popover-text'))) {
        event.preventDefault();
        togglePopover(popover);
        return;
      }
    }
    const target = event.target && event.target.closest ? event.target.closest('[data-node]') : null;
    if (!target) return;
    if (target.matches('input, textarea, select')) return;
    activateControl(target, event);
  });

  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (isDisabledControl(target)) return;
    if (target.matches('.trel-tag-field')) return;
    if (target.matches('.trel-command-input')) {
      const command = target.closest('[data-trel-command]');
      if (command) filterCommands(command, null);
      return;
    }
    const node = target.getAttribute('data-node');
    const action = target.getAttribute('data-trel-action');
    if (target.matches('input[type="range"][data-node]')) {
      if (action !== 'set-value' && action !== 'set-text') return;
      if (node) setPendingValue(node, target.value, false);
      const out = document.querySelector('[data-slider-out="' + escapeSelector(node) + '"]');
      if (out) out.textContent = target.value + (target.getAttribute('data-suffix') || '');
      return;
    }
    if (target.matches('.trel-color') && action === 'set-value') {
      const wrap = target.closest('.trel-color-wrap');
      const hex = wrap ? wrap.querySelector('.trel-color-hex') : null;
      if (hex) hex.textContent = target.value;
    }
    if (target.matches('.trel-masked')) formatMaskedInput(target);
    if (target.matches('.trel-otp')) sanitizeOtpInput(target);
    if (node && isPendingControl(target) && (action === 'set-text' || action === 'set-value')) {
      setPendingValue(node, target.value, false);
    }
    if (target.matches('.trel-input-wrap input.input[data-node]')) {
      const wrap = target.closest('.trel-input-wrap');
      const count = wrap && wrap.parentElement ? wrap.parentElement.querySelector('.trel-input-count') : null;
      if (count) {
        const max = count.getAttribute('data-max');
        count.textContent = String(target.value.length) + (max ? '/' + max : '');
      }
    }
  });

  document.addEventListener('change', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (target.matches('[data-trel-upload-input]')) {
      const upload = target.closest('[data-trel-upload]');
      if (!upload || !uploadActionAllowed(upload)) return;
      submitUpload(upload, target.files);
      try {
        target.value = '';
      } catch (error) {
        /* ignore */
      }
      return;
    }
    if (isDisabledControl(target)) return;
    const node = target.getAttribute('data-node');
    const value = target.value;
    if (!node) return;
    if (target.matches('.trel-tag-field, .trel-command-input')) return;
    const action = target.getAttribute('data-trel-action');
    if (action !== 'set-text' && action !== 'set-value') return;
    if (pending.has(node) || isPendingControl(target)) setPendingValue(node, value, true);
    if (target.matches('input[type="range"][data-node], .trel-number, .trel-time, .trel-color')) {
      enqueueAction(node, action, value);
    } else if (target.matches('.trel-masked, .trel-otp')) {
      if (action === 'set-text') enqueueAction(node, 'set-text', value);
    } else if (target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      enqueueAction(node, action, value);
    }
  });

  function handleDatePickerKeys(event, target) {
    const picker = target.closest('.trel-datepicker');
    if (!picker) return false;
    if (target.matches('.trel-cal-day')) {
      const grid = target.closest('.trel-cal-grid') || picker;
      const days = Array.from(grid.querySelectorAll('.trel-cal-day:not(:disabled)'));
      const index = days.indexOf(target);
      if (index < 0 || !days.length) return false;
      let nextIndex = index;
      if (event.key === 'ArrowLeft') nextIndex = index - 1;
      else if (event.key === 'ArrowRight') nextIndex = index + 1;
      else if (event.key === 'ArrowUp') nextIndex = index - 7;
      else if (event.key === 'ArrowDown') nextIndex = index + 7;
      else if (event.key === 'Home') nextIndex = 0;
      else if (event.key === 'End') nextIndex = days.length - 1;
      else if (event.key === 'PageUp' || event.key === 'PageDown') {
        const navs = Array.from(picker.querySelectorAll('.trel-cal-nav:not(:disabled)'));
        const nav = event.key === 'PageUp' ? navs[0] : navs[navs.length - 1];
        if (nav) {
          event.preventDefault();
          nav.click();
          return true;
        }
        return false;
      } else if (event.key === 'Escape') {
        event.preventDefault();
        target.blur();
        return true;
      } else if (event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar') {
        return false;
      } else {
        return false;
      }
      event.preventDefault();
      if (nextIndex < 0 || nextIndex >= days.length) return true;
      days[nextIndex].focus();
      return true;
    }
    if (target.matches('.trel-cal-nav')) {
      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        const navs = Array.from(picker.querySelectorAll('.trel-cal-nav:not(:disabled)'));
        const index = navs.indexOf(target);
        if (index >= 0 && navs.length > 1) {
          event.preventDefault();
          const delta = event.key === 'ArrowRight' ? 1 : -1;
          navs[(index + delta + navs.length) % navs.length].focus();
          return true;
        }
      } else if (event.key === 'Escape') {
        event.preventDefault();
        target.blur();
        return true;
      }
    }
    return false;
  }

  function handleRatingKeys(event, target) {
    const group = target.closest('.trel-rating');
    if (!group) return false;
    const stars = Array.from(group.querySelectorAll('.trel-star:not(:disabled)'));
    const index = stars.indexOf(target);
    if (index < 0) return false;
    let nextIndex = index;
    if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') nextIndex = Math.max(0, index - 1);
    else if (event.key === 'ArrowRight' || event.key === 'ArrowUp') nextIndex = Math.min(stars.length - 1, index + 1);
    else if (event.key === 'Home') nextIndex = 0;
    else if (event.key === 'End') nextIndex = stars.length - 1;
    else if (event.key === 'Escape') {
      event.preventDefault();
      target.blur();
      return true;
    } else {
      return false;
    }
    event.preventDefault();
    if (nextIndex !== index) {
      setRoving(stars, stars[nextIndex]);
      stars[nextIndex].focus();
      stars[nextIndex].click();
    }
    return true;
  }

  function handleCarouselKeys(event, target) {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return false;
    const carousel = target.closest('.trel-carousel');
    if (!carousel) return false;
    const navs = Array.from(carousel.querySelectorAll('.trel-carousel-nav:not(:disabled)'));
    if (!navs.length) return false;
    const nav = event.key === 'ArrowLeft' ? navs[0] : navs[navs.length - 1];
    event.preventDefault();
    nav.click();
    return true;
  }

  document.addEventListener('focusin', (event) => {
    const modal = activeModal();
    if (modal) {
      const target = event.target;
      if (!target || !modal.contains(target)) {
        const focusable = focusableIn(modal);
        if (focusable.length) focusElement(focusable[0], null);
        else focusElement(modal, null);
      }
    }
    const focused = event.target;
    if (!focused || !focused.matches) return;
    const tabGroup = focused.closest('.tabs, .trel-segmented');
    if (tabGroup && focused.matches('.tab, .trel-segment')) {
      const items = Array.from(tabGroup.querySelectorAll('.tab:not(:disabled), .trel-segment:not(:disabled)'));
      if (items.indexOf(focused) !== -1) setRoving(items, focused);
    }
    const menu = focused.closest('.trel-menu');
    if (menu && focused.matches('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)')) {
      const items = Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
      if (items.indexOf(focused) !== -1) setRoving(items, focused);
    }
    if (focused.matches('.trel-tree-item, [role="treeitem"]')) {
      const tree = focused.closest('.trel-tree');
      if (tree) {
        const items = visibleTreeItems(tree);
        if (items.indexOf(focused) !== -1) setRoving(items, focused);
      }
    }
    if (focused.matches('.trel-rating .trel-star')) {
      const group = focused.closest('.trel-rating');
      if (group) {
        const items = Array.from(group.querySelectorAll('.trel-star:not(:disabled)'));
        if (items.indexOf(focused) !== -1) setRoving(items, focused);
      }
    }
    if (focused.matches('.radio, [role="radio"]')) {
      const container = focused.parentElement && focused.parentElement.parentElement ? focused.parentElement.parentElement : focused.parentElement;
      if (container) {
        const items = Array.from(new Set(Array.from(container.querySelectorAll('.radio:not(:disabled), [role="radio"]:not(:disabled)'))));
        if (items.length > 1 && items.indexOf(focused) !== -1) setRoving(items, focused);
      }
    }
    if (focused.matches('.trel-multiselect-list .checkbox, .trel-multiselect-list [role="checkbox"], .trel-multiselect-list button')) {
      const list = focused.closest('.trel-multiselect-list');
      if (list) {
        const items = Array.from(new Set(Array.from(list.querySelectorAll('.checkbox:not(:disabled), [role="checkbox"]:not(:disabled), button:not(:disabled)'))));
        if (items.indexOf(focused) !== -1) setRoving(items, focused);
      }
    }
  });

  document.addEventListener('keydown', (event) => {
    const target = event.target;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      const command = document.querySelector('.trel-command-input');
      if (command) {
        event.preventDefault();
        command.focus();
        return;
      }
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      const save = document.querySelector('.dialog .btn--primary, .trel-appbar .btn--primary');
      if (save) {
        event.preventDefault();
        save.click();
        return;
      }
    }
    // Shift+F10 / ContextMenu key opens the context menu at the focused element.
    if ((event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) && target && target.closest) {
      const contextMenu = document.querySelector('.trel-menu--context');
      if (contextMenu) {
        event.preventDefault();
        let x = 8;
        let y = 8;
        if (typeof target.getBoundingClientRect === 'function') {
          const rect = target.getBoundingClientRect();
          x = rect.left + Math.min(12, Math.max(0, rect.width));
          y = rect.bottom;
        }
        openContextMenu(contextMenu, x, y);
        return;
      }
    }
    const modal = activeModal();
    if (modal && event.key === 'Escape') {
      event.preventDefault();
      if (lastContextMenu && lastContextMenu.classList.contains('is-open')) {
        closeContextMenu();
        return;
      }
      const close = findCloseControl(modal);
      if (close) close.click();
      else if (modal.matches('.trel-command')) resetCommandPalette(modal);
      return;
    }
    if (modal && event.key === 'Tab') {
      trapFocus(event, modal);
      return;
    }
    if (!target || !target.matches) return;
    if (isDisabledControl(target)) return;
    if (event.key === 'Escape' && lastContextMenu && lastContextMenu.classList.contains('is-open') && lastContextMenu.contains(target)) {
      event.preventDefault();
      closeContextMenu();
      return;
    }
    if (target.matches('.trel-command-input') && handleCommandKeys(event, target)) return;
    if (target.matches('.trel-tag-field') && handleTagKeys(event, target)) return;
    if (target.matches('.trel-otp') && handleOtpKey(event, target)) return;
    if (target.matches('.trel-upload') && uploadActionAllowed(target) && (event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar')) {
      event.preventDefault();
      openUploadPicker(target);
      return;
    }
    if (event.key === 'Enter' && target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      if (submitOnEnter) {
        if (target.matches('.trel-command-input, .trel-tag-field')) return;
        if (isComposingEnter(event, target)) return;
        if (target.matches('textarea.textarea[data-node]')) {
          const wantsNewline = event.shiftKey && !event.metaKey && !event.ctrlKey;
          if (wantsNewline) return;
        }
        event.preventDefault();
        submitNodeOnEnter(target);
        return;
      }
      if (target.matches('input.input[data-node]')) {
        event.preventDefault();
        target.blur();
        return;
      }
    }
    if (target.matches('.trel-cal-day, .trel-cal-nav') && handleDatePickerKeys(event, target)) return;
    if (target.matches('.trel-rating .trel-star') && handleRatingKeys(event, target)) return;
    if (target.matches('.trel-carousel-nav, .trel-carousel-dot') && handleCarouselKeys(event, target)) return;
    if (target.matches('.trel-tree-item, [role="treeitem"]') && handleTreeKeys(event, target)) return;
    if (target.matches('.trel-search')) {
      const field = target.closest('.field');
      const results = field ? Array.from(field.querySelectorAll('.trel-search-results .btn, .trel-search-results .trel-menu-item')) : [];
      if (event.key === 'ArrowDown' && results.length) {
        event.preventDefault();
        results[0].focus();
      }
      return;
    }
    if (target.matches('.trel-search-results .btn, .trel-search-results .trel-menu-item')) {
      const list = target.closest('.trel-search-results');
      const results = list ? Array.from(list.querySelectorAll('.btn, .trel-menu-item')) : [];
      const index = results.indexOf(target);
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        results[(index + 1) % results.length].focus();
      } else if (event.key === 'ArrowUp') {
        event.preventDefault();
        results[(index - 1 + results.length) % results.length].focus();
      } else if (event.key === 'Escape') {
        const input = list && list.parentElement ? list.parentElement.querySelector('.trel-search') : null;
        if (input) input.focus();
      }
      return;
    }
    if (target.matches('.trel-menu-item')) {
      const menu = target.closest('.trel-menu');
      if (!menu) return;
      const items = Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
      if (!items.length) return;
      const index = items.indexOf(target);
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Home' || event.key === 'End') {
        event.preventDefault();
        let nextIndex = index;
        if (event.key === 'ArrowDown') nextIndex = (index + 1) % items.length;
        else if (event.key === 'ArrowUp') nextIndex = (index - 1 + items.length) % items.length;
        else if (event.key === 'Home') nextIndex = 0;
        else nextIndex = items.length - 1;
        setRoving(items, items[nextIndex]);
        items[nextIndex].focus();
      } else if (event.key === 'Escape') {
        event.preventDefault();
        if (menu.hasAttribute('data-trel-context-menu')) closeContextMenu();
        target.blur();
      }
      return;
    }
    if (target.matches('.trel-segment, .tab')) {
      const group = target.closest('.trel-segmented, .tabs');
      if (!group) return;
      const items = Array.from(group.querySelectorAll('.trel-segment:not(:disabled), .tab:not(:disabled)'));
      const index = items.indexOf(target);
      if (items.length && (event.key === 'ArrowRight' || event.key === 'ArrowLeft' || event.key === 'Home' || event.key === 'End')) {
        event.preventDefault();
        let nextIndex = index;
        if (event.key === 'Home') nextIndex = 0;
        else if (event.key === 'End') nextIndex = items.length - 1;
        else {
          const delta = event.key === 'ArrowRight' ? 1 : -1;
          nextIndex = (index + delta + items.length) % items.length;
        }
        setRoving(items, items[nextIndex]);
        items[nextIndex].focus();
      }
      return;
    }
    if (target.matches('.radio, [role="radio"]')) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowRight' || event.key === 'ArrowUp' || event.key === 'ArrowLeft' || event.key === 'Home' || event.key === 'End') {
        const container = target.parentElement && target.parentElement.parentElement ? target.parentElement.parentElement : target.parentElement;
        const items = container
          ? Array.from(new Set(Array.from(container.querySelectorAll('.radio:not(:disabled), [role="radio"]:not(:disabled)'))))
          : [];
        const index = items.indexOf(target);
        if (items.length > 1 && index !== -1) {
          event.preventDefault();
          let nextIndex = index;
          if (event.key === 'Home') nextIndex = 0;
          else if (event.key === 'End') nextIndex = items.length - 1;
          else {
            const forward = event.key === 'ArrowDown' || event.key === 'ArrowRight';
            nextIndex = (index + (forward ? 1 : -1) + items.length) % items.length;
          }
          setRoving(items, items[nextIndex]);
          items[nextIndex].focus();
          items[nextIndex].click();
        }
      }
      return;
    }
    if (target.matches('.trel-multiselect-trigger')) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar') {
        if (target.getAttribute('data-trel-action')) {
          event.preventDefault();
          target.click();
        }
      }
      return;
    }
    if (target.matches('.trel-multiselect-list .checkbox, .trel-multiselect-list [role="checkbox"], .trel-multiselect-list button')) {
      const list = target.closest('.trel-multiselect-list');
      if (!list) return;
      const items = Array.from(new Set(Array.from(list.querySelectorAll('.checkbox:not(:disabled), [role="checkbox"]:not(:disabled), button:not(:disabled)'))));
      const index = items.indexOf(target);
      if (index !== -1 && (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Home' || event.key === 'End')) {
        event.preventDefault();
        let nextIndex = index;
        if (event.key === 'ArrowDown') nextIndex = (index + 1) % items.length;
        else if (event.key === 'ArrowUp') nextIndex = (index - 1 + items.length) % items.length;
        else if (event.key === 'Home') nextIndex = 0;
        else nextIndex = items.length - 1;
        setRoving(items, items[nextIndex]);
        items[nextIndex].focus();
      }
      return;
    }
    // Generic Enter/Space activation for non-native controls (custom roles, rows, badges).
    if (
      (event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar') &&
      !target.matches('button, input, textarea, select, a[href]')
    ) {
      const actionable =
        target.matches('[data-trel-action]') ||
        target.matches('.badge, .row, .toast, .cell-title, .cell-mono, .select-inline, .select') ||
        target.getAttribute('role') === 'button';
      if (actionable && activateControl(target, event)) return;
    }
  });

  document.addEventListener('compositionstart', (event) => {
    composingTarget = event.target || document.activeElement || null;
  });

  document.addEventListener('compositionend', (event) => {
    if (!composingTarget || composingTarget === event.target) composingTarget = null;
  });

  document.addEventListener('paste', (event) => {
    const target = event.target;
    if (target && target.matches && target.matches('.trel-otp')) handleOtpPaste(event, target);
  });

  document.addEventListener('contextmenu', (event) => {
    const target = event.target;
    if (target && target.matches && target.matches('input, textarea, [contenteditable="true"]')) return;
    const menu = document.querySelector('.trel-menu--context');
    if (!menu) return;
    event.preventDefault();
    openContextMenu(menu, event.clientX, event.clientY);
  });

  document.addEventListener('pointerover', (event) => {
    const target = event.target;
    const popover = target && target.closest ? target.closest('[data-trel-popover]') : null;
    if (popover && !popover.contains(event.relatedTarget)) setPopoverOpen(popover, true);
  });

  document.addEventListener('pointerout', (event) => {
    const target = event.target;
    const popover = target && target.closest ? target.closest('[data-trel-popover]') : null;
    if (popover && !popover.contains(event.relatedTarget) && !popover.contains(document.activeElement)) {
      setPopoverOpen(popover, false);
    }
  });

  document.addEventListener('focusin', (event) => {
    const target = event.target;
    const popover = target && target.closest ? target.closest('[data-trel-popover]') : null;
    if (popover && popover.contains(document.activeElement)) setPopoverOpen(popover, true);
  });

  document.addEventListener('focusout', (event) => {
    const target = event.target;
    const popover = target && target.closest ? target.closest('[data-trel-popover]') : null;
    if (popover && !popover.contains(event.relatedTarget)) setPopoverOpen(popover, false);
  });

  document.addEventListener('dragover', (event) => {
    const target = event.target;
    const upload = target && target.closest ? target.closest('[data-trel-upload]') : null;
    if (!upload || !uploadActionAllowed(upload)) return;
    event.preventDefault();
    if (event.dataTransfer) {
      try {
        event.dataTransfer.dropEffect = 'copy';
      } catch (error) {
        /* ignore */
      }
    }
    upload.classList.add('is-dragover');
  });

  document.addEventListener('dragleave', (event) => {
    const target = event.target;
    const upload = target && target.closest ? target.closest('[data-trel-upload]') : null;
    if (upload && !upload.contains(event.relatedTarget)) upload.classList.remove('is-dragover');
  });

  document.addEventListener('drop', (event) => {
    const target = event.target;
    const upload = target && target.closest ? target.closest('[data-trel-upload]') : null;
    if (!upload || !uploadActionAllowed(upload)) return;
    event.preventDefault();
    upload.classList.remove('is-dragover');
    submitUpload(upload, event.dataTransfer && event.dataTransfer.files);
  });

  readSubmitConfig();
  initInteractiveState();
  applyModalState({ beforeKey: null, focusSnap: null });
})();"##;

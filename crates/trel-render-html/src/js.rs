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
  let errorTimer = 0;

  // Dirty text/range controls keyed by data-node: { value, committed }.
  const pending = new Map();
  // Locator for the control that opened the current modal.
  let lastTrigger = null;
  let lastModalKey = null;
  // Elements marked inert/aria-hidden while a modal is open: element -> previous state.
  let backgroundState = new Map();

  function enqueue(task) {
    queue.push(task);
    if (!busy) drain();
  }

  async function drain() {
    busy = true;
    try {
      while (queue.length) {
        const task = queue.shift();
        try {
          await task();
        } catch (error) {
          showError({ code: 'preview/client', message: String((error && error.message) || error) });
        }
      }
    } finally {
      busy = false;
      if (queue.length) drain();
    }
  }

  function clearError() {
    if (errorTimer) {
      window.clearTimeout(errorTimer);
      errorTimer = 0;
    }
    document.querySelectorAll('.live-error').forEach((el) => el.remove());
  }

  function showError(info) {
    clearError();
    const code = info && info.code ? String(info.code) : 'preview/error';
    const message = info && info.message ? String(info.message) : 'Action failed';
    const box = document.createElement('div');
    box.className = 'live-error';
    box.setAttribute('role', 'alert');
    box.setAttribute('aria-live', 'assertive');
    box.setAttribute('data-error-code', code);
    box.setAttribute('data-trel-client', 'error');
    const codeEl = document.createElement('span');
    codeEl.className = 'live-error-code';
    codeEl.textContent = code;
    const messageEl = document.createElement('span');
    messageEl.className = 'live-error-message';
    messageEl.textContent = message;
    box.appendChild(codeEl);
    box.appendChild(messageEl);
    const host = activeModal() || document.body;
    host.appendChild(box);
    errorTimer = window.setTimeout(() => {
      errorTimer = 0;
      if (box.isConnected) box.remove();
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
      try {
        if (morph(data.html)) appliedSeq = seq;
      } catch (error) {
        showError({ code: 'preview/render', message: 'Could not apply the updated preview: ' + String((error && error.message) || error) });
        return false;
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
      if (isPendingControl(from) && key && pending.has(key)) {
        const entry = pending.get(key);
        if (entry.committed || String(entry.value) === String(desired)) {
          pending.delete(key);
          restoreControlValue(from, desired, true);
        } else {
          // Preserve an in-progress edit even if the server echoed an older value.
          restoreControlValue(from, entry.value, true);
        }
        return;
      }
      restoreControlValue(from, desired, false);
      return;
    }
    if (tag === 'TEXTAREA') {
      const desired = desiredValue(to);
      const key = from.getAttribute('data-node');
      if (key && pending.has(key)) {
        const entry = pending.get(key);
        if (entry.committed || String(entry.value) === String(desired)) {
          pending.delete(key);
          restoreControlValue(from, desired, true);
        } else {
          restoreControlValue(from, entry.value, true);
        }
        return;
      }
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
    const beforeKey = modalKey(activeModal());
    if (doc.title) document.title = doc.title;
    if (doc.body.className !== document.body.className) document.body.className = doc.body.className;
    morphChildren(document.body, doc.body);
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

  function startInlineEdit(cell, node) {
    if (document.querySelector('.inline-edit')) return;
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
      enqueue(() => postAction(node, 'set-text', value));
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
  }

  function activateControl(target, event) {
    if (!target || !target.matches || target.matches('input, textarea, select')) return false;
    const node = target.getAttribute('data-node');
    if (!node) return false;
    const explicitAction = target.getAttribute('data-trel-action');
    if (explicitAction) {
      if (event) event.preventDefault();
      rememberTrigger(target);
      enqueue(() => postAction(node, explicitAction, target.getAttribute('data-trel-arg')));
      return true;
    }
    if (target.matches('.select-inline, .select, .badge')) {
      if (event) event.preventDefault();
      const next = nextOption(target);
      if (next !== null) {
        rememberTrigger(target);
        enqueue(() => postAction(node, 'set-value', next));
      }
      return true;
    }
    if (target.matches('.cell-title[data-editable="true"], .cell-mono[data-editable="true"]')) {
      if (event) event.preventDefault();
      startInlineEdit(target, node);
      return true;
    }
    if (target.matches('.toast')) {
      if (event) event.preventDefault();
      rememberTrigger(target);
      enqueue(() => postAction(node, 'click'));
      return true;
    }
    if (target.classList && target.classList.contains('row')) {
      rememberTrigger(target);
      enqueue(() => postAction(node, 'select'));
      return true;
    }
    if (isClickableControl(target)) {
      if (target.disabled || target.getAttribute('aria-disabled') === 'true' || (target.classList && target.classList.contains('is-disabled'))) {
        return false;
      }
      if (event && !target.matches('button, a[href], input, select, textarea')) event.preventDefault();
      rememberTrigger(target);
      enqueue(() => postAction(node, 'click'));
      return true;
    }
    return false;
  }

  document.addEventListener('click', (event) => {
    const target = event.target && event.target.closest ? event.target.closest('[data-node]') : null;
    if (!target) return;
    if (target.matches('input, textarea, select')) return;
    activateControl(target, event);
  });

  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    const node = target.getAttribute('data-node');
    if (target.matches('input[type="range"][data-node]')) {
      if (node) pending.set(node, { value: target.value, committed: false });
      const out = document.querySelector('[data-slider-out="' + escapeSelector(node) + '"]');
      if (out) out.textContent = target.value + (target.getAttribute('data-suffix') || '');
      return;
    }
    if (node && isPendingControl(target)) pending.set(node, { value: target.value, committed: false });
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
    const node = target.getAttribute('data-node');
    const value = target.value;
    if (!node) return;
    if (pending.has(node)) pending.set(node, { value: value, committed: true });
    if (target.matches('input[type="range"][data-node], .trel-number, .trel-time, .trel-color')) {
      enqueue(() => postAction(node, 'set-value', value));
    } else if (target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      enqueue(() => postAction(node, 'set-text', value));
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
    if (!modal) return;
    const target = event.target;
    if (target && modal.contains(target)) return;
    const focusable = focusableIn(modal);
    if (focusable.length) focusElement(focusable[0], null);
    else focusElement(modal, null);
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
    const modal = activeModal();
    if (modal && event.key === 'Escape') {
      event.preventDefault();
      const close = findCloseControl(modal);
      if (close) close.click();
      else if (modal.matches('.trel-command')) {
        const input = modal.querySelector('.trel-command-input');
        if (input) input.blur();
      }
      return;
    }
    if (modal && event.key === 'Tab') {
      trapFocus(event, modal);
      return;
    }
    if (event.key === 'Enter' && target && target.matches && target.matches('input.input[data-node]')) {
      event.preventDefault();
      target.blur();
      return;
    }
    if (!target || !target.matches) return;
    if (target.matches('.trel-cal-day, .trel-cal-nav') && handleDatePickerKeys(event, target)) return;
    if (target.matches('.trel-rating .trel-star') && handleRatingKeys(event, target)) return;
    if (target.matches('.trel-carousel-nav, .trel-carousel-dot') && handleCarouselKeys(event, target)) return;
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
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        items[(index + 1) % items.length].focus();
      } else if (event.key === 'ArrowUp') {
        event.preventDefault();
        items[(index - 1 + items.length) % items.length].focus();
      } else if (event.key === 'Home') {
        event.preventDefault();
        items[0].focus();
      } else if (event.key === 'End') {
        event.preventDefault();
        items[items.length - 1].focus();
      } else if (event.key === 'Escape') {
        event.preventDefault();
        target.blur();
      }
      return;
    }
    if (target.matches('.trel-segment, .tab')) {
      const group = target.closest('.trel-segmented, .tabs');
      if (!group) return;
      const items = Array.from(group.querySelectorAll('.trel-segment:not(:disabled), .tab:not(:disabled)'));
      const index = items.indexOf(target);
      if (items.length && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
        event.preventDefault();
        const delta = event.key === 'ArrowRight' ? 1 : -1;
        items[(index + delta + items.length) % items.length].focus();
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

  applyModalState({ beforeKey: null, focusSnap: null });
})();"##;

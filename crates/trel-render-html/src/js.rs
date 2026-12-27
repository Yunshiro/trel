//! Client script embedded in interactive previews (`trel preview --serve`).
//! It delegates clicks/typing, serializes actions through a queue, and morphs the page
//! from the HTML returned by the preview server after each action.

pub(crate) const INTERACTIVE_JS: &str = r##"(() => {
  const queue = [];
  let busy = false;
  function enqueue(task) {
    queue.push(task);
    if (!busy) drain();
  }
  async function drain() {
    busy = true;
    while (queue.length) {
      const task = queue.shift();
      try { await task(); } catch (error) { showError(String((error && error.message) || error)); }
    }
    busy = false;
  }
  function showError(message) {
    document.querySelectorAll('.live-error').forEach((el) => el.remove());
    const box = document.createElement('div');
    box.className = 'live-error';
    box.setAttribute('role', 'alert');
    box.textContent = message;
    document.body.appendChild(box);
    window.setTimeout(() => box.remove(), 3200);
  }
  function morph(html) {
    const active = document.activeElement;
    const focusNode = active && active.getAttribute ? active.getAttribute('data-node') : null;
    const hadDialog = !!document.querySelector('.dialog, .drawer');
    const doc = new DOMParser().parseFromString(html, 'text/html');
    document.title = doc.title;
    document.body.className = doc.body.className;
    document.body.innerHTML = doc.body.innerHTML;
    let target = focusNode ? document.querySelector('[data-node="' + CSS.escape(focusNode) + '"]') : null;
    if (!target && !hadDialog) target = document.querySelector('.dialog .input, .dialog .textarea, .drawer .input, .drawer .textarea, .sheet .input, .confirm-dialog .btn--primary, .confirm-dialog .btn, .trel-command-input');
    if (!target || typeof target.focus !== 'function') return;
    try {
      target.focus({ preventScroll: true });
      if (target.matches('input, textarea') && typeof target.setSelectionRange === 'function') {
        const len = target.value.length;
        target.setSelectionRange(len, len);
      }
    } catch (error) { /* ignore focus restore failures */ }
  }
  function previewToken() {
    const meta = document.querySelector('meta[name="trel-preview-token"]');
    return meta ? (meta.getAttribute('content') || '') : '';
  }
  async function postAction(node, action, arg) {
    const payload = { node, action };
    if (arg !== undefined && arg !== null) payload.arg = String(arg);
    const headers = { 'Content-Type': 'application/json' };
    const token = previewToken();
    if (token) headers['X-Trel-Preview-Token'] = token;
    const response = await fetch('/action', {
      method: 'POST',
      headers,
      body: JSON.stringify(payload),
    });
    const data = await response.json();
    if (data && data.html) morph(data.html);
    if (!data || !data.ok) {
      const error = data && data.error ? data.error : null;
      showError(error && error.message ? error.message : 'Action failed');
    } else {
      document.querySelectorAll('.live-error').forEach((el) => el.remove());
    }
  }
  function parseOptions(raw) {
    const text = (raw || '').replace(/^\s*options\s*:\s*/i, '');
    return text.split(',').map((part) => part.trim()).filter(Boolean);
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
      finished = true;
      fetch('/').then((response) => response.text()).then(morph).catch(() => {});
    };
    const commit = () => {
      if (finished) return;
      finished = true;
      const value = input.value;
      enqueue(() => postAction(node, 'set-text', value));
    };
    input.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') { event.preventDefault(); commit(); }
      else if (event.key === 'Escape') { event.preventDefault(); cancel(); }
    });
    input.addEventListener('blur', () => { if (!finished) commit(); });
  }
  document.addEventListener('click', (event) => {
    const target = event.target.closest('[data-node]');
    if (!target) return;
    if (target.matches('input, textarea')) return;
    const node = target.getAttribute('data-node');
    const explicitAction = target.getAttribute('data-trel-action');
    if (explicitAction) {
      event.preventDefault();
      enqueue(() => postAction(node, explicitAction, target.getAttribute('data-trel-arg')));
      return;
    }
    if (target.matches('.btn, .icon-btn, .trel-segment, .trel-menu-item')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.matches('.checkbox, .switch, .radio')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.matches('.select-inline, .select, .badge')) {
      event.preventDefault();
      const next = nextOption(target);
      if (next !== null) enqueue(() => postAction(node, 'set-value', next));
      return;
    }
    if (target.matches('.cell-title[data-editable="true"], .cell-mono[data-editable="true"]')) {
      event.preventDefault();
      startInlineEdit(target, node);
      return;
    }
    if (target.matches('.toast')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.classList.contains('row')) {
      enqueue(() => postAction(node, 'select'));
    }
  });
  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (target.matches('input[type="range"][data-node]')) {
      const node = target.getAttribute('data-node');
      const out = document.querySelector('[data-slider-out="' + CSS.escape(node) + '"]');
      if (out) out.textContent = target.value + (target.getAttribute('data-suffix') || '');
      return;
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
    const node = target.getAttribute('data-node');
    const value = target.value;
    if (!node) return;
    if (target.matches('input[type="range"][data-node], .trel-number, .trel-time, .trel-color')) {
      enqueue(() => postAction(node, 'set-value', value));
    } else if (target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      enqueue(() => postAction(node, 'set-text', value));
    }
  });
  document.addEventListener('keydown', (event) => {
    const target = event.target;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      const command = document.querySelector('.trel-command-input');
      if (command) { event.preventDefault(); command.focus(); return; }
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      const save = document.querySelector('.dialog .btn--primary, .trel-appbar .btn--primary');
      if (save) { event.preventDefault(); save.click(); return; }
    }
    if (event.key === 'Enter' && target && target.matches && target.matches('input.input[data-node]')) {
      event.preventDefault();
      target.blur();
      return;
    }
    if (!target || !target.matches) return;
    const modal = target.closest ? target.closest('.dialog, .drawer, .sheet, .confirm-dialog, .trel-command') : null;
    if (modal && event.key === 'Escape') {
      const cancel = modal.querySelector('[data-node$="/cancel"], [data-node*="/cancel"]');
      if (cancel) { event.preventDefault(); cancel.click(); }
      return;
    }
    if (modal && event.key === 'Tab') {
      const focusable = Array.from(modal.querySelectorAll('a[href], button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])'));
      if (focusable.length) {
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (event.shiftKey && target === first) { event.preventDefault(); last.focus(); }
        else if (!event.shiftKey && target === last) { event.preventDefault(); first.focus(); }
      }
      return;
    }
    if (target.matches('.trel-search')) {
      const field = target.closest('.field');
      const results = field ? Array.from(field.querySelectorAll('.trel-search-results .btn, .trel-search-results .trel-menu-item')) : [];
      if (event.key === 'ArrowDown' && results.length) { event.preventDefault(); results[0].focus(); }
      return;
    }
    if (target.matches('.trel-search-results .btn, .trel-search-results .trel-menu-item')) {
      const list = target.closest('.trel-search-results');
      const results = list ? Array.from(list.querySelectorAll('.btn, .trel-menu-item')) : [];
      const index = results.indexOf(target);
      if (event.key === 'ArrowDown') { event.preventDefault(); results[(index + 1) % results.length].focus(); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); results[(index - 1 + results.length) % results.length].focus(); }
      else if (event.key === 'Escape') { const input = list && list.parentElement ? list.parentElement.querySelector('.trel-search') : null; if (input) input.focus(); }
      return;
    }
    if (target.matches('.trel-menu-item')) {
      const menu = target.closest('.trel-menu');
      if (!menu) return;
      const items = Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
      if (!items.length) return;
      const index = items.indexOf(target);
      if (event.key === 'ArrowDown') { event.preventDefault(); items[(index + 1) % items.length].focus(); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); items[(index - 1 + items.length) % items.length].focus(); }
      else if (event.key === 'Home') { event.preventDefault(); items[0].focus(); }
      else if (event.key === 'End') { event.preventDefault(); items[items.length - 1].focus(); }
      else if (event.key === 'Escape') { event.preventDefault(); target.blur(); }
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
    }
  });
})();"##;

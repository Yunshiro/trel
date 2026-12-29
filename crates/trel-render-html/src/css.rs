//! Built-in preview stylesheet embedded into every rendered document.
//!
//! Every color, shadow, spacing step (gaps, padding and margins through the
//! `--space-*` scale) and component radius is expressed through theme custom
//! properties (`var(--*)`) so custom light/dark tokens stay consistent across all
//! components. The only literal geometric values left are shape primitives
//! (`50%` circles, `999px` pills), hairline borders/optical nudges, and component
//! dimensions; themes can add safe `[css]` variables or `[component.<key>]`
//! overrides for further customization.

pub(crate) const BASE_CSS: &str = r#"
*, *::before, *::after { box-sizing: border-box; }
html { -webkit-text-size-adjust: 100%; }
body {
  margin: 0;
  min-height: 100dvh;
  background: var(--bg-canvas);
  color: var(--ink-primary);
  font-family: var(--font-body);
  font-size: 15px;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  text-rendering: optimizeLegibility;
}
button, input { font: inherit; color: inherit; }
button { -webkit-tap-highlight-color: transparent; }
[hidden] { display: none !important; }
html.trel-scroll-lock, html.trel-scroll-lock body { overflow: hidden; }

.page {
  max-width: 1120px;
  min-height: 100dvh;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
  border-inline: 1px solid var(--border-hairline);
}

/* ---- Top bar ------------------------------------------------------------------------ */
.topbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-lg);
  min-height: 56px;
  padding: 0 var(--space-xl);
  border-bottom: 1px solid var(--border-hairline);
}
.brand { display: flex; align-items: center; gap: var(--space-md); min-width: 0; }
.brand-mark {
  width: 22px; height: 22px;
  border-radius: var(--radius-sm);
  background: var(--ink-primary);
  color: var(--btn-ink);
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 500;
  display: inline-grid;
  place-items: center;
  flex: none;
}
.brand-name {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.12em;
  color: var(--ink-primary);
}
.brand-sep { color: var(--border-strong); font-family: var(--font-mono); }
.brand-page { font-size: 13px; color: var(--ink-secondary); letter-spacing: -0.005em; white-space: nowrap; }

/* ---- Pills & dots ------------------------------------------------------------------- */
.pill {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  width: fit-content;
  padding: var(--space-xs) var(--space-md) var(--space-xs) var(--space-md);
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.pill--sm { padding: var(--space-xs) var(--space-md) var(--space-xs) var(--space-sm); font-size: 10.5px; }
.dot { width: 6px; height: 6px; border-radius: 50%; background: var(--ink-muted); flex: none; }
.dot--live { background: var(--accent-dot); box-shadow: 0 0 0 3px var(--accent-halo); }
.dot--ink { background: var(--ink-primary); }
.dot--slate { background: var(--ink-muted); }
.dot--low { background: transparent; border: 1px solid var(--border-strong); }

/* ---- Zones & architectural crosshairs ----------------------------------------------- */
.zone { position: relative; }
.zone + .zone { border-top: 1px solid var(--border-hairline); }
.crosshair {
  position: absolute;
  top: -9px;
  font-family: var(--font-mono);
  font-size: 13px;
  line-height: 16px;
  color: var(--border-strong);
  background: var(--bg-canvas);
  padding: 0 var(--space-xxs);
  user-select: none;
  pointer-events: none;
  z-index: 2;
}
.crosshair--l { left: -5px; }
.crosshair--r { left: auto; right: -5px; }

/* ---- Hero --------------------------------------------------------------------------- */
.hero { padding: var(--space-3xl) var(--space-3xl) var(--space-3xl); }
.display {
  margin: var(--space-xl) 0 var(--space-lg);
  font-family: var(--font-display);
  font-weight: 600;
  font-size: clamp(2.25rem, 5.5vw, 4rem);
  line-height: 1.06;
  letter-spacing: -0.04em;
  color: var(--ink-primary);
}
.lede {
  margin: 0;
  max-width: 60ch;
  font-size: 16px;
  line-height: 1.7;
  letter-spacing: -0.005em;
  color: var(--ink-secondary);
}
.hero-meta {
  margin-top: var(--space-xl);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-sm);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.slash { color: var(--border-strong); }

/* ---- Toolbar ------------------------------------------------------------------------ */
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-xl) var(--space-3xl);
  background: var(--bg-canvas);
  border-bottom: 1px solid var(--border-hairline);
}
.toolbar-group { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-md); }
.toolbar-group--end { margin-left: auto; }

/* ---- Buttons (Primary / Secondary) -------------------------------------------------- */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 44px;
  padding: 0 var(--space-lg);
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  font-family: var(--font-body);
  font-size: 14px;
  font-weight: 500;
  line-height: 1;
  letter-spacing: -0.005em;
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease),
    color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.btn--primary {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.btn--primary:hover { background: var(--btn-hover); border-color: var(--btn-hover); }
.btn--primary:active { transform: translateY(1px); }
.btn--secondary {
  background: var(--bg-canvas);
  border-color: var(--border-hairline);
  color: var(--ink-primary);
  box-shadow: var(--shadow-whisper);
}
.btn--secondary:hover {
  background: var(--bg-hover);
  border-color: var(--border-strong);
}
.btn--secondary:active { transform: translateY(1px); }
.btn:focus-visible { outline: none; box-shadow: var(--focus-halo); border-color: var(--ink-primary); }
.btn:disabled { cursor: not-allowed; transform: none; box-shadow: none; }
.btn--primary:disabled { background: var(--border-strong); border-color: var(--border-strong); color: var(--bg-canvas); }
.btn--secondary:disabled { background: var(--bg-subtle); border-color: var(--border-hairline); color: var(--ink-muted); }
.btn.is-loading { pointer-events: none; }
.btn-spinner {
  width: 13px; height: 13px;
  margin-right: var(--space-sm);
  border-radius: 50%;
  border: 1.5px solid currentColor;
  border-top-color: transparent;
  opacity: 0.75;
  flex: none;
  animation: spin 700ms linear infinite;
}

.btn--sm { height: 32px; padding: 0 var(--space-md); font-size: 12.5px; border-radius: var(--radius-sm); }
.btn--sm.btn--secondary { color: var(--ink-secondary); }
.btn--sm.btn--secondary:hover { color: var(--ink-primary); }

/* ---- Inline select (toolbar filters) ------------------------------------------------ */
.select-inline {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  height: 36px;
  padding: 0 var(--space-md) 0 var(--space-md);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 13px;
  color: var(--ink-primary);
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.select-inline:hover { background: var(--bg-hover); border-color: var(--border-strong); }
.select-inline:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.select-inline:disabled { cursor: not-allowed; color: var(--ink-muted); background: var(--bg-subtle); border-color: var(--border-hairline); }
.select-inline__label {
  font-family: var(--font-mono);
  font-size: 10.5px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.select-inline__value { font-weight: 500; }
.select-inline svg { color: var(--ink-muted); flex: none; }

/* ---- Table -------------------------------------------------------------------------- */
.table-scroll { overflow-x: auto; }
.table { width: 100%; border-collapse: collapse; font-size: 14px; }
.table th {
  background: var(--bg-subtle);
  padding: var(--space-md) var(--space-xl);
  text-align: left;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.table th + th, .table td + td { border-left: 1px solid var(--border-hairline); }
.table td {
  padding: var(--space-lg) var(--space-xl);
  vertical-align: middle;
  border-bottom: 1px solid var(--border-hairline);
}
.table tbody tr:last-child td { border-bottom: 0; }
.th-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  letter-spacing: inherit;
  text-transform: inherit;
  color: inherit;
  cursor: pointer;
  transition: color 150ms var(--ease);
}
.th-btn:hover { color: var(--ink-primary); }
.th-btn:focus-visible { outline: none; color: var(--ink-primary); box-shadow: 0 0 0 2px var(--focus-ring); border-radius: calc(var(--radius-sm) / 2); }
.th-btn:disabled { cursor: default; }
.sort { flex: none; }
.sort path { fill: var(--border-strong); transition: fill 150ms var(--ease); }
.sort path.is-active { fill: var(--ink-primary); }
.th-btn:hover .sort path { fill: var(--ink-muted); }
.th-btn:hover .sort path.is-active { fill: var(--ink-primary); }

td.col-check { width: 58px; padding-right: var(--space-md); }
th.col-check { width: 58px; }
td.col-text { min-width: 220px; }
td.col-badge, th.col-badge { width: 150px; white-space: nowrap; }
td.col-mono, th.col-mono { width: 150px; white-space: nowrap; }
td.col-action, th.col-action { width: 1%; text-align: right; white-space: nowrap; }

.row { transition: background-color 150ms var(--ease); }
.row td { transition: background-color 150ms var(--ease); }
.row:hover td { background: var(--bg-hover); }
.row.is-selected td { background: var(--bg-subtle); }
.row.is-selected:hover td { background: var(--bg-hover); }
.row.is-selected td:first-child { box-shadow: inset 2px 0 0 var(--ink-primary); }

.cell-title {
  display: inline-block;
  max-width: 52ch;
  font-size: 14.5px;
  letter-spacing: -0.008em;
  color: var(--ink-primary);
  overflow-wrap: anywhere;
}
.cell-title[data-editable="true"] { cursor: text; }
.cell-mono {
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
  letter-spacing: 0.01em;
  color: var(--ink-secondary);
}
.cell-mono.is-empty { color: var(--ink-muted); }
.cell-mono[data-editable="true"] { cursor: text; }
.row:hover .cell-title[data-editable="true"],
.row:hover .cell-mono[data-editable="true"] {
  text-decoration: underline;
  text-decoration-color: var(--border-strong);
  text-underline-offset: 4px;
}

/* ---- Checkbox ----------------------------------------------------------------------- */
.checkbox {
  width: 20px;
  height: 20px;
  padding: 0;
  display: inline-grid;
  place-items: center;
  vertical-align: middle;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  color: var(--btn-ink);
  cursor: pointer;
  line-height: 0;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.checkbox:hover { border-color: var(--ink-primary); }
.checkbox:active { transform: translateY(1px); }
.checkbox:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.checkbox.is-checked { background: var(--ink-primary); border-color: var(--ink-primary); }
.checkbox.is-checked:hover { background: var(--btn-hover); border-color: var(--btn-hover); }
.checkbox:disabled { cursor: not-allowed; opacity: 0.45; transform: none; }

/* ---- Badge (inline enum cells) ------------------------------------------------------ */
.badge {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  height: 26px;
  padding: 0 var(--space-md);
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.02em;
  color: var(--ink-primary);
  white-space: nowrap;
}
.badge .dot { width: 6px; height: 6px; }

/* ---- Empty state & stage meta ------------------------------------------------------- */
.empty-row td { padding: var(--space-3xl) var(--space-xl) !important; text-align: center; border-bottom: 0; }
.empty { display: inline-flex; align-items: center; gap: var(--space-sm); font-family: var(--font-mono); font-size: 11.5px; letter-spacing: 0.07em; text-transform: uppercase; color: var(--ink-muted); }
.empty-mark { width: 6px; height: 6px; border-radius: calc(var(--radius-sm) / 6); background: var(--border-strong); flex: none; }
.stage-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-sm) var(--space-lg);
  padding: var(--space-md) var(--space-xl);
  border-top: 1px solid var(--border-hairline);
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Footer ------------------------------------------------------------------------- */
.footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-sm) var(--space-lg);
  margin-top: auto;
  padding: var(--space-lg) var(--space-3xl);
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Toast -------------------------------------------------------------------------- */
.toast-stack {
  position: fixed;
  left: 50%;
  bottom: 28px;
  transform: translateX(-50%);
  z-index: 60;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-sm);
  max-width: calc(100vw - 32px);
}
.toast {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-toast);
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink-primary);
  white-space: nowrap;
}
.toast .btn {
  height: 28px;
  padding: 0 var(--space-md);
  font-size: 12px;
  box-shadow: none;
}
.toast-hint {
  margin-left: var(--space-xs);
  padding-left: var(--space-md);
  border-left: 1px solid var(--border-hairline);
  font-size: 10px;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Dialog ------------------------------------------------------------------------- */
.dialog-scrim {
  position: fixed;
  inset: 0;
  z-index: 40;
  background: var(--scrim);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.dialog-wrap {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: grid;
  place-items: center;
  padding: var(--space-xl);
  overflow-y: auto;
}
.dialog {
  width: min(540px, 100%);
  padding: var(--space-2xl);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.dialog-eyebrow {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.square-mark { width: 6px; height: 6px; border-radius: calc(var(--radius-sm) / 6); background: var(--ink-primary); flex: none; }
.dialog-title {
  margin: var(--space-md) 0 0;
  font-family: var(--font-display);
  font-weight: 600;
  font-size: 28px;
  line-height: 1.12;
  letter-spacing: -0.035em;
  color: var(--ink-primary);
}
.dialog-body { margin: var(--space-xl) 0 var(--space-2xl); display: flex; flex-direction: column; gap: var(--space-lg); }
.field { display: flex; flex-direction: column; gap: var(--space-sm); }
.field-row { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-md); }
.field-label { font-size: 13px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.req { color: var(--ink-muted); margin-left: var(--space-xs); }
.field-hint {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.input, .textarea, .select {
  width: 100%;
  height: 44px;
  padding: 0 var(--space-md);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  font-family: var(--font-body);
  font-size: 15px;
  color: var(--ink-primary);
  transition: border-color 150ms var(--ease), box-shadow 150ms var(--ease), background-color 150ms var(--ease);
}
.input::placeholder, .textarea::placeholder { color: var(--ink-muted); }
.textarea {
  height: auto;
  min-height: 108px;
  padding: var(--space-md) var(--space-md);
  line-height: 1.6;
  resize: vertical;
  display: block;
}
.select { display: flex; align-items: center; justify-content: space-between; gap: var(--space-md); text-align: left; cursor: pointer; }
.select svg { color: var(--ink-muted); flex: none; }
.input:hover, .textarea:hover, .select:hover { border-color: var(--border-strong); }
.input:focus, .textarea:focus, .select:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.input.is-invalid, .textarea.is-invalid, .select.is-invalid { border-color: var(--ink-primary); box-shadow: 0 0 0 1px var(--ink-primary); }
.field-error {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  font-size: 12.5px;
  font-weight: 500;
  letter-spacing: -0.005em;
  color: var(--ink-primary);
}
.err-mark { width: 6px; height: 6px; border-radius: calc(var(--radius-sm) / 6); background: var(--ink-primary); flex: none; }
.dialog-foot { display: flex; justify-content: flex-end; gap: var(--space-md); }

.fallback {
  padding: var(--space-2xl) var(--space-3xl) var(--space-3xl);
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-xl);
  align-items: start;
}
.gen-node { font-size: 14px; color: var(--ink-primary); }

/* ---- Live interactive preview ------------------------------------------------------- */
.is-live .row { cursor: pointer; }
.is-live .badge[data-node] { cursor: pointer; }
.is-live .toast { cursor: pointer; }
.inline-edit {
  width: 100%;
  min-width: 120px;
  height: 32px;
  padding: 0 var(--space-sm);
  background: var(--bg-canvas);
  border: 1px solid var(--ink-primary);
  border-radius: var(--radius-sm);
  box-shadow: var(--focus-halo);
  font-family: var(--font-body);
  font-size: 13.5px;
  color: var(--ink-primary);
  outline: none;
}
.live-error {
  position: fixed;
  left: 50%;
  bottom: 84px;
  transform: translateX(-50%);
  z-index: 70;
  display: flex;
  flex-direction: column;
  gap: var(--space-xxs);
  max-width: min(520px, calc(100vw - 32px));
  padding: var(--space-md) var(--space-lg);
  background: var(--ink-primary);
  color: var(--btn-ink);
  border-radius: var(--radius-md);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.5;
  box-shadow: var(--shadow-float);
}
.live-error-code {
  font-size: 10px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  opacity: 0.72;
}
.live-error-message { overflow-wrap: anywhere; }

/* ---- Switch / Radio / standalone Checkbox ------------------------------------------- */
.choice { display: flex; align-items: flex-start; gap: var(--space-md); min-width: 0; }
.choice--switch { align-items: center; justify-content: space-between; gap: var(--space-lg); }
.choice-main { display: flex; flex-direction: column; gap: var(--space-xxs); min-width: 0; }
.choice-label { font-size: 14px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.choice-desc { font-size: 12.5px; line-height: 1.55; color: var(--ink-secondary); }

.switch {
  position: relative;
  width: 40px;
  height: 24px;
  padding: 0;
  flex: none;
  background: var(--bg-hover);
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.switch-knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-knob);
  transition: transform 180ms var(--ease), border-color 150ms var(--ease);
}
.switch:hover { border-color: var(--ink-primary); }
.switch:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.switch.is-on { background: var(--ink-primary); border-color: var(--ink-primary); }
.switch.is-on .switch-knob { transform: translateX(16px); border-color: var(--ink-primary); }
.switch:disabled { cursor: not-allowed; opacity: 0.45; }

.radio {
  width: 20px;
  height: 20px;
  padding: 0;
  flex: none;
  display: inline-grid;
  place-items: center;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  border-radius: 50%;
  cursor: pointer;
  transition: border-color 150ms var(--ease), box-shadow 150ms var(--ease), background-color 150ms var(--ease);
}
.radio:hover { border-color: var(--ink-primary); }
.radio:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.radio-dot { width: 8px; height: 8px; border-radius: 50%; background: transparent; transition: background-color 150ms var(--ease), transform 150ms var(--ease); transform: scale(0.4); }
.radio.is-checked { border-color: var(--ink-primary); }
.radio.is-checked .radio-dot { background: var(--ink-primary); transform: scale(1); }
.radio:disabled { cursor: not-allowed; opacity: 0.45; }

/* ---- Tag ---------------------------------------------------------------------------- */
.tag {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  height: 26px;
  padding: 0 var(--space-md);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.01em;
  color: var(--ink-secondary);
  white-space: nowrap;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), color 150ms var(--ease);
}
.tag:hover { border-color: var(--border-strong); color: var(--ink-primary); }
.tag .dot { width: 6px; height: 6px; }
.tag.is-selected { background: var(--ink-primary); border-color: var(--ink-primary); color: var(--btn-ink); }
.tag.is-selected .dot { background: var(--btn-ink); box-shadow: none; border-color: var(--btn-ink); }
.tag.is-selected .dot--low { background: transparent; border-color: var(--btn-ink); }

/* ---- Progress ----------------------------------------------------------------------- */
.progress-field { display: flex; flex-direction: column; gap: var(--space-sm); }
.progress-value {
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
  font-variant-numeric: tabular-nums;
}
.progress { height: 6px; border-radius: 999px; background: var(--bg-hover); overflow: hidden; }
.progress-bar { height: 100%; border-radius: 999px; background: var(--ink-primary); }
.progress.is-indeterminate .progress-bar { width: 35%; animation: indeterminate 1.3s var(--ease) infinite; }

/* ---- Spinner / Skeleton / Avatar ---------------------------------------------------- */
.spinner {
  width: 18px;
  height: 18px;
  flex: none;
  display: inline-block;
  vertical-align: middle;
  border-radius: 50%;
  border: 1.6px solid var(--border-hairline);
  border-top-color: var(--ink-primary);
  animation: spin 800ms linear infinite;
}
.spinner--sm { width: 14px; height: 14px; border-width: 1.4px; }
.spinner--lg { width: 26px; height: 26px; border-width: 2px; }

.skeleton {
  display: inline-block;
  height: 10px;
  border-radius: var(--radius-sm);
  background: linear-gradient(90deg, var(--bg-hover) 25%, var(--bg-subtle) 37%, var(--bg-hover) 63%);
  background-size: 400% 100%;
  animation: shimmer 1.4s ease infinite;
  vertical-align: middle;
  flex: none;
}
.skeleton--title { height: 18px; }
.skeleton--circle { width: 36px; height: 36px; border-radius: 50%; }
.skeleton--pill { height: 26px; border-radius: 999px; }
.skeleton--block { height: 64px; width: 100%; border-radius: var(--radius-md); }

.avatar {
  width: 34px;
  height: 34px;
  flex: none;
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 500;
  letter-spacing: 0.02em;
  color: var(--ink-primary);
}
.avatar--sm { width: 26px; height: 26px; font-size: 10px; }
.avatar--lg { width: 44px; height: 44px; font-size: 13px; }

/* ---- Banner ------------------------------------------------------------------------- */
.banner {
  display: flex;
  align-items: flex-start;
  gap: var(--space-md);
  padding: var(--space-lg) var(--space-lg);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-whisper);
}
.banner-mark { width: 6px; height: 6px; margin-top: var(--space-sm); border-radius: calc(var(--radius-sm) / 6); background: var(--ink-primary); flex: none; }
.banner-body { display: flex; flex-direction: column; gap: var(--space-xs); min-width: 0; }
.banner-title { font-size: 13.5px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.banner-text { margin: 0; font-size: 13px; line-height: 1.6; color: var(--ink-secondary); }
.banner--inverse { background: var(--ink-primary); border-color: var(--ink-primary); }
.banner--inverse .banner-mark { background: var(--btn-ink); }
.banner--inverse .banner-title { color: var(--btn-ink); }
.banner--inverse .banner-text { color: var(--inverse-muted); }
.banner.is-busy { align-items: flex-start; }
.banner-spinner { width: 14px; height: 14px; margin-top: var(--space-xxs); border-color: var(--spinner-track); border-top-color: var(--ink-primary); }
.banner--inverse .banner-spinner { border-color: var(--spinner-inverse); border-top-color: var(--btn-ink); }

/* ---- Icon button -------------------------------------------------------------------- */
.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  padding: 0;
  flex: none;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  color: var(--ink-primary);
  box-shadow: var(--shadow-whisper);
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.icon-btn:hover { background: var(--bg-hover); border-color: var(--border-strong); }
.icon-btn:active { transform: translateY(1px); }
.icon-btn:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.icon-btn--primary { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.icon-btn--primary:hover { background: var(--btn-hover); border-color: var(--btn-hover); color: var(--btn-ink); }
.icon-btn--ghost { background: transparent; border-color: transparent; box-shadow: none; color: var(--ink-secondary); }
.icon-btn--ghost:hover { background: var(--bg-hover); border-color: transparent; color: var(--ink-primary); }
.icon-btn--sm { width: 28px; height: 28px; border-radius: var(--radius-sm); }
.icon-btn--lg { width: 44px; height: 44px; }
.icon-btn:disabled { cursor: not-allowed; transform: none; box-shadow: none; background: var(--bg-subtle); border-color: var(--border-hairline); color: var(--ink-muted); }
.icon-btn.is-loading { pointer-events: none; }
.icon-btn-spinner { margin-right: 0; width: 14px; height: 14px; }

/* ---- Tooltip ------------------------------------------------------------------------ */
.tip-anchor { position: relative; display: inline-flex; }
.tip-bubble {
  display: inline-block;
  max-width: 260px;
  padding: var(--space-sm) var(--space-sm);
  background: var(--ink-primary);
  color: var(--btn-ink);
  border-radius: var(--radius-sm);
  font-family: var(--font-body);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.35;
  letter-spacing: -0.005em;
  white-space: nowrap;
  box-shadow: var(--shadow-tooltip);
}
.tip-bubble::after {
  content: "";
  position: absolute;
  width: 7px;
  height: 7px;
  background: inherit;
  border-radius: calc(var(--radius-sm) / 6);
  transform: rotate(45deg);
}
.tip-bubble--top::after { left: 50%; bottom: -3px; margin-left: calc(var(--space-xxs) * -1.75); }
.tip-bubble--bottom::after { left: 50%; top: -3px; margin-left: calc(var(--space-xxs) * -1.75); }
.tip-bubble--left::after { top: 50%; right: -3px; margin-top: calc(var(--space-xxs) * -1.75); }
.tip-bubble--right::after { top: 50%; left: -3px; margin-top: calc(var(--space-xxs) * -1.75); }
.tip-specimen { display: inline-flex; padding: var(--space-sm) var(--space-xs); }
.tip-bubble--static { white-space: normal; max-width: 220px; }
.tip-anchor > .tip-bubble {
  position: absolute;
  z-index: 35;
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition: opacity 150ms var(--ease), transform 150ms var(--ease);
}
.tip-anchor:hover > .tip-bubble,
.tip-anchor:focus-within > .tip-bubble { opacity: 1; visibility: visible; }
.tip-anchor > .tip-bubble--top { bottom: calc(100% + 9px); left: 50%; transform: translate(-50%, 2px); }
.tip-anchor:hover > .tip-bubble--top,
.tip-anchor:focus-within > .tip-bubble--top { transform: translate(-50%, 0); }
.tip-anchor > .tip-bubble--bottom { top: calc(100% + 9px); left: 50%; transform: translate(-50%, -2px); }
.tip-anchor:hover > .tip-bubble--bottom,
.tip-anchor:focus-within > .tip-bubble--bottom { transform: translate(-50%, 0); }
.tip-anchor > .tip-bubble--left { right: calc(100% + 9px); top: 50%; transform: translate(2px, -50%); }
.tip-anchor:hover > .tip-bubble--left,
.tip-anchor:focus-within > .tip-bubble--left { transform: translate(0, -50%); }
.tip-anchor > .tip-bubble--right { left: calc(100% + 9px); top: 50%; transform: translate(-2px, -50%); }
.tip-anchor:hover > .tip-bubble--right,
.tip-anchor:focus-within > .tip-bubble--right { transform: translate(0, -50%); }

/* ---- Scrollbar ---------------------------------------------------------------------- */
.scrollbar {
  position: relative;
  flex: none;
  background: var(--bg-hover);
  border-radius: 999px;
  overflow: hidden;
}
.scrollbar--v { width: 8px; height: 144px; }
.scrollbar--h { width: 100%; min-width: 180px; height: 8px; }
.scrollbar-thumb {
  position: absolute;
  background: var(--border-strong);
  border-radius: 999px;
  transition: background-color 150ms var(--ease);
}
.scrollbar-thumb--v { width: 100%; height: 36%; }
.scrollbar-thumb--h { height: 100%; width: 36%; }
.scrollbar:hover .scrollbar-thumb { background: var(--ink-muted); }
.table-scroll::-webkit-scrollbar, .drawer-body::-webkit-scrollbar, .dialog-wrap::-webkit-scrollbar { width: 8px; height: 8px; }
.table-scroll::-webkit-scrollbar-thumb, .drawer-body::-webkit-scrollbar-thumb, .dialog-wrap::-webkit-scrollbar-thumb { background: var(--border-strong); border-radius: 999px; }
.table-scroll::-webkit-scrollbar-track, .drawer-body::-webkit-scrollbar-track, .dialog-wrap::-webkit-scrollbar-track { background: transparent; }

/* ---- Empty state -------------------------------------------------------------------- */
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-sm);
  padding: var(--space-2xl) var(--space-xl);
  text-align: center;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
}
.empty-art {
  width: 40px;
  height: 40px;
  margin-bottom: var(--space-sm);
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  color: var(--ink-secondary);
}
.empty-title { font-size: 14.5px; font-weight: 500; letter-spacing: -0.008em; color: var(--ink-primary); }
.empty-desc { margin: 0; max-width: 38ch; font-size: 13px; line-height: 1.6; color: var(--ink-secondary); }
.empty-actions { margin-top: var(--space-md); display: flex; flex-wrap: wrap; justify-content: center; gap: var(--space-md); }

/* ---- Drawer ------------------------------------------------------------------------- */
.drawer-scrim {
  position: fixed;
  inset: 0;
  z-index: 42;
  background: var(--scrim);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.drawer-wrap {
  position: fixed;
  inset: 0;
  z-index: 44;
  display: flex;
  justify-content: flex-end;
}
.drawer-wrap--left { justify-content: flex-start; }
.drawer {
  width: min(420px, 100vw);
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
  border-left: 1px solid var(--border-hairline);
  box-shadow: var(--shadow-drawer);
}
.drawer-wrap--left .drawer { border-left: 0; border-right: 1px solid var(--border-hairline); box-shadow: var(--shadow-drawer-left); }
.drawer-head {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  padding: var(--space-xl) var(--space-xl) var(--space-xl);
  border-bottom: 1px solid var(--border-hairline);
}
.drawer-eyebrow {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.drawer-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 24px;
  font-weight: 600;
  line-height: 1.12;
  letter-spacing: -0.035em;
  color: var(--ink-primary);
}
.drawer-body {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-lg);
  padding: var(--space-xl) var(--space-xl) var(--space-2xl);
}

/* ---- Tabs --------------------------------------------------------------------------- */
.tabs {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xxs);
  border-bottom: 1px solid var(--border-hairline);
}
.tab {
  height: 40px;
  padding: 0 var(--space-lg);
  margin-bottom: calc(var(--space-xxs) / -2);
  background: none;
  border: 0;
  border-bottom: 2px solid transparent;
  font-family: var(--font-body);
  font-size: 13.5px;
  font-weight: 500;
  letter-spacing: -0.005em;
  color: var(--ink-secondary);
  cursor: pointer;
  transition: color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.tab:hover { color: var(--ink-primary); }
.tab:focus-visible { outline: none; color: var(--ink-primary); box-shadow: var(--focus-halo); border-radius: calc(var(--radius-sm) * 2 / 3) calc(var(--radius-sm) * 2 / 3) 0 0; }
.tab.is-selected { color: var(--ink-primary); border-bottom-color: var(--ink-primary); }
.tab:disabled { color: var(--ink-muted); cursor: not-allowed; opacity: 0.6; }

/* ---- Card & generic containers (galleries) ------------------------------------------ */
.card {
  min-width: 0;
  padding: var(--space-xl) var(--space-xl) var(--space-xl);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-whisper);
}
.card--wide { grid-column: 1 / -1; }
.card-title {
  margin: 0 0 var(--space-lg);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-secondary);
}
.card-body { display: flex; flex-direction: column; gap: var(--space-lg); min-width: 0; }
.g-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-md); min-width: 0; }
.g-row > .btn { flex: none; }
.g-row > .field { flex: 1 1 220px; min-width: 0; }
.stack { display: flex; flex-direction: column; gap: var(--space-lg); min-width: 0; }
.stack-item { min-width: 0; }
.group-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.body-text { margin: 0; font-size: 13.5px; line-height: 1.65; color: var(--ink-secondary); }
.separator { border: 0; border-top: 1px solid var(--border-hairline); margin: var(--space-xxs) 0; }
.separator--v {
  display: inline-block;
  width: 1px;
  height: 1.1em;
  border: 0;
  border-left: 1px solid var(--border-hairline);
  margin: 0 var(--space-xxs);
  vertical-align: middle;
}

/* ---- Layout primitives -------------------------------------------------------------- */
.trel-stack { position: relative; display: grid; min-width: 0; }
.trel-stack > * { grid-area: 1 / 1; }
.trel-positioned { min-width: 0; max-width: 100%; }
.trel-grid { display: grid; min-width: 0; }
.trel-grid > * { min-width: 0; }
.trel-wrap { display: flex; flex-wrap: wrap; min-width: 0; }
.trel-padding { min-width: 0; }
.trel-spacer { flex: 1 1 auto; min-width: 0; min-height: 0; }
.trel-scroll {
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-width: thin;
  scrollbar-color: var(--border-strong) transparent;
  padding-right: var(--space-xs);
}
.trel-scroll--v { display: flex; flex-direction: column; gap: var(--space-md); }
.trel-scroll--h {
  display: flex;
  gap: var(--space-md);
  align-items: center;
  overflow-x: auto;
  overflow-y: hidden;
  padding-bottom: var(--space-xs);
}
.trel-scroll:focus-visible {
  outline: none;
  border-radius: var(--radius-sm);
  box-shadow: var(--focus-halo);
}

/* ---- Standalone icon / image / badge ------------------------------------------------ */
.trel-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  vertical-align: middle;
  color: var(--ink-primary);
}
.trel-icon--muted { color: var(--ink-secondary); }
.trel-icon--accent { color: var(--accent-dot); }
.trel-image { margin: 0; display: inline-block; min-width: 0; line-height: 0; }
.trel-image img { display: block; width: 100%; height: 100%; object-fit: cover; }
.trel-image--rounded img,
.trel-image--rounded .trel-image-fallback { border-radius: var(--radius-md); }
.trel-image--circle img,
.trel-image--circle .trel-image-fallback { border-radius: 50%; }
.trel-image--contain img { object-fit: contain; }
.trel-image--fallback .trel-image-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  padding: var(--space-sm);
  overflow: hidden;
  background: var(--bg-subtle);
  border: 1px dashed var(--border-strong);
  color: var(--ink-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.3;
  text-align: center;
}
.trel-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 var(--space-xs);
  border-radius: 999px;
  background: var(--ink-primary);
  color: var(--btn-ink);
  font-family: var(--font-mono);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
}
.trel-badge--accent { background: var(--accent-dot); color: var(--accent-ink); }
.trel-badge--muted {
  background: var(--bg-subtle);
  color: var(--ink-secondary);
  border: 1px solid var(--border-hairline);
}
.trel-badge--dot { width: 8px; height: 8px; min-width: 0; padding: 0; }
.trel-badge-standalone { display: inline-flex; align-items: center; }
.trel-badge-wrap { position: relative; display: inline-flex; align-items: center; min-width: 0; }
.trel-badge-wrap > .trel-badge {
  position: absolute;
  top: -6px;
  right: -8px;
  box-shadow: 0 0 0 2px var(--bg-canvas);
  pointer-events: none;
}
.trel-badge-wrap--dot > .trel-badge { top: -2px; right: -2px; }

/* ---- Batch 2 inputs & overlays ------------------------------------------------------ */
.trel-slider-head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-md); }
.trel-slider-out {
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-secondary);
}
.trel-slider-input { width: 100%; height: 20px; margin: 0; accent-color: var(--ink-primary); cursor: pointer; }
.trel-slider-input:disabled { cursor: not-allowed; opacity: 0.5; }
.trel-slider-input:focus-visible { outline: none; box-shadow: var(--focus-halo); border-radius: calc(var(--radius-sm) * 2 / 3); }
.trel-number-row { display: flex; align-items: center; gap: var(--space-sm); }
.trel-number-row .input { flex: 1 1 auto; min-width: 0; }
.trel-input-wrap { position: relative; display: flex; align-items: center; gap: var(--space-sm); min-width: 0; }
.trel-input-wrap .input { flex: 1 1 auto; min-width: 0; }
.trel-input-wrap--clear .input { padding-right: var(--space-2xl); }
.trel-input-wrap--mono .input { font-family: var(--font-mono); font-size: 13px; }
.trel-input-clear {
  position: absolute;
  right: 8px;
  top: 50%;
  transform: translateY(-50%);
  width: 26px;
  height: 26px;
  display: inline-grid;
  place-items: center;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--ink-muted);
  cursor: pointer;
}
.trel-input-clear:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-input-clear:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-input-count {
  margin-left: var(--space-sm);
  font-family: var(--font-mono);
  font-size: 10.5px;
  color: var(--ink-muted);
}
.trel-affix {
  flex: none;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink-muted);
}
.trel-search-wrap { position: relative; display: flex; align-items: center; }
.trel-search-icon {
  position: absolute;
  left: 12px;
  display: inline-flex;
  color: var(--ink-muted);
  pointer-events: none;
}
.trel-search { padding-left: var(--space-2xl); }
.trel-search-results {
  display: flex;
  flex-direction: column;
  gap: var(--space-xs);
  padding: var(--space-sm);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
}
.trel-search-results .btn { justify-content: flex-start; width: 100%; }
.trel-multiselect-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  max-height: 180px;
  overflow-y: auto;
  padding: var(--space-md);
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-multiselect-empty { font-size: 12.5px; color: var(--ink-muted); }
.trel-segmented {
  display: inline-flex;
  flex-wrap: wrap;
  gap: var(--space-xxs);
  padding: var(--space-xxs);
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-segment {
  height: 30px;
  padding: 0 var(--space-md);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ink-secondary);
  cursor: pointer;
  transition: background-color 150ms var(--ease), color 150ms var(--ease);
}
.trel-segment:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-segment.is-selected { background: var(--btn-bg); color: var(--btn-ink); }
.trel-segment:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-segment:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-datepicker {
  width: 280px;
  max-width: 100%;
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  padding: var(--space-lg);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-whisper);
}
.trel-cal-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-sm); }
.trel-cal-title {
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--ink-primary);
}
.trel-cal-nav {
  width: 28px;
  height: 28px;
  display: inline-grid;
  place-items: center;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-cal-nav:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-cal-nav:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-cal-grid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: var(--space-xxs); }
.trel-cal-week {
  padding: var(--space-xxs) 0;
  text-align: center;
  font-family: var(--font-mono);
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--ink-muted);
}
.trel-cal-blank { height: 30px; }
.trel-cal-day {
  height: 30px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-cal-day:hover { background: var(--bg-hover); }
.trel-cal-day:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-cal-day.is-selected { background: var(--btn-bg); color: var(--btn-ink); font-weight: 600; }
.trel-cal-nav:disabled,
.trel-cal-day:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-cal-foot {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.trel-time-wrap { display: flex; align-items: center; gap: var(--space-sm); }
.trel-time-wrap .trel-icon { color: var(--ink-muted); }
.trel-time-wrap .input.trel-time { max-width: 160px; }
.trel-menu {
  min-width: 200px;
  max-width: 320px;
  display: flex;
  flex-direction: column;
  gap: var(--space-xxs);
  padding: var(--space-sm);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
}
.trel-menu-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-lg);
  width: 100%;
  padding: var(--space-sm) var(--space-md);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 13px;
  text-align: left;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-menu-item:hover { background: var(--bg-hover); }
.trel-menu-item:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-menu-item:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-menu-item--static { cursor: default; }
.trel-menu-meta {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.04em;
  color: var(--ink-muted);
}
.sheet-scrim {
  position: fixed;
  inset: 0;
  z-index: 46;
  background: var(--scrim);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.sheet-wrap {
  position: fixed;
  inset: 0;
  z-index: 48;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  pointer-events: none;
}
.sheet {
  width: min(680px, 100vw);
  max-height: 75vh;
  display: flex;
  flex-direction: column;
  pointer-events: auto;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-bottom: 0;
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  box-shadow: var(--shadow-sheet);
}
.sheet-head {
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding: var(--space-xl) var(--space-xl) var(--space-lg);
  border-bottom: 1px solid var(--border-hairline);
}
.sheet-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 19px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.sheet-subtitle { margin: 0; font-size: 13px; color: var(--ink-secondary); }
.sheet-body {
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-lg);
  padding: var(--space-lg) var(--space-xl) var(--space-xl);
}
.confirm-scrim {
  position: fixed;
  inset: 0;
  z-index: 50;
  background: var(--scrim);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.confirm-wrap {
  position: fixed;
  inset: 0;
  z-index: 52;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-xl);
}
.confirm-dialog {
  width: min(420px, 100%);
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  padding: var(--space-xl) var(--space-xl) var(--space-xl);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.confirm-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 17px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.confirm-message { margin: 0; font-size: 13.5px; line-height: 1.6; color: var(--ink-secondary); }
.confirm-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-sm);
  margin-top: var(--space-sm);
}

/* ---- P0/P1/P2 component batch ------------------------------------------------------- */
.trel-form { display: flex; flex-direction: column; gap: var(--space-lg); min-width: 0; }
.trel-form-field { min-width: 0; }
.trel-pagination { display: inline-flex; flex-wrap: wrap; align-items: center; gap: var(--space-xs); }
.trel-page-btn {
  min-width: 30px;
  height: 30px;
  padding: 0 var(--space-sm);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-canvas);
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-page-btn:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-page-btn.is-current { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-page-btn:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-page-btn:disabled { opacity: 0.45; cursor: not-allowed; }

.trel-expansion { border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-canvas); overflow: hidden; }
.trel-expansion-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
  border: 0;
  background: transparent;
  font-family: var(--font-body);
  font-size: 13.5px;
  font-weight: 500;
  text-align: left;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-expansion-head:hover { background: var(--bg-hover); }
.trel-expansion-head:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-expansion-title { flex: 1 1 auto; }
.trel-expansion-sub { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-expansion-chevron { display: inline-flex; transition: transform 150ms var(--ease); }
.trel-expansion.is-open .trel-expansion-chevron { transform: rotate(180deg); }
.trel-expansion-body { display: flex; flex-direction: column; gap: var(--space-md); padding: var(--space-md) var(--space-lg) var(--space-lg); border-top: 1px solid var(--border-hairline); }

.trel-breadcrumb { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); font-size: 12.5px; color: var(--ink-secondary); }
.trel-crumb { border: 0; background: transparent; padding: 0; font-family: var(--font-body); font-size: 12.5px; color: var(--ink-secondary); cursor: pointer; }
.trel-crumb:hover { color: var(--ink-primary); text-decoration: underline; }
.trel-crumb.is-current { color: var(--ink-primary); font-weight: 500; }
.trel-crumb-sep { color: var(--ink-muted); }

.trel-tree, .trel-tree-group { list-style: none; margin: 0; padding-left: var(--space-lg); display: flex; flex-direction: column; gap: var(--space-xs); }
.trel-tree { padding-left: 0; font-size: 13px; }
.trel-tree-item { padding: var(--space-xs) 0; }
.trel-tree-label { color: var(--ink-primary); }
.trel-tree-desc { margin-left: var(--space-sm); font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }

.trel-stepper { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--space-md); }
.trel-step { display: flex; align-items: flex-start; gap: var(--space-md); }
.trel-step-marker {
  width: 24px;
  height: 24px;
  flex: none;
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  border: 1px solid var(--border-strong);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--ink-secondary);
  background: var(--bg-canvas);
}
.trel-step.is-done .trel-step-marker { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-step.is-current .trel-step-marker { border-color: var(--ink-primary); color: var(--ink-primary); font-weight: 600; }
.trel-step-text { display: flex; flex-direction: column; gap: var(--space-xxs); padding-top: var(--space-xs); }
.trel-step-title { font-size: 13px; font-weight: 500; color: var(--ink-primary); }
.trel-step-desc { font-size: 12px; color: var(--ink-secondary); }

.trel-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--space-xs);
  height: 26px;
  padding: 0 var(--space-md);
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  background: var(--bg-canvas);
  font-family: var(--font-body);
  font-size: 12px;
  color: var(--ink-secondary);
  cursor: default;
}
button.trel-chip { cursor: pointer; }
.trel-chip:hover { border-color: var(--border-strong); color: var(--ink-primary); }
.trel-chip:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-chip.is-selected { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-chip--filter, .trel-chip--choice { cursor: pointer; }
.trel-chip-check { display: inline-flex; }
.trel-chip-x { display: inline-flex; padding: 0; border: 0; background: transparent; color: inherit; cursor: pointer; }

.trel-upload {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-sm);
  padding: var(--space-xl);
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-lg);
  background: var(--bg-subtle);
  text-align: center;
}
.trel-upload-icon { display: inline-flex; color: var(--ink-secondary); }
.trel-upload-title { font-size: 13.5px; font-weight: 500; color: var(--ink-primary); }
.trel-upload-desc { font-size: 12px; color: var(--ink-secondary); }
.trel-upload-actions { margin-top: var(--space-sm); display: flex; gap: var(--space-sm); flex-wrap: wrap; justify-content: center; }
.trel-upload[data-trel-action] { cursor: pointer; }
.trel-upload[data-trel-action]:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.trel-upload.is-dragover { border-color: var(--accent-dot); background: var(--bg-hover); }
.trel-upload-input { position: absolute; width: 1px; height: 1px; padding: 0; margin: calc(var(--space-xxs) / -2); overflow: hidden; clip: rect(0, 0, 0, 0); white-space: nowrap; border: 0; }
.trel-upload-selected { font-family: var(--font-mono); font-size: 11px; color: var(--ink-secondary); overflow-wrap: anywhere; text-align: center; }

.trel-color-wrap { display: flex; align-items: center; gap: var(--space-md); }
.trel-color { width: 44px; height: 36px; padding: var(--space-xxs); border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); background: var(--bg-canvas); cursor: pointer; }
.trel-color-hex { font-family: var(--font-mono); font-size: 11.5px; color: var(--ink-secondary); }

.trel-rating { display: inline-flex; align-items: center; gap: var(--space-xxs); }
.trel-star { display: inline-grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--border-strong); cursor: pointer; }
.trel-star:hover { color: var(--ink-secondary); }
.trel-star:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-star.is-active { color: var(--ink-primary); }
.trel-star.is-active svg { fill: currentColor; }

.trel-tag-input { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); }
.trel-tag-item { display: inline-flex; align-items: center; gap: var(--space-xs); height: 24px; padding: 0 var(--space-xs) 0 var(--space-sm); border-radius: 999px; background: var(--bg-subtle); border: 1px solid var(--border-hairline); font-size: 11.5px; color: var(--ink-secondary); }
.trel-tag-remove { display: inline-flex; align-items: center; justify-content: center; width: 16px; height: 16px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--ink-muted); cursor: pointer; }
.trel-tag-remove:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-tag-remove:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-tag-field { flex: 1 1 140px; min-width: 120px; width: auto; }
.trel-masked, .trel-otp { font-family: var(--font-mono); font-size: 13px; }
.trel-otp { letter-spacing: 0.35em; max-width: 200px; }

.trel-timeline { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 0; }
.trel-timeline-item { position: relative; display: flex; gap: var(--space-md); padding: 0 0 var(--space-lg) 0; }
.trel-timeline-item::before { content: ""; position: absolute; left: 4px; top: 12px; bottom: 0; width: 1px; background: var(--border-hairline); }
.trel-timeline-item:last-child::before { display: none; }
.trel-timeline-dot { width: 9px; height: 9px; margin-top: var(--space-xs); flex: none; border-radius: 50%; background: var(--ink-primary); }
.trel-timeline-content { min-width: 0; flex: 1 1 auto; }

.trel-carousel { display: flex; flex-direction: column; gap: var(--space-md); }
.trel-carousel-viewport { padding: var(--space-xs); }
.trel-carousel-controls { display: flex; align-items: center; justify-content: center; gap: var(--space-md); }
.trel-carousel-nav { width: 28px; height: 28px; display: inline-grid; place-items: center; border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); background: var(--bg-canvas); color: var(--ink-secondary); cursor: pointer; }
.trel-carousel-nav:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-carousel-nav:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-carousel-dots { display: inline-flex; gap: var(--space-xs); }
.trel-carousel-dot { width: 7px; height: 7px; padding: 0; border: 0; border-radius: 50%; background: var(--border-strong); cursor: pointer; }
.trel-carousel-dot.is-active { background: var(--ink-primary); }

.trel-stat { display: flex; flex-direction: column; gap: var(--space-xs); padding: var(--space-lg) var(--space-lg); border: 1px solid var(--border-hairline); border-radius: var(--radius-lg); background: var(--bg-canvas); box-shadow: var(--shadow-whisper); }
.trel-stat-label { font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--ink-muted); }
.trel-stat-value { font-family: var(--font-display); font-size: 26px; font-weight: 600; letter-spacing: -0.04em; color: var(--ink-primary); }
.trel-stat-delta { font-family: var(--font-mono); font-size: 11px; color: var(--ink-secondary); }

.trel-chart { height: 120px; display: flex; align-items: stretch; padding: var(--space-sm); border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }
.trel-chart-bars { display: flex; align-items: flex-end; gap: var(--space-sm); width: 100%; height: 100%; }
.trel-chart-bar { flex: 1 1 0; min-width: 6px; border-radius: calc(var(--radius-sm) / 2) calc(var(--radius-sm) / 2) 0 0; background: var(--ink-primary); opacity: 0.82; }
.trel-chart-bar:hover { opacity: 1; }

.trel-heatmap { display: grid; gap: var(--space-xs); }
.trel-heat-cell { aspect-ratio: 1 / 1; min-width: 12px; border-radius: calc(var(--radius-sm) / 2); border: 1px solid var(--border-hairline); }
.trel-heat--0 { background: var(--bg-subtle); }
.trel-heat--1 { background: var(--bg-hover); }
.trel-heat--2 { background: var(--border-strong); }
.trel-heat--3 { background: var(--ink-secondary); }
.trel-heat--4 { background: var(--ink-primary); }

.trel-code {
  margin: 0;
  padding: var(--space-lg) var(--space-lg);
  max-height: 280px;
  overflow: auto;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  background: var(--bg-subtle);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.65;
  color: var(--ink-primary);
  white-space: pre;
}
.trel-code:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-code-line { display: block; }
.trel-code-line.is-add { background: var(--accent-soft); }
.trel-code-line.is-del { background: var(--ink-soft); text-decoration: line-through; opacity: 0.75; }

.trel-richtext { font-size: 13.5px; line-height: 1.65; color: var(--ink-secondary); }
.trel-richtext h1, .trel-richtext h2, .trel-richtext h3, .trel-richtext h4, .trel-richtext h5, .trel-richtext h6 { margin: 0 0 var(--space-sm); color: var(--ink-primary); letter-spacing: -0.02em; }
.trel-richtext h1 { font-size: 20px; }
.trel-richtext h2 { font-size: 17px; }
.trel-richtext h3 { font-size: 15px; }
.trel-richtext h4 { font-size: 13.5px; }
.trel-richtext h5 { font-size: 12.5px; }
.trel-richtext h6 { font-size: 12px; text-transform: uppercase; letter-spacing: 0.04em; }
.trel-richtext p { margin: 0 0 var(--space-sm); }
.trel-richtext ul, .trel-richtext ol { margin: 0 0 var(--space-sm); padding-left: var(--space-xl); }
.trel-richtext li { margin: 0 0 var(--space-xxs); }
.trel-richtext li > ul, .trel-richtext li > ol { margin-top: var(--space-xxs); margin-bottom: 0; }
.trel-richtext code { padding: var(--space-xxs) var(--space-xs); border-radius: calc(var(--radius-sm) * 2 / 3); background: var(--bg-hover); font-family: var(--font-mono); font-size: 12px; color: var(--ink-primary); }
.trel-richtext a { color: var(--ink-primary); text-underline-offset: 2px; }
.trel-richtext del { color: var(--ink-muted); }
.trel-richtext blockquote { margin: 0 0 var(--space-sm); padding-left: var(--space-md); border-left: 2px solid var(--border-strong); color: var(--ink-secondary); }
.trel-richtext blockquote > :last-child { margin-bottom: 0; }
.trel-richtext hr { margin: var(--space-md) 0; border: 0; border-top: 1px solid var(--border-hairline); }
.trel-richtext .trel-md-tablewrap { margin: 0 0 var(--space-sm); overflow-x: auto; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); }
.trel-richtext .trel-md-table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
.trel-richtext .trel-md-table th, .trel-richtext .trel-md-table td { padding: var(--space-sm) var(--space-md); border-bottom: 1px solid var(--border-hairline); text-align: left; vertical-align: top; }
.trel-richtext .trel-md-table th { background: var(--bg-subtle); color: var(--ink-primary); font-weight: 600; }
.trel-richtext .trel-md-table tbody tr:last-child td { border-bottom: 0; }
.trel-richtext .trel-md-table [data-align="left"] { text-align: left; }
.trel-richtext .trel-md-table [data-align="center"] { text-align: center; }
.trel-richtext .trel-md-table [data-align="right"] { text-align: right; }
.trel-richtext .trel-codeblock { margin: 0 0 var(--space-sm); border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); overflow: hidden; }
.trel-richtext .trel-codeblock-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-sm); padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-md); border-bottom: 1px solid var(--border-hairline); background: var(--bg-canvas); }
.trel-richtext .trel-codeblock-lang { font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--ink-muted); }
.trel-richtext .trel-codeblock-copy { padding: var(--space-xxs) var(--space-sm); border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); background: var(--bg-canvas); color: var(--ink-secondary); font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.04em; text-transform: uppercase; cursor: pointer; }
.trel-richtext .trel-codeblock-copy:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-richtext .trel-codeblock-copy:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-richtext .trel-codeblock-copy.is-copied { border-color: var(--accent-dot); color: var(--ink-primary); }
.trel-richtext .trel-codeblock-copy.is-copy-failed { border-color: var(--accent-dot); color: var(--ink-secondary); }
.trel-richtext .trel-codeblock-pre { margin: 0; padding: var(--space-lg); overflow-x: auto; font-family: var(--font-mono); font-size: 12px; line-height: 1.65; color: var(--ink-primary); white-space: pre; }
.trel-richtext .trel-codeblock-pre code { padding: 0; border-radius: 0; background: transparent; font-size: inherit; color: inherit; white-space: pre; }

.trel-tabpanel { padding-top: var(--space-md); }
.trel-tabpanel[hidden] { display: none; }

.trel-popover {
  position: relative;
  max-width: 300px;
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding: var(--space-md) var(--space-lg);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
  font-size: 12.5px;
  color: var(--ink-secondary);
}
.trel-popover-title { font-size: 13px; font-weight: 600; color: var(--ink-primary); }
.trel-popover-text { margin: 0; line-height: 1.55; }
.trel-popover.is-open, .trel-hovercard.is-open { border-color: var(--accent-dot); box-shadow: var(--shadow-dialog); }
.trel-hovercard { border-color: var(--border-strong); }
.tip-bubble--rich { display: inline-flex; flex-direction: column; gap: var(--space-xs); }
.tip-bubble-body { font-weight: 400; opacity: 0.78; white-space: normal; }

.trel-command {
  width: min(460px, 100%);
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding: var(--space-md);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.trel-command-input-wrap { position: relative; display: flex; align-items: center; }
.trel-command-input { padding-left: var(--space-2xl); }
.trel-command-list { display: flex; flex-direction: column; gap: var(--space-xxs); max-height: 260px; overflow-y: auto; }
.trel-command-list .trel-menu-item.is-active { background: var(--bg-hover); }
.trel-menu--context { border-radius: var(--radius-md); box-shadow: var(--shadow-dialog); }
.trel-menu--context.is-open { z-index: 80; }

.trel-refresh { display: inline-flex; align-items: center; gap: var(--space-sm); font-family: var(--font-mono); font-size: 11px; letter-spacing: 0.04em; color: var(--ink-secondary); }

.trel-appbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-md);
  min-height: 52px;
  padding: 0 var(--space-lg);
  background: var(--bg-canvas);
  border-bottom: 1px solid var(--border-hairline);
}
.trel-appbar-title { font-size: 14px; font-weight: 600; letter-spacing: -0.01em; color: var(--ink-primary); }
.trel-appbar-actions { display: flex; align-items: center; gap: var(--space-sm); }
.trel-navbar {
  display: flex;
  align-items: stretch;
  justify-content: space-around;
  gap: var(--space-xs);
  padding: var(--space-xs);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-navrail {
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
  gap: var(--space-xs);
  width: 76px;
  padding: var(--space-sm);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-nav-item {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-xs);
  padding: var(--space-sm) var(--space-md);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 11.5px;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-nav-item:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-nav-item:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-nav-item.is-selected { background: var(--bg-subtle); color: var(--ink-primary); font-weight: 500; }
.trel-nav-icon { display: inline-flex; }
.trel-navdrawer {
  width: 240px;
  max-width: 100%;
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding: var(--space-lg);
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
}
.trel-navdrawer-title { font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--ink-muted); padding: var(--space-xs) var(--space-sm); }
.trel-scaffold { display: flex; flex-direction: column; gap: var(--space-md); min-width: 0; }

.trel-map {
  position: relative;
  min-height: 160px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-xs);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  background:
    linear-gradient(90deg, var(--border-hairline) 1px, transparent 1px) 0 0 / 28px 28px,
    linear-gradient(0deg, var(--border-hairline) 1px, transparent 1px) 0 0 / 28px 28px,
    var(--bg-subtle);
  color: var(--ink-secondary);
}
.trel-map-pin { display: inline-flex; color: var(--ink-primary); }
.trel-map-label { font-size: 12.5px; font-weight: 500; color: var(--ink-primary); }
.trel-map-coords { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-webview { width: 100%; height: 200px; overflow: hidden; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }
.trel-webview iframe { display: block; width: 100%; height: 100%; border: 0; }
.trel-webview--fallback, .trel-video--fallback {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-xs);
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-md);
  background: var(--bg-subtle);
  font-size: 12.5px;
  color: var(--ink-secondary);
  min-height: 140px;
}
.trel-media-note { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-video { width: 100%; max-height: 320px; border-radius: var(--radius-md); background: var(--video-canvas); }
.trel-canvas { max-width: 100%; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }

/* ---- Table enhancements ------------------------------------------------------------- */
.table--sticky thead th { position: sticky; top: 0; z-index: 2; background: var(--bg-subtle); }
.table--virtual tbody tr { content-visibility: auto; contain-intrinsic-size: auto 48px; }
.table--dense th { padding: var(--space-sm) var(--space-md); }
.table--dense td { padding: var(--space-sm) var(--space-md); }
.table--striped tbody tr:nth-child(even) td { background: var(--bg-subtle); }
.table th.pin-left, .table td.pin-left { position: sticky; left: 0; z-index: 1; background: var(--bg-canvas); }
.table th.pin-right, .table td.pin-right { position: sticky; right: 0; z-index: 1; background: var(--bg-canvas); }
.row--tree td:first-child { padding-left: calc(var(--space-lg) + var(--depth, 0) * var(--space-lg)); }
.row-expand td { padding: 0 0 var(--space-md); background: var(--bg-subtle); }
.row-detail { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: var(--space-sm); padding: var(--space-md) var(--space-lg); border-radius: var(--radius-sm); background: var(--bg-subtle); }
.row-detail-cell { display: flex; flex-direction: column; gap: var(--space-xxs); font-size: 12px; color: var(--ink-primary); }
.row-detail-label { font-family: var(--font-mono); font-size: 10px; letter-spacing: 0.05em; text-transform: uppercase; color: var(--ink-muted); }

/* ---- Avatar / progress / scrollbar / list enhancements ------------------------------- */
.avatar { position: relative; overflow: visible; }
.avatar-img { width: 100%; height: 100%; object-fit: cover; border-radius: 50%; display: block; }
.avatar-status {
  position: absolute;
  right: -1px;
  bottom: -1px;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  border: 2px solid var(--bg-canvas);
  background: var(--ink-muted);
}
.avatar-status--online { background: var(--accent-dot); }
.avatar-status--away { background: var(--border-strong); }
.avatar-status--offline { background: var(--ink-muted); }
.progress-field--circular { align-items: center; gap: var(--space-sm); }
.trel-ring { position: relative; display: inline-grid; place-items: center; width: 48px; height: 48px; }
.trel-ring svg { position: absolute; inset: 0; }
.trel-ring-track { fill: none; stroke: var(--border-hairline); stroke-width: 4; }
.trel-ring-bar { fill: none; stroke: var(--ink-primary); stroke-width: 4; stroke-linecap: round; transition: stroke-dashoffset 220ms var(--ease); }
.trel-ring-text { font-family: var(--font-mono); font-size: 10px; color: var(--ink-secondary); }
.trel-scrollbar-real { display: flex; align-items: stretch; gap: var(--space-sm); min-width: 0; }
.trel-scrollbar-view { flex: 1 1 auto; min-width: 0; max-height: 200px; overflow: auto; scrollbar-width: none; }
.trel-scrollbar-view::-webkit-scrollbar { display: none; }
.stack--virtual { overflow-y: auto; padding-right: var(--space-xs); }
.stack--virtual > * { content-visibility: auto; contain-intrinsic-size: auto 42px; }
.stack-item--swipe { border-left: 2px solid var(--ink-primary); padding-left: var(--space-md); }
.stack > .group-title { font-size: 12px; font-family: var(--font-mono); text-transform: uppercase; letter-spacing: 0.06em; color: var(--ink-muted); }
.stack-item-desc { margin: var(--space-xxs) 0 0; font-size: 12.5px; color: var(--ink-secondary); }

@keyframes trel-fade-in {
  from { opacity: 0; }
  to { opacity: 1; }
}
@keyframes trel-slide-up {
  from { opacity: 0; transform: translateY(12px); }
  to { opacity: 1; transform: translateY(0); }
}
.dialog, .confirm-dialog, .trel-popover, .trel-command { animation: trel-fade-in 160ms var(--ease); }
.sheet { animation: trel-slide-up 200ms var(--ease); }
.toast { animation: trel-slide-up 180ms var(--ease); }

.trel-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-md);
  min-height: 120px;
  padding: var(--space-xl);
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  color: var(--ink-secondary);
}
.trel-loading-text { display: flex; flex-direction: column; gap: var(--space-xxs); }
.trel-loading-title { font-size: 13.5px; font-weight: 500; color: var(--ink-primary); }
.trel-loading-desc { font-size: 12.5px; color: var(--ink-secondary); }
.inline-status {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

@keyframes spin {
  to { transform: rotate(360deg); }
}
@keyframes shimmer {
  0% { background-position: 100% 50%; }
  100% { background-position: 0 50%; }
}
@keyframes indeterminate {
  0% { transform: translateX(-110%); }
  100% { transform: translateX(320%); }
}

@media (max-width: 760px) {
  .topbar { padding: 0 var(--space-lg); }
  .brand-page { display: none; }
  .hero { padding: var(--space-2xl) var(--space-xl) var(--space-2xl); }
  .fallback { grid-template-columns: 1fr; padding: var(--space-xl) var(--space-xl) var(--space-2xl); gap: var(--space-lg); }
  .card { padding: var(--space-lg); }
  .toolbar { padding: var(--space-lg) var(--space-xl); }
  .toolbar-group--end { margin-left: 0; }
  .table th { padding: var(--space-md) var(--space-lg); }
  .table td { padding: var(--space-md) var(--space-lg); }
  .stage-meta { padding: var(--space-md) var(--space-lg); }
  .footer { padding: var(--space-lg) var(--space-xl); flex-direction: column; align-items: flex-start; }
  .dialog { padding: var(--space-xl); }
  .dialog-title { font-size: 24px; }
  .btn { height: 44px; }
  .btn--sm { height: 36px; }
  .crosshair { display: none; }
  .toast { max-width: calc(100vw - 24px); white-space: normal; }
}

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation: none !important; transition: none !important; }
}
"#;

/// Markdown syntax highlighting and collapsible chat block styles.
///
/// The token palette is a documented fixed light/dark fallback (light values by default,
/// `body.trel--dark` overrides) exposed through `--trel-syn-*` custom properties so a theme
/// `[css]` / `[dark.css]` block or `RenderOptions::extra_css` can override individual
/// colors; layout/spacing still resolves through the normal theme tokens.
pub(crate) const MARKDOWN_CSS: &str = r#"
/* Approximate syntax palette; `--trel-syn-*` can be overridden from theme `[css]` / extra CSS. */
.trel-richtext .trel-tok-keyword { color: var(--trel-syn-keyword, #cf222e); font-weight: 500; }
.trel-richtext .trel-tok-type { color: var(--trel-syn-type, #8250df); }
.trel-richtext .trel-tok-string { color: var(--trel-syn-string, #0a3069); }
.trel-richtext .trel-tok-number { color: var(--trel-syn-number, #0550ae); }
.trel-richtext .trel-tok-comment { color: var(--trel-syn-comment, #6e7781); font-style: italic; }
.trel-richtext .trel-tok-operator { color: var(--trel-syn-operator, #57606a); }
.trel-richtext .trel-tok-punct { color: var(--trel-syn-punct, #57606a); }
.trel-richtext .trel-tok-function { color: var(--trel-syn-function, #8250df); }
.trel-richtext .trel-tok-property { color: var(--trel-syn-property, #953800); }
.trel-richtext .trel-tok-tag { color: var(--trel-syn-tag, #116329); }
.trel-richtext .trel-tok-attr { color: var(--trel-syn-attr, #0550ae); }
.trel-richtext .trel-tok-meta { color: var(--trel-syn-meta, #0550ae); }
.trel-richtext .trel-tok-variable { color: var(--trel-syn-variable, #953800); }
.trel-richtext .trel-tok-add { color: var(--trel-syn-add, #116329); background: var(--trel-syn-add-bg, rgba(17, 99, 41, 0.08)); }
.trel-richtext .trel-tok-del { color: var(--trel-syn-del, #82071e); background: var(--trel-syn-del-bg, rgba(130, 7, 30, 0.08)); }
.trel-richtext .trel-tok-hunk { color: var(--trel-syn-hunk, #8250df); }
body.trel--dark .trel-richtext .trel-tok-keyword { color: var(--trel-syn-keyword, #ff7b72); }
body.trel--dark .trel-richtext .trel-tok-type { color: var(--trel-syn-type, #d2a8ff); }
body.trel--dark .trel-richtext .trel-tok-string { color: var(--trel-syn-string, #a5d6ff); }
body.trel--dark .trel-richtext .trel-tok-number { color: var(--trel-syn-number, #79c0ff); }
body.trel--dark .trel-richtext .trel-tok-comment { color: var(--trel-syn-comment, #8b949e); }
body.trel--dark .trel-richtext .trel-tok-operator { color: var(--trel-syn-operator, #8b949e); }
body.trel--dark .trel-richtext .trel-tok-punct { color: var(--trel-syn-punct, #8b949e); }
body.trel--dark .trel-richtext .trel-tok-function { color: var(--trel-syn-function, #d2a8ff); }
body.trel--dark .trel-richtext .trel-tok-property { color: var(--trel-syn-property, #ffa657); }
body.trel--dark .trel-richtext .trel-tok-tag { color: var(--trel-syn-tag, #7ee787); }
body.trel--dark .trel-richtext .trel-tok-attr { color: var(--trel-syn-attr, #79c0ff); }
body.trel--dark .trel-richtext .trel-tok-meta { color: var(--trel-syn-meta, #79c0ff); }
body.trel--dark .trel-richtext .trel-tok-variable { color: var(--trel-syn-variable, #ffa657); }
body.trel--dark .trel-richtext .trel-tok-add { color: var(--trel-syn-add, #7ee787); background: var(--trel-syn-add-bg, rgba(46, 160, 67, 0.15)); }
body.trel--dark .trel-richtext .trel-tok-del { color: var(--trel-syn-del, #ffa198); background: var(--trel-syn-del-bg, rgba(248, 81, 73, 0.15)); }
body.trel--dark .trel-richtext .trel-tok-hunk { color: var(--trel-syn-hunk, #d2a8ff); }
.trel-richtext .trel-chat-block { margin: 0 0 var(--space-sm); border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); overflow: hidden; }
.trel-richtext .trel-chat-block > .trel-chat-summary { display: flex; align-items: center; gap: var(--space-sm); padding: var(--space-sm) var(--space-md); background: var(--bg-canvas); color: var(--ink-primary); cursor: pointer; list-style: none; font-size: 12.5px; }
.trel-richtext .trel-chat-block > .trel-chat-summary::-webkit-details-marker { display: none; }
.trel-richtext .trel-chat-block > .trel-chat-summary::before { content: '+'; width: 12px; flex: none; font-family: var(--font-mono); font-size: 11px; color: var(--ink-muted); }
.trel-richtext .trel-chat-block[open] > .trel-chat-summary::before { content: '-'; }
.trel-richtext .trel-chat-block > .trel-chat-summary:hover { background: var(--bg-hover); }
.trel-richtext .trel-chat-block > .trel-chat-summary:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-richtext .trel-chat-kind { flex: none; font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--ink-muted); }
.trel-richtext .trel-chat-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; color: var(--ink-primary); }
.trel-richtext .trel-chat-id { flex: none; font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-richtext .trel-chat-status { margin-left: auto; flex: none; padding: var(--space-xxs) var(--space-xs); border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: 10px; letter-spacing: 0.04em; text-transform: uppercase; color: var(--ink-muted); }
.trel-richtext .trel-chat-status[data-status="running"] { border-color: var(--accent-dot); color: var(--accent-dot); }
.trel-richtext .trel-chat-status[data-status="error"] { border-color: var(--trel-chat-error, #b42318); color: var(--trel-chat-error, #b42318); }
body.trel--dark .trel-richtext .trel-chat-status[data-status="error"] { border-color: var(--trel-chat-error, #ff7b72); color: var(--trel-chat-error, #ff7b72); }
.trel-richtext .trel-chat-body { padding: var(--space-md) var(--space-lg); border-top: 1px solid var(--border-hairline); }
.trel-richtext .trel-chat-text { white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12.5px; line-height: 1.6; color: var(--ink-secondary); }
.trel-richtext .trel-chat-pre, .trel-richtext .trel-chat-patch { margin: 0; overflow-x: auto; font-family: var(--font-mono); font-size: 12px; line-height: 1.65; color: var(--ink-primary); white-space: pre; }
.trel-richtext .trel-chat-pre code, .trel-richtext .trel-chat-patch code { padding: 0; border-radius: 0; background: transparent; font-size: inherit; color: inherit; white-space: pre; }
.trel-richtext .trel-chat-patch .trel-code-line.is-meta { color: var(--trel-syn-meta, #0550ae); }
body.trel--dark .trel-richtext .trel-chat-patch .trel-code-line.is-meta { color: var(--trel-syn-meta, #79c0ff); }
.trel-richtext .trel-chat-patch .trel-code-line.is-hunk { color: var(--trel-syn-hunk, #8250df); }
body.trel--dark .trel-richtext .trel-chat-patch .trel-code-line.is-hunk { color: var(--trel-syn-hunk, #d2a8ff); }
.trel-richtext .trel-chat-patch .trel-code-line.is-add { color: var(--trel-syn-add, #116329); background: var(--trel-syn-add-bg, rgba(17, 99, 41, 0.08)); }
body.trel--dark .trel-richtext .trel-chat-patch .trel-code-line.is-add { color: var(--trel-syn-add, #7ee787); background: var(--trel-syn-add-bg, rgba(46, 160, 67, 0.15)); }
.trel-richtext .trel-chat-patch .trel-code-line.is-del { color: var(--trel-syn-del, #82071e); background: var(--trel-syn-del-bg, rgba(130, 7, 30, 0.08)); }
body.trel--dark .trel-richtext .trel-chat-patch .trel-code-line.is-del { color: var(--trel-syn-del, #ffa198); background: var(--trel-syn-del-bg, rgba(248, 81, 73, 0.15)); }
"#;

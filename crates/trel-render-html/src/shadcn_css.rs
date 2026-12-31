//! shadcn/ui baseline styles layered over the Geist-era preview stylesheet.
//!
//! Every color, radius, shadow and type face comes from theme CSS custom properties so the
//! baseline follows `trel-theme` light/dark tokens (and the default shadcn/ui Zinc theme)
//! without hardcoding per-role palette literals. Explicit `NodeStyle` output remains inline
//! and therefore still wins over these defaults when a node overrides them.

pub(crate) const SHADCN_CSS: &str = r#"
/* ---- shadcn/ui baseline ------------------------------------------------------------- */
:root {
  --shadcn-ring-width: 2px;
}

/* Buttons */
.btn {
  height: 36px;
  padding: 0 16px;
  gap: 8px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 14px;
  font-weight: 500;
  line-height: 1;
  letter-spacing: 0;
  box-shadow: none;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease),
    color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.btn--primary,
.btn[data-variant="default"] {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.btn--primary:hover,
.btn[data-variant="default"]:hover {
  background: var(--btn-hover);
  border-color: var(--btn-hover);
}
.btn--secondary,
.btn[data-variant="secondary"] {
  background: var(--surface-subtle);
  border-color: var(--border-default);
  color: var(--text-primary);
  box-shadow: none;
}
.btn--secondary:hover,
.btn[data-variant="secondary"]:hover {
  background: var(--surface-hover);
  border-color: var(--border-default);
}
.btn[data-variant="destructive"] {
  background: var(--status-danger-solid);
  border-color: var(--status-danger-solid);
  color: var(--status-danger-on-solid);
}
.btn[data-variant="destructive"]:hover {
  background: var(--status-danger-solid);
  border-color: var(--status-danger-solid);
  opacity: 0.9;
}
.btn[data-variant="outline"] {
  background: var(--bg-canvas);
  border-color: var(--border-default);
  color: var(--text-primary);
}
.btn[data-variant="outline"]:hover {
  background: var(--surface-hover);
  color: var(--text-primary);
}
.btn[data-variant="ghost"] {
  background: transparent;
  border-color: transparent;
  color: var(--text-primary);
}
.btn[data-variant="ghost"]:hover {
  background: var(--surface-hover);
}
.btn[data-variant="link"] {
  background: transparent;
  border-color: transparent;
  color: var(--text-link);
  text-decoration: underline;
  text-underline-offset: 4px;
}
.btn[data-variant="link"]:hover {
  background: transparent;
  color: var(--text-link);
  text-decoration: underline;
}
.btn--sm,
.btn[data-size="sm"] {
  height: 32px;
  padding: 0 12px;
  font-size: 13px;
  border-radius: var(--radius-md);
}
.btn[data-size="lg"] {
  height: 40px;
  padding: 0 24px;
}
.btn[data-size="icon"] {
  width: 36px;
  height: 36px;
  padding: 0;
}
.btn:focus-visible {
  outline: none;
  border-color: var(--border-focus);
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}
.btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
  pointer-events: none;
  box-shadow: none;
}

.icon-btn {
  width: 36px;
  height: 36px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-default);
  background: var(--bg-canvas);
  color: var(--text-primary);
  box-shadow: none;
}
.icon-btn:hover {
  background: var(--surface-hover);
  border-color: var(--border-default);
  color: var(--text-primary);
}
.icon-btn--primary {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.icon-btn--primary:hover {
  background: var(--btn-hover);
  border-color: var(--btn-hover);
  color: var(--btn-ink);
}
.icon-btn--ghost {
  background: transparent;
  border-color: transparent;
  box-shadow: none;
  color: var(--text-secondary);
}
.icon-btn--ghost:hover {
  background: var(--surface-hover);
  color: var(--text-primary);
}
.icon-btn:focus-visible {
  outline: none;
  border-color: var(--border-focus);
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}

/* Inputs, textarea, select */
.input,
.textarea,
.select {
  height: 36px;
  padding: 0 12px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 14px;
  color: var(--text-primary);
  box-shadow: var(--shadow-whisper);
}
.textarea {
  height: auto;
  min-height: 80px;
  padding: 8px 12px;
  line-height: 1.5;
}
.input::placeholder,
.textarea::placeholder {
  color: var(--text-muted);
}
.input:hover,
.textarea:hover,
.select:hover {
  border-color: var(--border-strong);
}
.input:focus,
.input:focus-visible,
.textarea:focus,
.textarea:focus-visible,
.select:focus-visible {
  outline: none;
  border-color: var(--border-focus);
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}
.input:disabled,
.textarea:disabled,
.select:disabled {
  background: var(--surface-subtle);
  color: var(--text-muted);
  cursor: not-allowed;
  opacity: 0.6;
}
.input.is-invalid,
.textarea.is-invalid,
.select.is-invalid {
  border-color: var(--status-danger-solid);
  box-shadow: 0 0 0 1px var(--status-danger-solid);
}
.field {
  gap: 6px;
}
.field-row {
  align-items: center;
  gap: 8px;
}
.field-label {
  font-family: var(--font-body);
  font-size: 14px;
  font-weight: 500;
  letter-spacing: 0;
  color: var(--text-primary);
}
.field-hint {
  font-family: var(--font-body);
  font-size: 12px;
  font-weight: 400;
  letter-spacing: 0;
  text-transform: none;
  color: var(--text-muted);
}
.req,
.err-mark {
  color: var(--status-danger-solid);
}
.field-error {
  font-size: 12px;
  font-weight: 400;
  color: var(--status-danger-fg);
}
.err-mark {
  background: var(--status-danger-solid);
}
.select-inline {
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  background: var(--bg-canvas);
  font-size: 14px;
}
.select-inline:focus-visible {
  outline: none;
  border-color: var(--border-focus);
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}

/* Checkbox / radio / switch */
.checkbox,
.radio {
  border-color: var(--border-strong);
  background: var(--bg-canvas);
}
.checkbox.is-checked,
.radio.is-checked {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.radio.is-checked .radio-dot {
  background: var(--btn-bg);
}
.checkbox:focus-visible,
.radio:focus-visible,
.switch:focus-visible {
  outline: none;
  border-color: var(--border-focus);
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}
.switch {
  background: var(--surface-subtle);
  border-color: var(--border-default);
}
.switch-knob {
  background: var(--bg-canvas);
  border-color: var(--border-default);
  box-shadow: var(--shadow-whisper);
}
.switch.is-on {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
}

/* Cards */
.card {
  padding: 24px;
  background: var(--surface-raised);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-xl);
  box-shadow: var(--shadow-whisper);
}
.card-title {
  margin: 0 0 16px;
  font-family: var(--font-body);
  font-size: 16px;
  font-weight: 600;
  letter-spacing: -0.01em;
  text-transform: none;
  color: var(--text-primary);
}
.card-body {
  gap: 16px;
}

/* Badge / tag / chip */
.badge,
.tag,
.trel-badge,
.trel-chip {
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0;
  text-transform: none;
}
.badge {
  height: 22px;
  padding: 0 8px;
  background: var(--surface-subtle);
  border: 1px solid var(--border-default);
  color: var(--text-primary);
}
.tag {
  height: 24px;
  padding: 0 8px;
  background: var(--surface-subtle);
  border: 1px solid var(--border-default);
  color: var(--text-primary);
}
.tag.is-selected {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.trel-badge {
  border-radius: var(--radius-md);
  background: var(--btn-bg);
  color: var(--btn-ink);
}
.trel-badge--muted {
  background: var(--surface-subtle);
  color: var(--text-secondary);
  border-color: var(--border-default);
}

/* Tabs */
.tabs {
  gap: 4px;
  border-bottom: 1px solid var(--border-default);
}
.tab {
  height: 36px;
  padding: 0 12px;
  margin-bottom: -1px;
  border-bottom: 2px solid transparent;
  border-radius: var(--radius-md) var(--radius-md) 0 0;
  font-family: var(--font-body);
  font-size: 14px;
  font-weight: 500;
  letter-spacing: 0;
  color: var(--text-secondary);
}
.tab:hover {
  color: var(--text-primary);
}
.tab.is-selected {
  color: var(--text-primary);
  border-bottom-color: var(--ink-primary);
}
.tab:focus-visible {
  outline: none;
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}

/* Table */
.table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-family: var(--font-body);
  font-size: 14px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  overflow: hidden;
}
.table th {
  padding: 8px 12px;
  background: transparent;
  border-bottom: 1px solid var(--border-default);
  font-family: var(--font-body);
  font-size: 13px;
  font-weight: 500;
  letter-spacing: 0;
  text-transform: none;
  color: var(--text-muted);
}
.table td {
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-default);
  color: var(--text-primary);
}
.table th + th,
.table td + td {
  border-left: 0;
}
.table tbody tr:last-child td {
  border-bottom: 0;
}
.row:hover td {
  background: var(--surface-hover);
}
.row.is-selected td {
  background: var(--surface-selected);
}
.cell-title {
  font-size: 14px;
  letter-spacing: 0;
  color: var(--text-primary);
}
.cell-mono {
  color: var(--text-secondary);
}

/* Dialogs, drawers, sheets, menus, popovers, toasts */
.dialog,
.drawer,
.sheet,
.confirm-dialog,
.toast,
.trel-menu,
.trel-popover {
  background: var(--surface-overlay);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
  color: var(--text-primary);
}
.dialog {
  padding: 24px;
  border-radius: var(--radius-lg);
}
.dialog-title,
.drawer-title,
.sheet-title,
.confirm-title,
.trel-popover-title {
  font-family: var(--font-body);
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
.dialog-title {
  margin: 8px 0 0;
  font-size: 18px;
  line-height: 1.4;
}
.dialog-body {
  margin: 16px 0;
  gap: 16px;
}
.dialog-foot {
  gap: 8px;
}
.dialog-scrim,
.drawer-scrim,
.sheet-scrim,
.confirm-scrim {
  background: var(--scrim);
}
.drawer-eyebrow,
.dialog-eyebrow {
  font-family: var(--font-body);
  font-size: 12px;
  letter-spacing: 0;
  text-transform: none;
  color: var(--text-muted);
}
.toast {
  padding: 12px 16px;
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 13px;
}
.trel-menu,
.trel-popover {
  border-radius: var(--radius-md);
  padding: 4px;
}
.trel-menu-item {
  border-radius: var(--radius-sm);
  font-size: 13px;
  padding: 6px 8px;
}
.trel-menu-item:hover {
  background: var(--surface-hover);
}
.empty-state {
  background: var(--surface-subtle);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-lg);
}
.separator {
  border-top-color: var(--border-default);
}
.separator--v {
  border-left-color: var(--border-default);
}
.trel-upload {
  background: var(--surface-subtle);
  border: 1px dashed var(--border-default);
  border-radius: var(--radius-lg);
}
.trel-page-btn,
.trel-cal-nav,
.trel-carousel-nav {
  border-color: var(--border-default);
  border-radius: var(--radius-md);
  background: var(--bg-canvas);
  color: var(--text-secondary);
}
.trel-page-btn.is-current,
.trel-cal-day.is-selected,
.trel-segment.is-selected {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.trel-page-btn:focus-visible,
.trel-cal-nav:focus-visible,
.trel-cal-day:focus-visible,
.trel-segment:focus-visible,
.trel-chip:focus-visible,
.trel-menu-item:focus-visible,
.trel-tree-item:focus-visible,
.trel-star:focus-visible,
.trel-upload[data-trel-action]:focus-visible {
  outline: none;
  box-shadow: 0 0 0 var(--shadcn-ring-width) var(--bg-canvas),
    0 0 0 calc(var(--shadcn-ring-width) * 2) var(--border-focus);
}
"#;

'use strict';

// Zero-dependency behavioral harness for the embedded interactive preview client.
// It extracts the IIFE from ../src/js.rs and runs it against a small DOM/fetch stub
// so queue coalescing, stale responses, upload routing, roving tabindex, Escape
// handling and the input helpers are exercised as real JavaScript instead of being
// checked by source substring assertions.

const assert = require('assert');
const fs = require('fs');
const path = require('path');
const vm = require('vm');

function extractClientSource() {
  const sourcePath = path.join(__dirname, '..', 'src', 'js.rs');
  const source = fs.readFileSync(sourcePath, 'utf8');
  const marker = 'pub(crate) const INTERACTIVE_JS: &str = r##"';
  const start = source.indexOf(marker);
  if (start < 0) throw new Error('could not find INTERACTIVE_JS raw string');
  const bodyStart = start + marker.length;
  const end = source.indexOf('"##;', bodyStart);
  if (end < 0) throw new Error('could not find end of INTERACTIVE_JS raw string');
  return source.slice(bodyStart, end);
}

// ---- Minimal DOM -----------------------------------------------------------------

const VOID_ELEMENTS = new Set([
  'area',
  'base',
  'br',
  'col',
  'embed',
  'hr',
  'img',
  'input',
  'link',
  'meta',
  'param',
  'source',
  'track',
  'wbr'
]);

function decodeEntities(text) {
  return String(text)
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&');
}

function splitTopLevel(value, delimiter) {
  const parts = [];
  let start = 0;
  let bracket = 0;
  let paren = 0;
  let quote = null;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i];
    if (quote) {
      if (ch === '\\') i += 1;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '[') {
      bracket += 1;
    } else if (ch === ']') {
      bracket = Math.max(0, bracket - 1);
    } else if (ch === '(') {
      paren += 1;
    } else if (ch === ')') {
      paren = Math.max(0, paren - 1);
    } else if (ch === delimiter && bracket === 0 && paren === 0) {
      parts.push(value.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(value.slice(start));
  return parts;
}

function tokenizeComplex(selector) {
  const tokens = [];
  let current = '';
  let bracket = 0;
  let paren = 0;
  let quote = null;
  const flush = () => {
    if (current) tokens.push(current);
    current = '';
  };
  for (let i = 0; i < selector.length; i += 1) {
    const ch = selector[i];
    if (quote) {
      current += ch;
      if (ch === '\\' && i + 1 < selector.length) {
        i += 1;
        current += selector[i];
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      current += ch;
    } else if (ch === '[') {
      bracket += 1;
      current += ch;
    } else if (ch === ']') {
      bracket = Math.max(0, bracket - 1);
      current += ch;
    } else if (ch === '(') {
      paren += 1;
      current += ch;
    } else if (ch === ')') {
      paren = Math.max(0, paren - 1);
      current += ch;
    } else if (/\s/.test(ch) && bracket === 0 && paren === 0) {
      flush();
    } else if (ch === '>' && bracket === 0 && paren === 0) {
      flush();
    } else {
      current += ch;
    }
  }
  flush();
  return tokens;
}

function readIdent(text, index) {
  let end = index;
  while (end < text.length && /[A-Za-z0-9_-]/.test(text[end])) end += 1;
  return { value: text.slice(index, end), end };
}

function parseCompound(text) {
  const parts = [];
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === '*') {
      parts.push({ type: 'tag', value: '*' });
      i += 1;
    } else if (ch === '.') {
      const ident = readIdent(text, i + 1);
      parts.push({ type: 'class', value: ident.value });
      i = ident.end;
    } else if (ch === '#') {
      const ident = readIdent(text, i + 1);
      parts.push({ type: 'id', value: ident.value });
      i = ident.end;
    } else if (ch === '[') {
      let j = i + 1;
      let quote = null;
      while (j < text.length) {
        const c = text[j];
        if (quote) {
          if (c === '\\') j += 1;
          else if (c === quote) quote = null;
        } else if (c === '"' || c === "'") {
          quote = c;
        } else if (c === ']') {
          break;
        }
        j += 1;
      }
      const expr = text.slice(i + 1, j).trim();
      const match = /^([^\s~|^$*!=]+)\s*(?:([~|^$*]?=)\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|([^\s]+)))?$/.exec(expr);
      if (!match) {
        parts.push({ type: 'never' });
      } else {
        const rawValue = match[3] !== undefined ? match[3] : match[4] !== undefined ? match[4] : match[5];
        parts.push({
          type: 'attr',
          name: match[1].toLowerCase(),
          op: match[2] || null,
          value: rawValue === undefined ? null : rawValue.replace(/\\(.)/g, '$1')
        });
      }
      i = j + 1;
    } else if (ch === ':') {
      const ident = readIdent(text, i + 1);
      const name = ident.value.toLowerCase();
      i = ident.end;
      if (text[i] === '(') {
        let depth = 1;
        let j = i + 1;
        let quote = null;
        while (j < text.length && depth > 0) {
          const c = text[j];
          if (quote) {
            if (c === '\\') j += 1;
            else if (c === quote) quote = null;
          } else if (c === '"' || c === "'") {
            quote = c;
          } else if (c === '(') {
            depth += 1;
          } else if (c === ')') {
            depth -= 1;
            if (depth === 0) break;
          }
          j += 1;
        }
        const inner = text.slice(i + 1, j).trim();
        i = j + 1;
        if (name === 'not') {
          parts.push({ type: 'not', inner: parseCompound(inner) });
        } else {
          parts.push({ type: 'never' });
        }
      } else {
        parts.push({ type: 'pseudo', name });
      }
    } else {
      const ident = readIdent(text, i);
      if (!ident.value) {
        parts.push({ type: 'never' });
        i += 1;
      } else {
        parts.push({ type: 'tag', value: ident.value.toLowerCase() });
        i = ident.end;
      }
    }
  }
  return parts;
}

const compoundCache = new Map();
const selectorCache = new Map();

function parseSelector(selector) {
  const text = String(selector || '').trim();
  if (selectorCache.has(text)) return selectorCache.get(text);
  const parsed = splitTopLevel(text, ',')
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => tokenizeComplex(part).map((compound) => {
      if (!compoundCache.has(compound)) compoundCache.set(compound, parseCompound(compound));
      return compoundCache.get(compound);
    }));
  selectorCache.set(text, parsed);
  return parsed;
}

function matchesCompound(el, parts) {
  if (!el || el.nodeType !== 1) return false;
  for (const part of parts) {
    if (part.type === 'tag') {
      if (part.value !== '*' && el.tagName.toLowerCase() !== part.value) return false;
    } else if (part.type === 'class') {
      if (!el.classList.contains(part.value)) return false;
    } else if (part.type === 'id') {
      if (el.id !== part.value) return false;
    } else if (part.type === 'attr') {
      if (!el.hasAttribute(part.name)) return false;
      if (part.op) {
        const actual = String(el.getAttribute(part.name));
        const expected = part.value;
        if (part.op === '=' && actual !== expected) return false;
        if (part.op === '*=' && actual.indexOf(expected) === -1) return false;
        if (part.op === '^=' && actual.indexOf(expected) !== 0) return false;
        if (part.op === '$=' && actual.slice(-expected.length) !== expected) return false;
        if (part.op === '~=' && actual.split(/\s+/).indexOf(expected) === -1) return false;
      }
    } else if (part.type === 'not') {
      if (matchesCompound(el, part.inner)) return false;
    } else if (part.type === 'pseudo') {
      if (part.name === 'disabled') {
        if (!el.disabled) return false;
      } else if (part.name === 'popover-open') {
        if (!el._popoverOpen) return false;
      } else {
        return false;
      }
    } else {
      return false;
    }
  }
  return true;
}

function matchesComplex(el, compounds) {
  if (!compounds.length) return false;
  if (!matchesCompound(el, compounds[compounds.length - 1])) return false;
  if (compounds.length === 1) return true;
  let parent = el.parentElement;
  while (parent) {
    if (matchesComplex(parent, compounds.slice(0, -1))) return true;
    parent = parent.parentElement;
  }
  return false;
}

function matchesSelector(el, selector) {
  if (!el || el.nodeType !== 1) return false;
  const groups = parseSelector(selector);
  for (const complex of groups) {
    if (!complex.length) continue;
    if (matchesComplex(el, complex)) return true;
  }
  return false;
}

class Event {
  constructor(type, init, target) {
    const options = init || {};
    this.type = type;
    this.bubbles = !!options.bubbles;
    this.cancelable = options.cancelable !== undefined ? !!options.cancelable : false;
    Object.assign(this, options);
    this.type = type;
    this.target = target || null;
    this.currentTarget = null;
    this.defaultPrevented = false;
    this._stopped = false;
  }
  preventDefault() {
    if (this.cancelable) this.defaultPrevented = true;
  }
  stopPropagation() {
    this._stopped = true;
  }
  stopImmediatePropagation() {
    this._stopped = true;
  }
}

class NodeBase {
  constructor(nodeType, ownerDocument) {
    this.nodeType = nodeType;
    this.ownerDocument = ownerDocument || null;
    this.parentNode = null;
    this.childNodes = [];
  }
  get parentElement() {
    return this.parentNode && this.parentNode.nodeType === 1 ? this.parentNode : null;
  }
  get children() {
    return this.childNodes.filter((node) => node.nodeType === 1);
  }
  get firstChild() {
    return this.childNodes[0] || null;
  }
  get lastChild() {
    return this.childNodes[this.childNodes.length - 1] || null;
  }
  get nextSibling() {
    if (!this.parentNode) return null;
    const list = this.parentNode.childNodes;
    const index = list.indexOf(this);
    return index >= 0 ? list[index + 1] || null : null;
  }
  get isConnected() {
    let node = this;
    while (node) {
      if (node.nodeType === 9) return true;
      node = node.parentNode;
    }
    return false;
  }
  appendChild(child) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.childNodes.push(child);
    return child;
  }
  insertBefore(child, reference) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    if (!reference) {
      this.childNodes.push(child);
      return child;
    }
    const index = this.childNodes.indexOf(reference);
    if (index < 0) this.childNodes.push(child);
    else this.childNodes.splice(index, 0, child);
    return child;
  }
  removeChild(child) {
    const index = this.childNodes.indexOf(child);
    if (index < 0) return child;
    this.childNodes.splice(index, 1);
    child.parentNode = null;
    return child;
  }
  remove() {
    if (this.parentNode) this.parentNode.removeChild(this);
  }
  replaceWith(replacement) {
    if (!this.parentNode) return;
    this.parentNode.insertBefore(replacement, this);
    this.parentNode.removeChild(this);
  }
  contains(other) {
    let node = other;
    while (node) {
      if (node === this) return true;
      node = node.parentNode;
    }
    return false;
  }
  addEventListener(type, listener) {
    if (!this._listeners) this._listeners = new Map();
    if (!this._listeners.has(type)) this._listeners.set(type, []);
    this._listeners.get(type).push(listener);
  }
  removeEventListener(type, listener) {
    if (!this._listeners) return;
    const list = this._listeners.get(type);
    if (!list) return;
    const index = list.indexOf(listener);
    if (index >= 0) list.splice(index, 1);
  }
  dispatchEvent(event) {
    if (!event.target) event.target = this;
    const path = [this];
    let node = this.parentNode;
    while (node) {
      path.push(node);
      node = node.parentNode;
    }
    for (const current of path) {
      if (!current._listeners) continue;
      const listeners = (current._listeners.get(event.type) || []).slice();
      event.currentTarget = current;
      for (const listener of listeners) {
        try {
          listener.call(current, event);
        } catch (error) {
          // Match browser event dispatch: report but keep propagating.
          // eslint-disable-next-line no-console
          console.error('event listener error', error);
          throw error;
        }
        if (event._stopped) break;
      }
      if (event._stopped) break;
      if (current.nodeType === 9) break;
      if (!event.bubbles) break;
    }
    event.currentTarget = null;
    return !event.defaultPrevented;
  }
  querySelectorAll(selector) {
    const out = [];
    const visit = (node) => {
      for (const child of node.childNodes) {
        if (child.nodeType === 1) {
          if (matchesSelector(child, selector)) out.push(child);
          visit(child);
        }
      }
    };
    visit(this);
    return out;
  }
  querySelector(selector) {
    const list = this.querySelectorAll(selector);
    return list.length ? list[0] : null;
  }
}

class TextNode extends NodeBase {
  constructor(data, ownerDocument) {
    super(3, ownerDocument);
    this._data = String(data || '');
  }
  get data() {
    return this._data;
  }
  set data(value) {
    this._data = String(value);
  }
  get nodeValue() {
    return this._data;
  }
  set nodeValue(value) {
    this._data = String(value);
  }
  get textContent() {
    return this._data;
  }
  set textContent(value) {
    this._data = String(value);
  }
  cloneNode() {
    return new TextNode(this._data, this.ownerDocument);
  }
  isEqualNode(other) {
    return !!other && other.nodeType === 3 && other._data === this._data;
  }
}

class Element extends NodeBase {
  constructor(tagName, ownerDocument) {
    super(1, ownerDocument);
    this.tagName = String(tagName).toUpperCase();
    this._attrs = new Map();
    this._listeners = new Map();
    this.style = {};
    this._value = undefined;
    this._checked = undefined;
    this._selectionStart = 0;
    this._selectionEnd = 0;
    this.selectionDirection = 'none';
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.offsetWidth = 0;
    this.offsetHeight = 0;
    this._popoverOpen = false;
    const self = this;
    this.classList = {
      _list() {
        const raw = self.getAttribute('class') || '';
        return raw.split(/\s+/).filter(Boolean);
      },
      _save(list) {
        self.setAttribute('class', list.join(' '));
      },
      contains(name) {
        return this._list().indexOf(name) !== -1;
      },
      add(...names) {
        const list = this._list();
        for (const name of names) if (name && list.indexOf(name) === -1) list.push(name);
        this._save(list);
      },
      remove(...names) {
        this._save(this._list().filter((name) => names.indexOf(name) === -1));
      },
      toggle(name, force) {
        const has = this.contains(name);
        const next = force === undefined ? !has : !!force;
        if (next && !has) this.add(name);
        if (!next && has) this.remove(name);
        return next;
      }
    };
  }
  get id() {
    return this.getAttribute('id') || '';
  }
  set id(value) {
    this.setAttribute('id', value);
  }
  get className() {
    return this.getAttribute('class') || '';
  }
  set className(value) {
    this.setAttribute('class', value);
  }
  get hidden() {
    return this.hasAttribute('hidden');
  }
  set hidden(value) {
    if (value) this.setAttribute('hidden', '');
    else this.removeAttribute('hidden');
  }
  get disabled() {
    return this.hasAttribute('disabled');
  }
  set disabled(value) {
    if (value) this.setAttribute('disabled', '');
    else this.removeAttribute('disabled');
  }
  get inert() {
    return this.hasAttribute('inert');
  }
  set inert(value) {
    if (value) this.setAttribute('inert', '');
    else this.removeAttribute('inert');
  }
  get open() {
    return this.hasAttribute('open');
  }
  set open(value) {
    if (value) this.setAttribute('open', '');
    else this.removeAttribute('open');
  }
  get value() {
    if (this._value !== undefined) return String(this._value);
    if (this.tagName === 'TEXTAREA') return this.textContent;
    if (this.tagName === 'SELECT') {
      const option = this.querySelector('option');
      return option ? option.getAttribute('value') || option.textContent : '';
    }
    return this.getAttribute('value') || '';
  }
  set value(next) {
    this._value = String(next === undefined || next === null ? '' : next);
  }
  get checked() {
    if (this._checked !== undefined) return !!this._checked;
    return this.hasAttribute('checked');
  }
  set checked(value) {
    this._checked = !!value;
  }
  get textContent() {
    return this.childNodes.map((child) => child.textContent || '').join('');
  }
  set textContent(value) {
    while (this.childNodes.length) this.removeChild(this.childNodes[0]);
    const text = String(value === undefined || value === null ? '' : value);
    if (text) this.appendChild(new TextNode(text, this.ownerDocument));
  }
  getAttributes() {
    return Array.from(this._attrs, ([name, value]) => ({ name, value }));
  }
  get attributes() {
    const list = this.getAttributes();
    for (let i = 0; i < list.length; i += 1) list[i] = list[i];
    return list;
  }
  setAttribute(name, value) {
    const key = String(name).toLowerCase();
    const text = String(value === undefined || value === null ? '' : value);
    this._attrs.set(key, text);
    if (key === 'value') {
      // Setting the attribute reflects into the property when it was not edited yet.
      if (this._value === undefined) this._value = undefined;
    }
  }
  removeAttribute(name) {
    this._attrs.delete(String(name).toLowerCase());
  }
  getAttribute(name) {
    const key = String(name).toLowerCase();
    return this._attrs.has(key) ? this._attrs.get(key) : null;
  }
  hasAttribute(name) {
    return this._attrs.has(String(name).toLowerCase());
  }
  toggleAttribute(name, force) {
    const has = this.hasAttribute(name);
    const next = force === undefined ? !has : !!force;
    if (next) this.setAttribute(name, '');
    else this.removeAttribute(name);
    return next;
  }
  matches(selector) {
    return matchesSelector(this, selector);
  }
  closest(selector) {
    let node = this;
    while (node && node.nodeType === 1) {
      if (matchesSelector(node, selector)) return node;
      node = node.parentElement;
    }
    return null;
  }
  querySelectorAll(selector) {
    const out = [];
    const visit = (node) => {
      for (const child of node.childNodes) {
        if (child.nodeType === 1) {
          if (matchesSelector(child, selector)) out.push(child);
          visit(child);
        }
      }
    };
    visit(this);
    return out;
  }
  querySelector(selector) {
    const list = this.querySelectorAll(selector);
    return list.length ? list[0] : null;
  }
  cloneNode(deep) {
    const doc = this.ownerDocument;
    const copy = new Element(this.tagName, doc);
    for (const [name, value] of this._attrs) copy.setAttribute(name, value);
    copy._value = this._value;
    copy._checked = this._checked;
    copy._popoverOpen = this._popoverOpen;
    if (deep) {
      for (const child of this.childNodes) {
        copy.appendChild(child.cloneNode(true));
      }
    }
    return copy;
  }
  isEqualNode(other) {
    if (!other || other.nodeType !== 1 || other.tagName !== this.tagName) return false;
    if (other._attrs.size !== this._attrs.size) return false;
    for (const [name, value] of this._attrs) {
      if (other.getAttribute(name) !== value) return false;
    }
    if (other.childNodes.length !== this.childNodes.length) return false;
    for (let i = 0; i < this.childNodes.length; i += 1) {
      if (!this.childNodes[i].isEqualNode(other.childNodes[i])) return false;
    }
    return true;
  }
  focus() {
    const doc = this.ownerDocument;
    if (!doc) return;
    if (doc.activeElement === this) return;
    doc.activeElement = this;
    this.dispatchEvent(new Event('focusin', { bubbles: true, cancelable: false }, this));
  }
  blur() {
    const doc = this.ownerDocument;
    if (!doc) return;
    if (doc.activeElement !== this) return;
    doc.activeElement = doc.body;
    this.dispatchEvent(new Event('focusout', { bubbles: true, cancelable: false }, this));
  }
  click() {
    if (this.disabled) return;
    const event = new Event('click', { bubbles: true, cancelable: true }, this);
    this.dispatchEvent(event);
  }
  setSelectionRange(start, end, direction) {
    this._selectionStart = start;
    this._selectionEnd = end;
    if (direction !== undefined) this.selectionDirection = direction;
  }
  get selectionStart() {
    return this._selectionStart;
  }
  set selectionStart(value) {
    this._selectionStart = value;
  }
  get selectionEnd() {
    return this._selectionEnd;
  }
  set selectionEnd(value) {
    this._selectionEnd = value;
  }
  scrollIntoView() {}
  getBoundingClientRect() {
    return { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 };
  }
  showPopover() {
    this._popoverOpen = true;
  }
  hidePopover() {
    this._popoverOpen = false;
  }
}

class Document extends NodeBase {
  constructor() {
    super(9, null);
    this.ownerDocument = this;
    this.documentElement = new Element('html', this);
    this.head = new Element('head', this);
    this.body = new Element('body', this);
    this.documentElement.appendChild(this.head);
    this.documentElement.appendChild(this.body);
    this.appendChild(this.documentElement);
    this.activeElement = this.body;
    this.title = '';
  }
  createElement(tag) {
    return new Element(tag, this);
  }
  createTextNode(text) {
    return new TextNode(text, this);
  }
  getElementById(id) {
    return this.querySelector('[id="' + String(id).replace(/["\\]/g, '\\$&') + '"]');
  }
  querySelectorAll(selector) {
    const out = [];
    const root = this.documentElement;
    if (root && matchesSelector(root, selector)) out.push(root);
    const visit = (node) => {
      for (const child of node.childNodes) {
        if (child.nodeType === 1) {
          if (matchesSelector(child, selector)) out.push(child);
          visit(child);
        }
      }
    };
    if (root) visit(root);
    return out;
  }
  querySelector(selector) {
    const list = this.querySelectorAll(selector);
    return list.length ? list[0] : null;
  }
}

function parseAttributes(raw) {
  const attrs = [];
  const pattern = /([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g;
  let match;
  while ((match = pattern.exec(raw))) {
    const name = match[1];
    if (!name || name === '/') continue;
    const value = match[2] !== undefined ? match[2] : match[3] !== undefined ? match[3] : match[4] !== undefined ? match[4] : '';
    attrs.push([name.toLowerCase(), decodeEntities(value)]);
  }
  return attrs;
}

function parseHTMLDocument(html) {
  const doc = new Document();
  const source = String(html || '');
  let stack = [doc.documentElement, doc.body];
  let current = doc.body;
  let index = 0;
  const appendText = (text) => {
    if (!text) return;
    const decoded = decodeEntities(text);
    if (current === doc.documentElement || current === doc.head) {
      // Keep only useful text in head (title); whitespace between head/body is ignored.
      if (current === doc.head && decoded.trim()) current.appendChild(new TextNode(decoded, doc));
      return;
    }
    const preserveWhitespace = current.tagName === 'TEXTAREA' || current.tagName === 'BUTTON' ||
      current.tagName === 'OPTION' || current.tagName === 'PRE' || current.tagName === 'CODE';
    if (decoded.trim() || preserveWhitespace) {
      current.appendChild(new TextNode(decoded, doc));
    }
  };
  while (index < source.length) {
    const lt = source.indexOf('<', index);
    if (lt < 0) {
      appendText(source.slice(index));
      break;
    }
    if (lt > index) appendText(source.slice(index, lt));
    if (source.startsWith('<!--', lt)) {
      const end = source.indexOf('-->', lt + 4);
      index = end < 0 ? source.length : end + 3;
      continue;
    }
    const gt = source.indexOf('>', lt + 1);
    if (gt < 0) break;
    let inner = source.slice(lt + 1, gt);
    index = gt + 1;
    if (!inner || inner[0] === '!' || inner[0] === '?') continue;
    const closing = inner[0] === '/';
    if (closing) {
      const name = inner.slice(1).trim().toLowerCase();
      if (name === 'html') {
        stack = [];
        current = doc.documentElement;
      } else if (name === 'head') {
        stack = [doc.documentElement];
        current = doc.documentElement;
      } else if (name === 'body') {
        stack = [doc.documentElement];
        current = doc.documentElement;
      } else {
        const stackIndex = stack.map((el) => el.tagName.toLowerCase()).lastIndexOf(name);
        if (stackIndex >= 0) {
          stack = stack.slice(0, stackIndex);
          current = stack.length ? stack[stack.length - 1] : doc.documentElement;
        }
      }
      continue;
    }
    const selfClosing = /\/\s*$/.test(inner);
    if (selfClosing) inner = inner.replace(/\/\s*$/, '');
    const nameMatch = /^([A-Za-z][A-Za-z0-9:-]*)/.exec(inner);
    if (!nameMatch) continue;
    const tag = nameMatch[1].toLowerCase();
    const attrText = inner.slice(nameMatch[0].length);
    const attrs = parseAttributes(attrText);
    if (tag === 'html') {
      for (const [name, value] of attrs) doc.documentElement.setAttribute(name, value);
      stack = [doc.documentElement];
      current = doc.documentElement;
      continue;
    }
    if (tag === 'head') {
      for (const [name, value] of attrs) doc.head.setAttribute(name, value);
      stack = [doc.documentElement, doc.head];
      current = doc.head;
      continue;
    }
    if (tag === 'body') {
      for (const [name, value] of attrs) doc.body.setAttribute(name, value);
      stack = [doc.documentElement, doc.body];
      current = doc.body;
      continue;
    }
    if (tag === 'script' || tag === 'style') {
      const closePattern = new RegExp('</' + tag + '\\s*>', 'i');
      const rest = source.slice(index);
      const match = closePattern.exec(rest);
      index = match ? index + match.index + match[0].length : source.length;
      continue;
    }
    const element = doc.createElement(tag);
    for (const [name, value] of attrs) element.setAttribute(name, value);
    if (current === doc.documentElement) {
      // Stray content outside head/body belongs to body.
      doc.body.appendChild(element);
    } else {
      current.appendChild(element);
    }
    if (tag === 'title') {
      const close = source.toLowerCase().indexOf('</title>', index);
      if (close >= 0) {
        doc.title = decodeEntities(source.slice(index, close));
        index = close + 8;
      }
      continue;
    }
    if (!VOID_ELEMENTS.has(tag) && !selfClosing) {
      stack.push(element);
      current = element;
    }
  }
  const textareas = doc.querySelectorAll('textarea');
  for (const textarea of textareas) textarea._value = textarea.textContent;
  return doc;
}

class DOMParser {
  parseFromString(html) {
    return parseHTMLDocument(html);
  }
}

// ---- Harness environment ---------------------------------------------------------

function jsonResponse(data, status) {
  const code = status === undefined ? 200 : status;
  return {
    status: code,
    ok: code >= 200 && code < 300,
    statusText: code === 200 ? 'OK' : 'Error',
    text: async () => JSON.stringify(data)
  };
}

function htmlResponse(html, status) {
  return jsonResponse({ ok: true, html }, status);
}

function createClient(html, options) {
  const opts = options || {};
  const document = parseHTMLDocument(html);
  const requests = [];
  let fetchImpl = opts.fetch || null;
  const timers = new Map();
  let timerId = 1;
  const window = {
    document,
    navigator: opts.navigator || {},
    innerWidth: 1024,
    innerHeight: 768,
    scrollX: 0,
    scrollY: 0,
    scrollTo(x, y) {
      this.scrollX = x;
      this.scrollY = y;
    },
    setTimeout(callback) {
      const id = timerId;
      timerId += 1;
      timers.set(id, callback);
      return id;
    },
    clearTimeout(id) {
      timers.delete(id);
    },
    getComputedStyle(el) {
      return {
        display: el && el.style && el.style.display ? el.style.display : '',
        visibility: el && el.style && el.style.visibility ? el.style.visibility : ''
      };
    },
    CSS: {
      escape(value) {
        return String(value).replace(/["\\]/g, '\\$&');
      }
    }
  };
  document.defaultView = window;
  const fetch = (url, init) => {
    const request = {
      url,
      method: (init && init.method) || 'GET',
      headers: (init && init.headers) || {},
      body: init && init.body ? JSON.parse(init.body) : null,
      init
    };
    requests.push(request);
    if (!fetchImpl) {
      return Promise.reject(new Error('unexpected fetch in harness test: ' + JSON.stringify(request)));
    }
    return Promise.resolve().then(() => fetchImpl(request, requests.length - 1));
  };
  const sandbox = {
    window,
    document,
    navigator: window.navigator,
    DOMParser,
    Event,
    fetch,
    console,
    setTimeout: window.setTimeout,
    clearTimeout: window.clearTimeout
  };
  vm.createContext(sandbox);
  vm.runInContext(extractClientSource(), sandbox, { filename: 'interactive_client.js' });
  return {
    document,
    window,
    requests,
    setFetch(handler) {
      fetchImpl = handler;
    },
    timers
  };
}

function fire(element, type, init) {
  const event = new Event(type, Object.assign({ bubbles: true, cancelable: true }, init || {}), element);
  element.dispatchEvent(event);
  return event;
}

function setValueAndFire(element, value, events) {
  element.value = value;
  const names = events || ['input', 'change'];
  const dispatched = [];
  for (const name of names) dispatched.push(fire(element, name));
  return dispatched;
}

async function settle() {
  for (let i = 0; i < 3; i += 1) {
    await new Promise((resolve) => setImmediate(resolve));
  }
}

function controlledFetch() {
  const pending = [];
  const fetch = (request) => new Promise((resolve, reject) => {
    pending.push({
      request,
      respond(data, status) {
        resolve(jsonResponse(data, status));
      },
      respondHtml(html, status) {
        resolve(htmlResponse(html, status));
      },
      fail(error) {
        reject(error || new Error('network down'));
      }
    });
  });
  return { fetch, pending };
}

// ---- Scenarios -------------------------------------------------------------------

const tests = [];
function test(name, fn) {
  tests.push({ name, fn });
}

test('queue coalesces latest same-key arg while preserving other key order', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field-x" data-trel-action="set-text" value="init">' +
    '<input class="input" data-node="field-y" data-trel-action="set-text" value="init">' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const x = env.document.querySelector('[data-node="field-x"]');
  const y = env.document.querySelector('[data-node="field-y"]');

  setValueAndFire(x, 'A', ['change']);
  await settle();
  assert.strictEqual(controlled.pending.length, 1, 'A should start immediately');
  assert.strictEqual(env.requests[0].body.arg, 'A');

  setValueAndFire(x, 'B', ['change']);
  setValueAndFire(y, 'Y1', ['change']);
  setValueAndFire(x, 'C', ['change']);
  setValueAndFire(y, 'Y2', ['change']);
  await settle();
  assert.strictEqual(env.requests.length, 1, 'queued requests wait for A');

  controlled.pending[0].respondHtml(html);
  await settle();
  assert.strictEqual(env.requests.length, 2, 'next queued task starts after A');
  assert.deepStrictEqual(
    env.requests.slice(1).map((req) => [req.body.node, req.body.action, req.body.arg]),
    [['field-x', 'set-text', 'C']],
    'same-key queued edits coalesce to the latest value; Y should still be queued'
  );
  // Wait: y changes coalesced as well and queue order is C then Y2.
  assert.strictEqual(controlled.pending.length, 2);
  controlled.pending[1].respondHtml(html);
  await settle();
  assert.deepStrictEqual(
    env.requests.slice(1).map((req) => [req.body.node, req.body.action, req.body.arg]),
    [
      ['field-x', 'set-text', 'C'],
      ['field-y', 'set-text', 'Y2']
    ]
  );
  controlled.pending[2].respondHtml(html);
  await settle();
});

test('queue continues after a failed request and preserves pending edits', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field" data-trel-action="set-text" value="init">' +
    '<button class="btn" type="button" data-node="save" data-trel-action="click">Save</button>' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const input = env.document.querySelector('[data-node="field"]');
  const save = env.document.querySelector('[data-node="save"]');

  setValueAndFire(input, 'draft', ['change']);
  await settle();
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  controlled.pending[0].fail(new Error('offline'));
  await settle();

  setValueAndFire(input, 'draft-2', ['input']);
  fire(save, 'click');
  await settle();
  assert.strictEqual(env.requests.length, 2, 'queued action still runs after failure');
  assert.strictEqual(env.requests[1].body.node, 'save');
  assert.strictEqual(env.requests[1].body.action, 'click');
  assert.strictEqual(input.value, 'draft-2', 'new local edit survives failed request');
  assert.ok(env.document.querySelector('.live-error'), 'failure is surfaced in live region');
});

test('explicit clear control supersedes dirty input and applies the server value', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<div class="field"><div class="field-row"><label class="field-label" for="title">Title</label></div>' +
    '<div class="trel-input-wrap trel-input-wrap--clear">' +
    '<input class="input" id="title" type="text" value="old" data-node="title" data-trel-action="set-text">' +
    '<button class="trel-input-clear" type="button" data-node="title" data-trel-action="set-text" data-trel-arg="" aria-label="Clear Title">x</button>' +
    '</div></div></body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const input = env.document.querySelector('input[data-node="title"]');
  const clear = env.document.querySelector('.trel-input-clear');
  input.value = 'draft';
  fire(input, 'input');
  fire(clear, 'click');
  await settle();
  assert.strictEqual(env.requests.length, 1);
  assert.deepStrictEqual(env.requests[0].body, { node: 'title', action: 'set-text', arg: '' });
  controlled.pending[0].respondHtml(
    '<!DOCTYPE html><html><body><div class="field"><div class="field-row"><label class="field-label" for="title">Title</label></div>' +
      '<div class="trel-input-wrap trel-input-wrap--clear">' +
      '<input class="input" id="title" type="text" value="" data-node="title" data-trel-action="set-text">' +
      '<button class="trel-input-clear" type="button" data-node="title" data-trel-action="set-text" data-trel-arg="" aria-label="Clear Title">x</button>' +
      '</div></div></body></html>'
  );
  await settle();
  const liveInput = env.document.querySelector('input[data-node="title"]');
  assert.strictEqual(liveInput.value, '', 'explicit clear removes local dirty text');
});

test('stale response cannot roll back newer text or slider input; latest response normalizes', async () => {
  const initial = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field" data-trel-action="set-text" value="init">' +
    '<input type="range" class="input trel-number" data-node="slider" data-trel-action="set-value" value="10" data-suffix="%">' +
    '<span data-slider-out="slider">10%</span>' +
    '</body></html>';
  const normalized = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field" data-trel-action="set-text" value="B-normalized">' +
    '<input type="range" class="input trel-number" data-node="slider" data-trel-action="set-value" value="10" data-suffix="%">' +
    '<span data-slider-out="slider">10%</span>' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(initial, { fetch: controlled.fetch });
  const field = env.document.querySelector('[data-node="field"]');
  const slider = env.document.querySelector('[data-node="slider"]');
  const out = env.document.querySelector('[data-slider-out="slider"]');

  // A request is in flight for the text field.
  setValueAndFire(field, 'A', ['change']);
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  assert.strictEqual(env.requests[0].body.arg, 'A');

  // User types and commits B before A's response arrives.
  fire(field, 'input');
  field.value = 'B';
  fire(field, 'input');
  fire(field, 'change');
  await settle();
  assert.strictEqual(env.requests.length, 1);

  // Old response A (server echoes A, slider 10) arrives: local B must survive.
  controlled.pending[0].respondHtml(
    '<!DOCTYPE html><html><body>' +
      '<input class="input" data-node="field" data-trel-action="set-text" value="A">' +
      '<input type="range" class="input trel-number" data-node="slider" data-trel-action="set-value" value="10" data-suffix="%">' +
      '<span data-slider-out="slider">10%</span>' +
      '</body></html>'
  );
  await settle();
  assert.strictEqual(field.value, 'B', 'stale response must not roll back newer local input');
  assert.strictEqual(env.requests.length, 2, 'queued B request should start');
  assert.strictEqual(env.requests[1].body.arg, 'B');

  // Edit the slider while B is in flight; B's response still echoes slider=10.
  slider.value = '20';
  fire(slider, 'input');
  assert.strictEqual(out.textContent, '20%');
  fire(slider, 'change');
  await settle();
  assert.strictEqual(env.requests.length, 2, 'slider 20 waits behind in-flight B');

  // B response is the latest response for field (accept server normalization) but
  // a stale response for the locally edited slider (must preserve 20).
  controlled.pending[1].respondHtml(normalized);
  await settle();
  assert.strictEqual(field.value, 'B-normalized', 'latest response accepts server-normalized value');
  assert.strictEqual(slider.value, '20', 'stale slider response must not overwrite newer local input');
  assert.strictEqual(out.textContent, '20%');
  assert.strictEqual(env.requests.length, 3, 'slider 20 request starts after B');

  // Now the slider request (20) is in flight; drag to 30 and commit.
  assert.strictEqual(env.requests[2].body.node, 'slider');
  assert.strictEqual(env.requests[2].body.arg, '20');
  slider.value = '30';
  fire(slider, 'input');
  fire(slider, 'change');
  await settle();
  assert.strictEqual(out.textContent, '30%');
  // Stale response for slider=20 arrives with server value 20.
  controlled.pending[2].respondHtml(
    '<!DOCTYPE html><html><body>' +
      '<input class="input" data-node="field" value="B-normalized">' +
      '<input type="range" class="input trel-number" data-node="slider" data-trel-action="set-value" value="20" data-suffix="%">' +
      '<span data-slider-out="slider">20%</span>' +
      '</body></html>'
  );
  await settle();
  assert.strictEqual(slider.value, '30', 'stale slider response must not roll back drag to 30');
  assert.strictEqual(env.requests.length, 4);
  assert.strictEqual(env.requests[3].body.arg, '30');
  // Latest slider response applies and is accepted.
  controlled.pending[3].respondHtml(
    '<!DOCTYPE html><html><body>' +
      '<input class="input" data-node="field" data-trel-action="set-text" value="B-normalized">' +
      '<input type="range" class="input trel-number" data-node="slider" data-trel-action="set-value" value="30" data-suffix="%">' +
      '<span data-slider-out="slider">30%</span>' +
      '</body></html>'
  );
  await settle();
  assert.strictEqual(slider.value, '30');
  assert.strictEqual(field.value, 'B-normalized');
});

test('failed request after newer input keeps the newer pending value and next request applies', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<textarea class="textarea" data-node="notes" data-trel-action="set-text">initial</textarea>' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const notes = env.document.querySelector('[data-node="notes"]');
  notes.value = 'A';
  fire(notes, 'input');
  fire(notes, 'change');
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  notes.value = 'B';
  fire(notes, 'input');
  fire(notes, 'change');
  await settle();
  controlled.pending[0].fail(new Error('timeout-ish network failure'));
  await settle();
  assert.strictEqual(notes.value, 'B', 'newer edit kept after older request failure');
  assert.strictEqual(env.requests.length, 2);
  assert.strictEqual(env.requests[1].body.arg, 'B');
  controlled.pending[1].respondHtml(
    '<!DOCTYPE html><html><body><textarea class="textarea" data-node="notes" data-trel-action="set-text">B-normalized</textarea></body></html>'
  );
  await settle();
  assert.strictEqual(notes.value, 'B-normalized');
});

function uploadFixture(withUploadAction) {
  const uploadAction = withUploadAction ? ' data-trel-action="drag" tabindex="0"' : '';
  const fileInput = withUploadAction
    ? '<input class="trel-upload-input" type="file" multiple data-trel-upload-input aria-hidden="true" tabindex="-1">'
    : '';
  return '<!DOCTYPE html><html><body>' +
    '<div class="trel-upload" role="group" data-node="upload" data-trel-upload' + uploadAction + '>' +
    '<span class="trel-upload-icon" aria-hidden="true"></span>' +
    '<span class="trel-upload-title">Drop files here</span>' +
    '<span class="trel-upload-desc">CSV, JSON or PNG up to 10 MB</span>' +
    fileInput +
    '<div class="trel-upload-actions"><button class="btn btn--secondary" type="button" data-node="upload-btn" data-trel-action="click"><span>Browse files</span></button></div>' +
    '</div>' +
    '</body></html>';
}

test('upload child button activates itself instead of opening the upload picker', async () => {
  const env = createClient(uploadFixture(true), {
    fetch: () => jsonResponse({ ok: true })
  });
  const upload = env.document.querySelector('[data-node="upload"]');
  const button = env.document.querySelector('[data-node="upload-btn"]');
  const fileInput = env.document.querySelector('[data-trel-upload-input]');
  let pickerClicks = 0;
  fileInput.addEventListener('click', (event) => {
    pickerClicks += 1;
    event.preventDefault();
  });

  button.click();
  await settle();
  assert.strictEqual(pickerClicks, 0, 'child button must not open the upload picker');
  assert.strictEqual(env.requests.length, 1);
  assert.deepStrictEqual(env.requests[0].body, { node: 'upload-btn', action: 'click' });

  // Clicking the non-interactive upload surface still opens the file picker.
  upload.click();
  await settle();
  assert.strictEqual(pickerClicks, 1, 'clicking upload background opens picker');
  assert.strictEqual(env.requests.length, 1, 'opening picker sends no action');

  // Drop still submits the upload action with a file summary.
  const drop = new Event('drop', { bubbles: true, cancelable: true }, upload);
  drop.dataTransfer = { files: [{ name: 'tasks.csv' }] };
  upload.dispatchEvent(drop);
  await settle();
  assert.strictEqual(env.requests.length, 2);
  assert.deepStrictEqual(env.requests[1].body, { node: 'upload', action: 'drag', arg: 'tasks.csv' });
  assert.strictEqual(upload.querySelector('.trel-upload-selected').textContent, 'tasks.csv');
});

test('gallery-style upload with Browse files child button dispatches its click', async () => {
  // Matches the gallery Upload node (no action on Upload itself, Click child button).
  const env = createClient(uploadFixture(false), {
    fetch: () => jsonResponse({ ok: true })
  });
  const upload = env.document.querySelector('[data-node="upload"]');
  const button = env.document.querySelector('[data-node="upload-btn"]');
  assert.ok(upload);
  assert.strictEqual(upload.getAttribute('data-trel-action'), null);
  button.click();
  await settle();
  assert.strictEqual(env.requests.length, 1);
  assert.deepStrictEqual(env.requests[0].body, { node: 'upload-btn', action: 'click' });
});

test('coalesced queued edits move to the tail in latest-edit order', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field-x" data-trel-action="set-text" value="init">' +
    '<input class="input" data-node="field-y" data-trel-action="set-text" value="init">' +
    '<input class="input" data-node="field-z" data-trel-action="set-text" value="init">' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const x = env.document.querySelector('[data-node="field-x"]');
  const y = env.document.querySelector('[data-node="field-y"]');
  const z = env.document.querySelector('[data-node="field-z"]');

  // A is in flight; B(x) is queued, then Y(y), then C(x) must move behind Y.
  setValueAndFire(x, 'A', ['change']);
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  setValueAndFire(x, 'B', ['change']);
  setValueAndFire(y, 'Y1', ['change']);
  setValueAndFire(x, 'C', ['change']);
  await settle();
  assert.strictEqual(env.requests.length, 1, 'queued edits wait behind in-flight A');
  controlled.pending[0].respondHtml(html);
  await settle();
  assert.strictEqual(env.requests.length, 2);
  assert.deepStrictEqual(env.requests[1].body, { node: 'field-y', action: 'set-text', arg: 'Y1' });
  controlled.pending[1].respondHtml(html);
  await settle();
  assert.deepStrictEqual(env.requests[2].body, { node: 'field-x', action: 'set-text', arg: 'C' });
  controlled.pending[2].respondHtml(html);
  await settle();

  // Multi-key interleaving: each latest edit moves to the tail independently.
  setValueAndFire(x, 'A2', ['change']);
  await settle();
  assert.strictEqual(env.requests.length, 4);
  setValueAndFire(x, 'B2', ['change']);
  setValueAndFire(z, 'Z1', ['change']);
  setValueAndFire(y, 'Y2', ['change']);
  setValueAndFire(x, 'C2', ['change']);
  setValueAndFire(y, 'Y3', ['change']);
  setValueAndFire(z, 'Z2', ['change']);
  await settle();
  assert.strictEqual(env.requests.length, 4, 'interleaved edits coalesce while A2 is in flight');
  controlled.pending[3].respondHtml(html);
  await settle();
  assert.deepStrictEqual(env.requests[4].body, { node: 'field-x', action: 'set-text', arg: 'C2' });
  controlled.pending[4].respondHtml(html);
  await settle();
  assert.deepStrictEqual(env.requests[5].body, { node: 'field-y', action: 'set-text', arg: 'Y3' });
  controlled.pending[5].respondHtml(html);
  await settle();
  assert.deepStrictEqual(env.requests[6].body, { node: 'field-z', action: 'set-text', arg: 'Z2' });
  controlled.pending[6].respondHtml(html);
  await settle();
  assert.deepStrictEqual(
    env.requests.slice(4).map((request) => [request.body.node, request.body.arg]),
    [['field-x', 'C2'], ['field-y', 'Y3'], ['field-z', 'Z2']],
    'multi-key queue follows last edit time order'
  );
});

test('rating fractional value keeps the last active star tabbable and aligned', async () => {
  const stars = ['1', '2', '3', '4', '5'].map((value, index) => {
    const active = index < 2; // value=2.5 activates stars 1-2
    const tabindex = value === '2' ? '0' : '-1';
    return '<button class="trel-star' + (active ? ' is-active' : '') + '" type="button" data-node="rating" data-trel-action="set-value" data-trel-arg="' +
      value + '" aria-label="' + value + ' of 5" tabindex="' + tabindex + '"></button>';
  }).join('');
  const html = '<!DOCTYPE html><html><body><div class="trel-rating" role="group" data-node="rating">' + stars + '</div></body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const items = env.document.querySelectorAll('.trel-rating .trel-star');
  const active = items.filter((item) => item.classList.contains('is-active'));
  const tabbable = items.filter((item) => item.getAttribute('tabindex') === '0');
  assert.deepStrictEqual(active.map((item) => item.getAttribute('data-trel-arg')), ['1', '2']);
  assert.strictEqual(tabbable.length, 1);
  assert.strictEqual(tabbable[0].getAttribute('data-trel-arg'), '2', 'tab stop matches last active star for 2.5');
  assert.ok(active[active.length - 1] === tabbable[0], 'roving tabindex aligns with the last active star');
  // Arrow navigation starts from the tab stop and requests the next star value.
  fire(tabbable[0], 'keydown', { key: 'ArrowRight' });
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  assert.strictEqual(env.requests[0].body.arg, '3');
  controlled.pending[0].respondHtml(html);
  await settle();
});

test('disabled and undeclared-action uploads never open pickers, submit or mutate DOM', async () => {
  function uploadHtml(disabled, actionDeclared) {
    const state = disabled ? ' is-disabled" aria-disabled="true' : '';
    const action = actionDeclared ? ' data-trel-action="drag" tabindex="0"' : '';
    return '<!DOCTYPE html><html><body>' +
      '<div class="trel-upload' + state + '" role="group" data-node="upload" data-trel-upload' + action + '>' +
      '<span class="trel-upload-title">Drop files here</span>' +
      '<input class="trel-upload-input" type="file" multiple data-trel-upload-input aria-hidden="true" tabindex="-1">' +
      '</div></body></html>';
  }
  for (const variant of [
    { label: 'disabled upload', disabled: true, actionDeclared: true },
    { label: 'undeclared upload', disabled: false, actionDeclared: false }
  ]) {
    const env = createClient(uploadHtml(variant.disabled, variant.actionDeclared), {
      fetch: () => jsonResponse({ ok: true })
    });
    const upload = env.document.querySelector('[data-node="upload"]');
    const fileInput = env.document.querySelector('[data-trel-upload-input]');
    let pickerClicks = 0;
    fileInput.addEventListener('click', (event) => {
      pickerClicks += 1;
      event.preventDefault();
    });
    upload.click();
    fire(upload, 'keydown', { key: 'Enter' });
    const dragover = fire(upload, 'dragover', { dataTransfer: {} });
    const drop = fire(upload, 'drop', { dataTransfer: { files: [{ name: 'secret.csv' }] } });
    fileInput.files = [{ name: 'secret.csv' }];
    fileInput.value = 'secret.csv';
    fire(fileInput, 'change');
    await settle();
    assert.strictEqual(pickerClicks, 0, variant.label + ' must not open the picker');
    assert.strictEqual(env.requests.length, 0, variant.label + ' must not send requests');
    assert.strictEqual(dragover.defaultPrevented, false, variant.label + ' must not accept dragover');
    assert.strictEqual(drop.defaultPrevented, false, variant.label + ' must not accept drop');
    assert.strictEqual(upload.classList.contains('is-dragover'), false);
    assert.strictEqual(upload.querySelector('.trel-upload-selected'), null, variant.label + ' must not rewrite local upload state');
    assert.strictEqual(fileInput.value, 'secret.csv', variant.label + ' must not rewrite the input value');
  }
});

test('disabled and undeclared-action tag inputs never request or mutate the tag DOM', async () => {
  const cases = [
    {
      label: 'disabled tag input',
      html: '<!DOCTYPE html><html><body>' +
        '<div class="trel-tag-input" data-trel-tag-input data-tags="alpha, beta" aria-disabled="true">' +
        '<span class="trel-tag-item" data-tag="alpha"><span class="trel-tag-label">alpha</span>' +
        '<button class="trel-tag-remove" type="button" data-node="tag" data-trel-action="set-text" data-trel-arg="beta" aria-label="Remove alpha">x</button></span>' +
        '<span class="trel-tag-item" data-tag="beta"><span class="trel-tag-label">beta</span></span>' +
        '<input class="input trel-tag-field" type="text" data-node="tag" data-trel-action="set-text" disabled>' +
        '</div></body></html>'
    },
    {
      label: 'undeclared tag input action',
      html: '<!DOCTYPE html><html><body>' +
        '<div class="trel-tag-input" data-trel-tag-input data-tags="alpha, beta">' +
        '<span class="trel-tag-item" data-tag="alpha"><span class="trel-tag-label">alpha</span>' +
        '<button class="trel-tag-remove" type="button" data-node="tag" data-trel-action="set-text" data-trel-arg="beta" aria-label="Remove alpha">x</button></span>' +
        '<span class="trel-tag-item" data-tag="beta"><span class="trel-tag-label">beta</span></span>' +
        '<input class="input trel-tag-field" type="text" data-node="tag">' +
        '</div></body></html>'
    }
  ];
  for (const item of cases) {
    const env = createClient(item.html, { fetch: () => jsonResponse({ ok: true }) });
    const container = env.document.querySelector('[data-trel-tag-input]');
    const field = env.document.querySelector('.trel-tag-field');
    const remove = env.document.querySelector('.trel-tag-remove');
    assert.ok(container && field && remove);
    fire(remove, 'click');
    field.value = 'gamma';
    fire(field, 'keydown', { key: 'Enter' });
    fire(field, 'keydown', { key: 'Backspace' });
    await settle();
    assert.strictEqual(env.requests.length, 0, item.label + ' must not send set-text');
    assert.strictEqual(container.getAttribute('data-tags'), 'alpha, beta', item.label + ' must keep data-tags');
    assert.deepStrictEqual(
      Array.from(container.querySelectorAll('.trel-tag-item')).map((el) => el.getAttribute('data-tag')),
      ['alpha', 'beta'],
      item.label + ' must not rewrite tags'
    );
    assert.strictEqual(field.value, 'gamma', item.label + ' must not clear the typed value');
  }
});

test('disabled and undeclared-action controls do not request or locally mutate state', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<button class="btn" type="button" data-node="disabled-button" data-trel-action="click" disabled>Disabled</button>' +
    '<button class="btn" type="button" data-node="plain-button">Plain</button>' +
    '<div class="trel-chip is-disabled" role="button" aria-disabled="true" data-node="disabled-chip" data-trel-action="click">Chip</div>' +
    '<input class="input" data-node="plain-input" value="initial">' +
    '<input class="input" data-node="disabled-input" data-trel-action="set-text" value="locked" disabled>' +
    '<input type="range" class="input trel-number" data-node="plain-slider" value="10" data-suffix="%">' +
    '<span data-slider-out="plain-slider">10%</span>' +
    '<input type="range" class="input trel-number" data-node="disabled-slider" data-trel-action="set-value" value="20" data-suffix="%" disabled>' +
    '<span data-slider-out="disabled-slider">20%</span>' +
    '<div class="g-row" data-node="plain-row">Row</div>' +
    '<div class="g-row" data-node="disabled-row" aria-disabled="true" data-trel-action="select">Locked row</div>' +
    '<span class="cell-title" data-node="plain-cell" data-value="Cell" data-editable="true">Cell</span>' +
    '<span class="cell-title is-disabled" data-node="disabled-cell" data-value="Locked" data-editable="true" data-trel-action="set-text" aria-disabled="true">Locked</span>' +
    '</body></html>';
  const env = createClient(html, { fetch: () => jsonResponse({ ok: true }) });
  fire(env.document.querySelector('[data-node="disabled-button"]'), 'click');
  fire(env.document.querySelector('[data-node="plain-button"]'), 'click');
  fire(env.document.querySelector('[data-node="disabled-chip"]'), 'click');
  fire(env.document.querySelector('[data-node="plain-row"]'), 'click');
  fire(env.document.querySelector('[data-node="disabled-row"]'), 'click');
  fire(env.document.querySelector('[data-node="plain-cell"]'), 'click');
  fire(env.document.querySelector('[data-node="disabled-cell"]'), 'click');

  const plainInput = env.document.querySelector('[data-node="plain-input"]');
  setValueAndFire(plainInput, 'edited');
  const disabledInput = env.document.querySelector('[data-node="disabled-input"]');
  disabledInput.value = 'hacked';
  fire(disabledInput, 'input');
  fire(disabledInput, 'change');

  const plainSlider = env.document.querySelector('[data-node="plain-slider"]');
  plainSlider.value = '80';
  fire(plainSlider, 'input');
  fire(plainSlider, 'change');
  const disabledSlider = env.document.querySelector('[data-node="disabled-slider"]');
  disabledSlider.value = '90';
  fire(disabledSlider, 'input');
  fire(disabledSlider, 'change');

  await settle();
  assert.strictEqual(
    env.requests.length,
    0,
    'disabled/undeclared controls must not send requests: ' + JSON.stringify(env.requests.map((r) => r.body))
  );
  assert.strictEqual(env.document.querySelector('[data-slider-out="plain-slider"]').textContent, '10%');
  assert.strictEqual(env.document.querySelector('[data-slider-out="disabled-slider"]').textContent, '20%');
  assert.strictEqual(env.document.querySelector('[data-node="plain-cell"]').className, 'cell-title', 'undeclared cell does not enter edit mode');
  assert.strictEqual(env.document.querySelector('[data-node="disabled-cell"]').className, 'cell-title is-disabled');
});

test('rating roving tabindex keeps the current value star tabbable', async () => {
  const stars = ['1', '2', '3', '4', '5'].map((value, index) => {
    const active = index < 3;
    const tabindex = value === '3' ? '0' : '-1';
    return '<button class="trel-star' + (active ? ' is-active' : '') + '" type="button" data-node="rating" data-trel-action="set-value" data-trel-arg="' +
      value + '" aria-label="' + value + ' of 5" tabindex="' + tabindex + '"></button>';
  }).join('');
  const html = '<!DOCTYPE html><html><body><div class="trel-rating" role="group" data-node="rating">' + stars + '</div></body></html>';
  const env = createClient(html, { fetch: () => new Promise(() => {}) });
  const items = env.document.querySelectorAll('.trel-rating .trel-star');
  assert.strictEqual(items.length, 5);
  assert.deepStrictEqual(items.map((item) => item.getAttribute('tabindex')), ['-1', '-1', '0', '-1', '-1']);
  assert.strictEqual(env.document.querySelectorAll('.trel-rating .trel-star[tabindex="0"]').length, 1);
});

test('command palette filter query is not stored as global pending across close and reopen', async () => {
  function commandHtml(hidden) {
    return '<!DOCTYPE html><html><body>' +
      '<button class="btn" type="button" data-node="open-command" data-trel-action="click">Open</button>' +
      '<div class="trel-command' + (hidden ? ' is-closed' : '') + '" role="dialog" aria-modal="true" aria-label="Command palette" data-node="command" data-trel-command' + (hidden ? ' hidden' : '') + '>' +
      '<div class="trel-command-input-wrap"><input class="input trel-command-input" type="search" placeholder="Type a command" aria-label="Command palette" role="combobox" aria-expanded="true" aria-controls="n-command-list" aria-activedescendant="" data-trel-command-input data-node="command"></div>' +
      '<div class="trel-command-list" id="n-command-list" role="menu" aria-label="Command palette" data-trel-command-list>' +
      '<button class="trel-menu-item" id="n-command-item" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="command-item" data-trel-action="click"><span>Create task</span></button>' +
      '<button class="trel-menu-item" id="n-command-export" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="command-export" data-trel-action="click"><span>Export CSV</span></button>' +
      '</div></div></body></html>';
  }
  const controlled = controlledFetch();
  const env = createClient(commandHtml(false), { fetch: controlled.fetch });
  const input = env.document.querySelector('.trel-command-input');
  const items = env.document.querySelectorAll('[data-trel-command-item]');
  input.value = 'create';
  fire(input, 'input');
  assert.strictEqual(items[1].hidden, true, 'local filtering hides non-matching commands');

  // Selecting a command closes the palette; the input remains in the DOM while hidden.
  fire(items[0], 'click');
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  assert.deepStrictEqual(env.requests[0].body, { node: 'command-item', action: 'click' });
  controlled.pending[0].respondHtml(commandHtml(true));
  await settle();

  // Reopen the palette: the old filter must not survive in the morph or hide commands.
  const openButton = env.document.querySelector('[data-node="open-command"]');
  fire(openButton, 'click');
  await settle();
  assert.strictEqual(controlled.pending.length, 2);
  controlled.pending[1].respondHtml(commandHtml(false));
  await settle();
  const reopenedInput = env.document.querySelector('.trel-command-input');
  assert.strictEqual(reopenedInput.value, '', 'reopened command palette input must be empty');
  assert.strictEqual(env.document.querySelectorAll('[data-trel-command-item]')[0].hidden, false);
  assert.strictEqual(env.document.querySelectorAll('[data-trel-command-item]')[1].hidden, false, 'old query must not refilter reopened commands');
});

test('command palette Escape clears the query and restores filtering while modal remains active', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<div class="trel-command" role="dialog" aria-modal="true" aria-label="Command palette" data-node="command" data-trel-command>' +
    '<div class="trel-command-input-wrap"><input class="input trel-command-input" type="search" placeholder="Type a command" aria-label="Command palette" role="combobox" aria-expanded="true" aria-controls="n-command-list" aria-activedescendant="" data-trel-command-input data-node="command"></div>' +
    '<div class="trel-command-list" id="n-command-list" role="menu" aria-label="Command palette" data-trel-command-list>' +
    '<button class="trel-menu-item" id="n-command-item" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="command-item" data-trel-action="click"><span>Create task</span></button>' +
    '<button class="trel-menu-item" id="n-command-export" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="command-export" data-trel-action="click"><span>Export CSV</span></button>' +
    '</div></div></body></html>';
  const env = createClient(html, { fetch: () => new Promise(() => {}) });
  const input = env.document.querySelector('.trel-command-input');
  const items = env.document.querySelectorAll('[data-trel-command-item]');
  input.value = 'create';
  fire(input, 'input');
  assert.strictEqual(items[0].hidden, false);
  assert.strictEqual(items[1].hidden, true, 'non-matching command hidden while filtering');
  assert.ok(items[0].classList.contains('is-active'));

  const escape = fire(input, 'keydown', { key: 'Escape' });
  await settle();
  assert.strictEqual(escape.defaultPrevented, true);
  assert.strictEqual(input.value, '', 'Escape clears command query');
  assert.strictEqual(items[0].hidden, false);
  assert.strictEqual(items[1].hidden, false, 'Escape restores full command list');
  assert.ok(items[0].classList.contains('is-active'));
  assert.strictEqual(input.getAttribute('aria-activedescendant'), 'n-command-item');
  // Command palette is still the active modal and focus stays inside it.
  assert.ok(env.document.querySelector('.trel-command').classList.contains('trel-command'));
});

test('modal Escape still clicks dialog/drawer/confirm cancel controls', async () => {
  for (const variant of [
    ['dialog', 'dialog', 'cancel'],
    ['drawer', 'drawer', 'cancel'],
    ['confirm-dialog', 'alertdialog', 'cancel']
  ]) {
    const className = variant[0];
    const role = variant[1];
    const html = '<!DOCTYPE html><html><body>' +
      '<div class="' + className + '" role="' + role + '" aria-modal="true" aria-label="Confirm" data-node="modal">' +
      '<button class="btn" type="button" data-node="modal/cancel" data-trel-action="click">Cancel</button>' +
      '</div></body></html>';
    const env = createClient(html, { fetch: () => new Promise(() => {}) });
    const cancel = env.document.querySelector('[data-node="modal/cancel"]');
    const escape = fire(cancel, 'keydown', { key: 'Escape' });
    await settle();
    assert.strictEqual(escape.defaultPrevented, true, className + ' Escape prevented');
    assert.strictEqual(env.requests.length, 1, className + ' close control clicked');
    assert.strictEqual(env.requests[0].body.node, 'modal/cancel');
    assert.strictEqual(env.requests[0].body.action, 'click');
  }
});

test('tag input adds, removes and backspaces tags through set-text requests', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<div class="trel-tag-input" data-trel-tag-input data-tags="alpha, beta">' +
    '<span class="trel-tag-item" data-tag="alpha"><span class="trel-tag-label">alpha</span><button class="trel-tag-remove" type="button" data-node="tag" data-trel-action="set-text" data-trel-arg="beta" aria-label="Remove alpha">x</button></span>' +
    '<span class="trel-tag-item" data-tag="beta"><span class="trel-tag-label">beta</span><button class="trel-tag-remove" type="button" data-node="tag" data-trel-action="set-text" data-trel-arg="alpha" aria-label="Remove beta">x</button></span>' +
    '<input class="input trel-tag-field" type="text" data-node="tag" data-trel-action="set-text">' +
    '</div></body></html>';
  const env = createClient(html, { fetch: () => jsonResponse({ ok: true }) });
  const field = env.document.querySelector('.trel-tag-field');
  const container = env.document.querySelector('[data-trel-tag-input]');
  field.value = 'gamma';
  const enter = fire(field, 'keydown', { key: 'Enter' });
  await settle();
  assert.strictEqual(enter.defaultPrevented, true);
  assert.strictEqual(field.value, '');
  assert.strictEqual(env.requests[0].body.arg, 'alpha, beta, gamma');
  const tags = Array.from(container.querySelectorAll('.trel-tag-item')).map((item) => item.getAttribute('data-tag'));
  assert.deepStrictEqual(tags, ['alpha', 'beta', 'gamma']);

  const remove = container.querySelector('.trel-tag-remove');
  remove.click();
  await settle();
  assert.strictEqual(env.requests[1].body.arg, 'beta, gamma');
  const afterRemove = Array.from(container.querySelectorAll('.trel-tag-item')).map((item) => item.getAttribute('data-tag'));
  assert.deepStrictEqual(afterRemove, ['beta', 'gamma']);
});

test('markdown code block copy button copies text and reports feedback', async () => {
  function codeBlockHtml() {
    return '<!DOCTYPE html><html><body>' +
      '<div class="trel-richtext" data-node="rich">' +
      '<div class="trel-codeblock" data-trel-codeblock>' +
      '<div class="trel-codeblock-head"><span class="trel-codeblock-lang">rust</span>' +
      '<button class="trel-codeblock-copy" type="button" data-trel-copy-code aria-label="Copy code">Copy</button></div>' +
      '<pre class="trel-codeblock-pre"><code class="language-rust"><span class="trel-tok-keyword">let</span> x <span class="trel-tok-operator">=</span> <span class="trel-tok-number">1</span> &lt; 2 &amp;&amp; x &gt; 0;</code></pre>' +
      '</div></div></body></html>';
  }

  let copied = null;
  const html = codeBlockHtml();
  const env = createClient(html, {
    fetch: () => new Promise(() => {}),
    navigator: {
      clipboard: {
        writeText: (text) => {
          copied = text;
          return Promise.resolve();
        }
      }
    }
  });
  const button = env.document.querySelector('[data-trel-copy-code]');
  assert.ok(button, 'copy button should be present');
  fire(button, 'click');
  await settle();
  assert.strictEqual(copied, 'let x = 1 < 2 && x > 0;', 'copy uses code textContent, not markup');
  assert.strictEqual(button.textContent, 'Copied');
  assert.ok(button.classList.contains('is-copied'));
  assert.strictEqual(env.requests.length, 0, 'copy click must not send a preview action');

  let failures = 0;
  const failing = createClient(codeBlockHtml(), {
    fetch: () => new Promise(() => {}),
    navigator: {
      clipboard: {
        writeText: () => {
          failures += 1;
          return Promise.reject(new Error('denied'));
        }
      }
    }
  });
  const failingButton = failing.document.querySelector('[data-trel-copy-code]');
  fire(failingButton, 'click');
  await settle();
  assert.strictEqual(failures, 1);
  assert.strictEqual(failingButton.textContent, 'Copy failed');
  assert.ok(failingButton.classList.contains('is-copy-failed'));
  assert.strictEqual(failing.requests.length, 0);
});

test('chat details open state survives preview morph', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<div class="trel-richtext" data-node="rich">' +
    '<details class="trel-chat-block trel-chat--reasoning" data-trel-chat="reasoning">' +
    '<summary class="trel-chat-summary"><span class="trel-chat-kind">Reasoning</span></summary>' +
    '<div class="trel-chat-body"><div class="trel-chat-text">step</div></div>' +
    '</details></div>' +
    '<button class="btn" type="button" data-node="save" data-trel-action="click">Save</button>' +
    '</body></html>';
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });
  const details = env.document.querySelector('details[data-trel-chat="reasoning"]');
  assert.ok(details, 'chat block should render as details');
  details.open = true;
  fire(env.document.querySelector('[data-node="save"]'), 'click');
  await settle();
  assert.strictEqual(controlled.pending.length, 1);
  controlled.pending[0].respondHtml(html);
  await settle();
  const after = env.document.querySelector('details[data-trel-chat="reasoning"]');
  assert.ok(after && after.open, 'client-owned details open state survives morph');
});

test('masked input formats values and otp input sanitizes/pastes/navigates', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<input class="input trel-masked" type="text" data-mask="(XXX) XXX-XXXX" data-trel-masked data-node="masked" data-trel-action="set-text" value="">' +
    '<input class="input trel-otp" type="text" value="123" maxlength="6" data-otp data-otp-length="6" data-trel-otp data-node="otp" data-trel-action="set-text">' +
    '</body></html>';
  const env = createClient(html, { fetch: () => jsonResponse({ ok: true }) });
  const masked = env.document.querySelector('[data-trel-masked]');
  const otp = env.document.querySelector('[data-trel-otp]');

  masked.value = '4155550132';
  fire(masked, 'input');
  fire(masked, 'change');
  await settle();
  assert.strictEqual(masked.value, '(415) 555-0132');
  assert.strictEqual(env.requests[0].body.node, 'masked');
  assert.strictEqual(env.requests[0].body.action, 'set-text');
  assert.strictEqual(env.requests[0].body.arg, '(415) 555-0132');

  otp.value = '12a34567';
  fire(otp, 'input');
  assert.strictEqual(otp.value, '123456');
  fire(otp, 'change');
  await settle();
  assert.strictEqual(env.requests[1].body.arg, '123456');

  // Paste sanitizes and inserts at the caret, then fires input.
  otp.setSelectionRange(0, 0);
  const paste = new Event('paste', { bubbles: true, cancelable: true }, otp);
  paste.clipboardData = { getData: () => '99-88' };
  otp.dispatchEvent(paste);
  assert.strictEqual(otp.value, '998812');
  // Backspace at caret removes a digit and triggers input flow.
  otp.setSelectionRange(3, 3);
  fire(otp, 'keydown', { key: 'Backspace' });
  assert.strictEqual(otp.value, '99812');
  // ArrowLeft/Home/End move the caret.
  fire(otp, 'keydown', { key: 'Home' });
  assert.strictEqual(otp.selectionStart, 0);
  fire(otp, 'keydown', { key: 'End' });
  assert.strictEqual(otp.selectionStart, otp.value.length);
});

// Rendered fixture supplied by the Rust integration test: verifies that the actual
// renderer markup and the client script agree on disabled/undeclared actions.
async function runFixtureScenario(fixturePath) {
  const html = fs.readFileSync(fixturePath, 'utf8');
  const controlled = controlledFetch();
  const env = createClient(html, { fetch: controlled.fetch });

  const upload = env.document.querySelector('[data-node="upload-disabled"]');
  assert.ok(upload, 'fixture should render disabled Upload');
  assert.ok(upload.classList.contains('trel-upload'));
  assert.strictEqual(upload.getAttribute('data-trel-action'), null);
  assert.strictEqual(upload.getAttribute('tabindex'), null);
  assert.strictEqual(upload.getAttribute('aria-disabled'), 'true');
  assert.strictEqual(upload.querySelector('[data-trel-upload-input]'), null);
  assert.strictEqual(upload.querySelector('input[type="file"]'), null);

  const tagDisabledInput = env.document.querySelector('[data-node="tag-disabled"]');
  assert.ok(tagDisabledInput, 'fixture should render disabled TagInput');
  assert.strictEqual(tagDisabledInput.disabled, true);
  assert.strictEqual(tagDisabledInput.getAttribute('data-trel-action'), null);
  const tagDisabledContainer = tagDisabledInput.closest('[data-trel-tag-input]');
  assert.ok(tagDisabledContainer);
  const disabledRemove = tagDisabledContainer.querySelector('.trel-tag-remove');
  assert.ok(disabledRemove, 'disabled TagInput keeps a non-interactive remove control');
  assert.strictEqual(disabledRemove.disabled, true);
  assert.strictEqual(disabledRemove.getAttribute('data-trel-action'), null);
  assert.strictEqual(disabledRemove.getAttribute('tabindex'), null);

  const tagUndeclaredInput = env.document.querySelector('[data-node="tag-undeclared"]');
  assert.ok(tagUndeclaredInput, 'fixture should render undeclared TagInput');
  assert.strictEqual(tagUndeclaredInput.getAttribute('data-trel-action'), null);
  const tagUndeclaredContainer = tagUndeclaredInput.closest('[data-trel-tag-input]');
  assert.ok(tagUndeclaredContainer);
  assert.strictEqual(
    tagUndeclaredContainer.querySelector('.trel-tag-remove'),
    null,
    'undeclared TagInput must not render a remove button'
  );

  const disabledButton = env.document.querySelector('[data-node="btn-disabled"]');
  assert.ok(disabledButton);
  assert.strictEqual(disabledButton.disabled, true);
  assert.strictEqual(disabledButton.getAttribute('data-trel-action'), null);
  const plainButton = env.document.querySelector('[data-node="btn-plain"]');
  assert.ok(plainButton);
  assert.strictEqual(plainButton.getAttribute('data-trel-action'), null);

  const disabledInput = env.document.querySelector('[data-node="input-disabled"]');
  assert.ok(disabledInput);
  assert.strictEqual(disabledInput.disabled, true);
  assert.strictEqual(disabledInput.getAttribute('data-trel-action'), null);
  const plainInput = env.document.querySelector('[data-node="input-plain"]');
  assert.ok(plainInput);
  assert.strictEqual(plainInput.getAttribute('data-trel-action'), null);

  const plainSlider = env.document.querySelector('[data-node="slider-plain"]');
  assert.ok(plainSlider);
  assert.strictEqual(plainSlider.getAttribute('data-trel-action'), null);
  const plainSliderOut = env.document.querySelector('[data-slider-out="slider-plain"]');
  assert.ok(plainSliderOut);
  const initialSliderOut = plainSliderOut.textContent;

  const plainRow = env.document.querySelector('[data-node="row-plain"]');
  assert.ok(plainRow);
  assert.strictEqual(plainRow.getAttribute('data-trel-action'), null);
  const disabledRow = env.document.querySelector('[data-node="row-disabled"]');
  assert.ok(disabledRow);
  assert.strictEqual(disabledRow.getAttribute('aria-disabled'), 'true');
  assert.strictEqual(disabledRow.getAttribute('data-trel-action'), null);
  const selectableRow = env.document.querySelector('[data-node="row-select"]');
  assert.ok(selectableRow);
  assert.strictEqual(selectableRow.getAttribute('data-trel-action'), 'select');

  const halfStars = Array.from(
    env.document.querySelectorAll('.trel-rating .trel-star[data-node="rating-half"]')
  );
  assert.strictEqual(halfStars.length, 5, 'fixture should render five half-rating stars');
  const activeHalf = halfStars.filter((star) => star.classList.contains('is-active'));
  const tabbableHalf = halfStars.filter((star) => star.getAttribute('tabindex') === '0');
  assert.deepStrictEqual(
    activeHalf.map((star) => star.getAttribute('data-trel-arg')),
    ['1', '2'],
    'rating 2.5 activates stars 1-2'
  );
  assert.strictEqual(tabbableHalf.length, 1);
  assert.strictEqual(tabbableHalf[0].getAttribute('data-trel-arg'), '2', 'rating 2.5 tabs to star 2');
  assert.ok(activeHalf[activeHalf.length - 1] === tabbableHalf[0]);

  const disabledRatingStars = env.document.querySelectorAll(
    '.trel-rating .trel-star[data-node="rating-disabled"]'
  );
  assert.ok(disabledRatingStars.length > 0);
  for (const star of Array.from(disabledRatingStars)) {
    assert.strictEqual(star.disabled, true);
    assert.strictEqual(star.getAttribute('data-trel-action'), null);
  }

  // Disabled and undeclared interactions must not request, open pickers or mutate DOM.
  upload.click();
  fire(upload, 'keydown', { key: 'Enter' });
  const dragover = fire(upload, 'dragover', { dataTransfer: {} });
  const drop = fire(upload, 'drop', { dataTransfer: { files: [{ name: 'x.csv' }] } });
  fire(disabledRemove, 'click');
  tagDisabledInput.value = 'gamma';
  fire(tagDisabledInput, 'keydown', { key: 'Enter' });
  tagUndeclaredInput.value = 'gamma';
  fire(tagUndeclaredInput, 'keydown', { key: 'Enter' });
  fire(disabledButton, 'click');
  fire(plainButton, 'click');
  plainInput.value = 'edited';
  fire(plainInput, 'input');
  fire(plainInput, 'change');
  disabledInput.value = 'edited';
  fire(disabledInput, 'input');
  fire(disabledInput, 'change');
  plainSlider.value = '80';
  fire(plainSlider, 'input');
  fire(plainSlider, 'change');
  fire(plainRow, 'click');
  fire(disabledRow, 'click');
  for (const star of Array.from(disabledRatingStars)) fire(star, 'click');
  await settle();
  assert.strictEqual(env.requests.length, 0, 'fixture disabled/undeclared interactions sent requests');
  assert.strictEqual(dragover.defaultPrevented, false);
  assert.strictEqual(drop.defaultPrevented, false);
  assert.strictEqual(upload.classList.contains('is-dragover'), false);
  assert.strictEqual(upload.querySelector('.trel-upload-selected'), null);
  assert.strictEqual(tagDisabledContainer.getAttribute('data-tags'), 'alpha, beta');
  assert.strictEqual(tagUndeclaredContainer.getAttribute('data-tags'), 'alpha, beta');
  assert.deepStrictEqual(
    Array.from(tagDisabledContainer.querySelectorAll('.trel-tag-item')).map((el) => el.getAttribute('data-tag')),
    ['alpha', 'beta']
  );
  assert.strictEqual(plainSliderOut.textContent, initialSliderOut, 'undeclared slider must not update output');
  assert.strictEqual(plainSlider.value, '80');

  // Declared actions still work from the rendered fixture.
  fire(halfStars[2], 'click');
  await settle();
  assert.strictEqual(env.requests.length, 1);
  assert.deepStrictEqual(env.requests[0].body, {
    node: 'rating-half',
    action: 'set-value',
    arg: '3'
  });
  controlled.pending[0].respondHtml(html);
  await settle();

  fire(selectableRow, 'click');
  await settle();
  assert.strictEqual(env.requests.length, 2);
  assert.deepStrictEqual(env.requests[1].body, {
    node: 'row-select',
    action: 'select'
  });
  controlled.pending[1].respondHtml(html);
  await settle();
}

// Optional gallery markup scenario supplied by the Rust integration test.
function runGalleryScenario(galleryPath) {
  const html = fs.readFileSync(galleryPath, 'utf8');
  const env = createClient(html, { fetch: () => new Promise(() => {}) });
  const button = env.document.querySelector('[data-node="gallery/p1controls/upload-btn"]');
  assert.ok(button, 'gallery should render the Browse files child button');
  assert.strictEqual(button.textContent.trim(), 'Browse files');
  const upload = button.closest('[data-trel-upload]');
  assert.ok(upload, 'Browse files lives inside the Upload node');
  assert.strictEqual(upload.getAttribute('data-node'), 'gallery/p1controls/upload');
  const fileInput = upload.querySelector('[data-trel-upload-input]');
  assert.strictEqual(fileInput, null, 'gallery upload declares no action, so no picker input');
  button.click();
  assert.strictEqual(env.requests.length, 1, 'clicking gallery Browse files sends its action');
  assert.deepStrictEqual(env.requests[0].body, {
    node: 'gallery/p1controls/upload-btn',
    action: 'click'
  });

  // Gallery rating value=4 keeps the fourth star tabbable after initRoving.
  const ratingStars = env.document.querySelectorAll('.trel-rating .trel-star');
  if (ratingStars.length) {
    const tabbable = ratingStars.filter((star) => star.getAttribute('tabindex') === '0');
    assert.strictEqual(tabbable.length, 1, 'rating has one roving tab stop');
    assert.strictEqual(tabbable[0].getAttribute('data-trel-arg'), '4', 'rating tab stop matches value=4');
  }
}


test('legacy Enter blurs single-line inputs without submitting', async () => {
  const html = '<!DOCTYPE html><html><body>' +
    '<input class="input" data-node="field" data-trel-action="set-text" value="x">' +
    '</body></html>';
  const env = createClient(html, { fetch: () => jsonResponse({ ok: true }) });
  const field = env.document.querySelector('[data-node="field"]');
  field.focus();
  assert.strictEqual(env.document.activeElement, field);
  const enter = fire(field, 'keydown', { key: 'Enter' });
  assert.strictEqual(enter.defaultPrevented, true);
  assert.strictEqual(env.document.activeElement, env.document.body, 'legacy Enter blurs the input');
  await settle();
  assert.strictEqual(env.requests.length, 0, 'legacy Enter does not send a submit action');
});

test('submit_on_enter submits press/click, flushes drafts, honors IME and textarea modifiers', async () => {
  const html = '<!DOCTYPE html><html><body data-trel-submit-on-enter="true" ' +
    'data-trel-submit-actions="{&quot;msg&quot;:&quot;press&quot;,&quot;fallback&quot;:&quot;click&quot;,' +
    '&quot;notes&quot;:&quot;press&quot;}">' +
    '<input class="input" data-node="msg" data-trel-action="set-text" value="init">' +
    '<input class="input" data-node="fallback" data-trel-action="set-text" value="x">' +
    '<input class="input" data-node="none" data-trel-action="set-text" value="x">' +
    '<textarea class="textarea" data-node="notes" data-trel-action="set-text">line1</textarea>' +
    '<button class="btn" type="button" data-node="outside" data-trel-action="click">Outside</button>' +
    '</body></html>';
  const env = createClient(html, { fetch: () => jsonResponse({ ok: true }) });
  const msg = env.document.querySelector('[data-node="msg"]');
  msg.focus();
  setValueAndFire(msg, 'hello', ['input']);
  const enter = fire(msg, 'keydown', { key: 'Enter' });
  assert.strictEqual(enter.defaultPrevented, true, 'Enter is intercepted');
  assert.strictEqual(env.document.activeElement, msg, 'Enter keeps focus (no blur)');
  await settle();
  assert.deepStrictEqual(
    env.requests.map((request) => request.body),
    [
      { node: 'msg', action: 'set-text', arg: 'hello' },
      { node: 'msg', action: 'press' }
    ],
    'draft value reaches the session before the preferred press action'
  );
  assert.strictEqual(Object.prototype.hasOwnProperty.call(env.requests[1].body, 'arg'), false);

  // Click fallback and no-action behavior.
  env.requests.length = 0;
  const fallback = env.document.querySelector('[data-node="fallback"]');
  fallback.focus();
  const fallbackEnter = fire(fallback, 'keydown', { key: 'Enter' });
  assert.strictEqual(fallbackEnter.defaultPrevented, true);
  assert.strictEqual(env.document.activeElement, fallback);
  await settle();
  assert.deepStrictEqual(env.requests.map((request) => request.body), [
    { node: 'fallback', action: 'click' }
  ]);

  env.requests.length = 0;
  const none = env.document.querySelector('[data-node="none"]');
  none.focus();
  const noneEnter = fire(none, 'keydown', { key: 'Enter' });
  assert.strictEqual(noneEnter.defaultPrevented, true, 'enabled Enter still suppresses legacy blur');
  assert.strictEqual(env.document.activeElement, none, 'no action keeps focus');
  await settle();
  assert.strictEqual(env.requests.length, 0, 'node without press/click is a no-op');

  // IME composition: event.isComposing/keyCode 229 and compositionstart/end tracking.
  env.requests.length = 0;
  msg.focus();
  const composingEnter = fire(msg, 'keydown', { key: 'Enter', isComposing: true });
  assert.strictEqual(composingEnter.defaultPrevented, false);
  const imeKeyCodeEnter = fire(msg, 'keydown', { key: 'Enter', keyCode: 229 });
  assert.strictEqual(imeKeyCodeEnter.defaultPrevented, false);
  fire(msg, 'compositionstart');
  const trackedEnter = fire(msg, 'keydown', { key: 'Enter' });
  assert.strictEqual(trackedEnter.defaultPrevented, false);
  assert.strictEqual(env.document.activeElement, msg);
  await settle();
  assert.strictEqual(env.requests.length, 0, 'IME Enter never submits');
  fire(msg, 'compositionend');
  const afterIme = fire(msg, 'keydown', { key: 'Enter' });
  assert.strictEqual(afterIme.defaultPrevented, true);
  await settle();
  assert.deepStrictEqual(env.requests.map((request) => request.body), [
    { node: 'msg', action: 'press' }
  ]);

  // Textarea: Shift+Enter inserts a newline (not intercepted); plain Enter and
  // Cmd/Ctrl+Enter submit without a newline and keep focus.
  env.requests.length = 0;
  const notes = env.document.querySelector('[data-node="notes"]');
  notes.focus();
  const shiftEnter = fire(notes, 'keydown', { key: 'Enter', shiftKey: true });
  assert.strictEqual(shiftEnter.defaultPrevented, false, 'Shift+Enter keeps native newline');
  await settle();
  assert.strictEqual(env.requests.length, 0);

  setValueAndFire(notes, 'line1\nline2', ['input']);
  const notesEnter = fire(notes, 'keydown', { key: 'Enter' });
  assert.strictEqual(notesEnter.defaultPrevented, true);
  assert.strictEqual(env.document.activeElement, notes);
  await settle();
  assert.deepStrictEqual(env.requests.map((request) => request.body), [
    { node: 'notes', action: 'set-text', arg: 'line1\nline2' },
    { node: 'notes', action: 'press' }
  ]);

  env.requests.length = 0;
  const metaEnter = fire(notes, 'keydown', { key: 'Enter', metaKey: true });
  assert.strictEqual(metaEnter.defaultPrevented, true, 'Cmd+Enter submits textarea');
  const ctrlEnter = fire(notes, 'keydown', { key: 'Enter', ctrlKey: true });
  assert.strictEqual(ctrlEnter.defaultPrevented, true, 'Ctrl+Enter submits textarea');
  await settle();
  assert.deepStrictEqual(env.requests.map((request) => request.body), [
    { node: 'notes', action: 'press' },
    { node: 'notes', action: 'press' }
  ]);
});

async function main() {
  const args = process.argv.slice(2);
  let galleryPath = null;
  let fixturePath = null;
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === '--gallery' && i + 1 < args.length) {
      galleryPath = args[i + 1];
      i += 1;
    } else if (args[i] === '--fixture' && i + 1 < args.length) {
      fixturePath = args[i + 1];
      i += 1;
    }
  }

  let passed = 0;
  for (const entry of tests) {
    await entry.fn();
    passed += 1;
  }
  if (galleryPath) {
    runGalleryScenario(galleryPath);
    passed += 1;
  }
  if (fixturePath) {
    await runFixtureScenario(fixturePath);
    passed += 1;
  }
  // eslint-disable-next-line no-console
  console.log('interactive JS harness ok: ' + passed + ' scenario(s) passed');
}

main().catch((error) => {
  // eslint-disable-next-line no-console
  console.error(error && error.stack ? error.stack : error);
  process.exitCode = 1;
});

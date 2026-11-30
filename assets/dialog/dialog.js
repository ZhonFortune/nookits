'use strict';

(() => {
  const config = window.nookitsDialog;
  const { dialog } = config;
  const form = document.getElementById('dialog-form');
  const content = document.getElementById('dialog-content');
  const confirm = document.getElementById('dialog-confirm');
  const cancel = document.getElementById('dialog-cancel');
  const error = document.getElementById('dialog-error');
  const invoke = window.__TAURI_INTERNALS__.invoke;

  const allowedTags = new Set([
    'article', 'aside', 'blockquote', 'br', 'code', 'dd', 'div', 'dl', 'dt', 'em', 'fieldset',
    'figcaption', 'figure', 'h2', 'h3', 'h4', 'hr', 'img', 'input', 'label', 'legend', 'li',
    'ol', 'option', 'p', 'pre', 'section', 'select', 'small', 'span', 'strong', 'table',
    'tbody', 'td', 'textarea', 'th', 'thead', 'tr', 'ul',
  ]);
  const commonAttributes = new Set(['aria-label', 'class', 'style', 'title']);
  const tagAttributes = new Map([
    ['img', new Set(['alt', 'height', 'src', 'width'])],
    ['input', new Set(['checked', 'disabled', 'maxlength', 'minlength', 'name', 'placeholder', 'readonly', 'required', 'type', 'value'])],
    ['option', new Set(['disabled', 'selected', 'value'])],
    ['select', new Set(['disabled', 'multiple', 'name', 'required'])],
    ['textarea', new Set(['disabled', 'maxlength', 'minlength', 'name', 'placeholder', 'readonly', 'required', 'rows'])],
  ]);
  const inputTypes = new Set(['checkbox', 'email', 'number', 'password', 'radio', 'text']);
  const isImage = (value) => /^data:image\/(?:png|jpeg|gif|webp);base64,/.test(value);

  function appendSafeChildren(target, source) {
    for (const node of source.childNodes) {
      if (node.nodeType === Node.TEXT_NODE) {
        target.append(document.createTextNode(node.data));
      } else if (node.namespaceURI === 'http://www.w3.org/1999/xhtml' && node.localName === 'form') {
        appendSafeChildren(target, node);
      } else if (node.namespaceURI === 'http://www.w3.org/1999/xhtml' && allowedTags.has(node.localName)) {
        const tag = node.localName;
        const element = document.createElement(tag);
        for (const { name, value } of node.attributes) {
          if (!commonAttributes.has(name) && !tagAttributes.get(tag)?.has(name)) continue;
          if (name === 'src' && !isImage(value)) continue;
          if (name === 'type' && !inputTypes.has(value.toLowerCase())) continue;
          element.setAttribute(name, value);
        }
        appendSafeChildren(element, node);
        target.append(element);
      }
    }
  }

  function addField(field) {
    const label = document.createElement('label');
    label.className = 'field';
    let control;
    if (field.type === 'select') {
      control = document.createElement('select');
      for (const choice of field.choices) control.add(new Option(choice, choice));
    } else if (field.type === 'textarea') {
      control = document.createElement('textarea');
      control.rows = 3;
    } else {
      control = document.createElement('input');
      control.type = field.type;
    }
    control.name = field.name;
    control.required = field.required;
    if (field.type === 'checkbox') {
      label.className = 'field checkbox';
      control.checked = field.value === 'on';
      label.append(control, field.label);
    } else {
      if (field.value !== null) control.value = field.value;
      label.append(field.label, control);
    }
    content.append(label);
  }

  let pending = false;
  async function finish(value) {
    if (pending) return;
    pending = true;
    confirm.disabled = true;
    cancel.disabled = true;
    error.hidden = true;
    try {
      await invoke('finish_script_dialog', { value });
    } catch (reason) {
      error.textContent = reason === 'resultTooLarge' ? config.resultTooLarge : config.error;
      error.hidden = false;
      pending = false;
      confirm.disabled = false;
      cancel.disabled = false;
    }
  }

  document.documentElement.lang = config.language;
  document.getElementById('dialog-title').textContent = dialog.title;
  const text = document.getElementById('dialog-text');
  text.textContent = dialog.text;
  text.hidden = !dialog.text;
  if (dialog.image) {
    const image = document.getElementById('dialog-image');
    image.alt = dialog.image.alt;
    image.src = dialog.image.src;
    image.hidden = false;
  }

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const result = Object.create(null);
    for (const [name, value] of new FormData(form)) {
      const previous = result[name];
      if (Array.isArray(previous)) previous.push(value);
      else result[name] = previous === undefined ? value : [previous, value];
    }
    void finish(result);
  });
  cancel.addEventListener('click', () => void finish(null));
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') void finish(null);
  });

  if (dialog.html !== null) {
    const template = document.createElement('template');
    template.innerHTML = dialog.html;
    appendSafeChildren(content, template.content);
  } else {
    for (const field of dialog.fields) addField(field);
  }

  const hasFields = Boolean(content.querySelector('input[name], select[name], textarea[name]'));
  confirm.textContent = hasFields ? config.confirm : config.close;
  cancel.textContent = config.cancel;
  cancel.hidden = !hasFields;
  const firstControl = content.querySelector('input:not(:disabled), select:not(:disabled), textarea:not(:disabled)');
  (firstControl ?? confirm).focus();
})();

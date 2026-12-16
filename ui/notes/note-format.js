/* Hawk · Notas e A Fazer: simple markdown <-> safe DOM serializer (no innerHTML, no dependencies).
   Supports: **bold**, *italic*, ++underline++, # heading, 1. ordered list, - unordered list,
   [text](https://...), auto-links (http://, https://, www.), and backslash escapes (\*, \+, \#, \[, \\). */
(function () {
  'use strict';

  const ESCAPABLE = '\\*+#[]';

  function safeHttpUrl(raw) {
    if (typeof raw !== 'string') return null;
    const trimmed = raw.trim();
    if (!trimmed || trimmed.length > 4000) return null;
    const candidate = /^www\./i.test(trimmed) ? 'https://' + trimmed : trimmed;
    if (!/^https?:\/\//i.test(candidate)) return null;
    try {
      const u = new URL(candidate);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
      if (!u.hostname) return null;
      return candidate;
    } catch (_) {
      return null;
    }
  }

  function trimUrlTrailing(rawUrl) {
    let url = rawUrl;
    let suffix = '';
    while (url.length > 0) {
      const last = url[url.length - 1];
      if ('.,;:!?'.includes(last)) {
        suffix = last + suffix;
        url = url.slice(0, -1);
      } else if (last === ')') {
        const opens = (url.match(/\(/g) || []).length;
        const closes = (url.match(/\)/g) || []).length;
        if (closes > opens) {
          suffix = ')' + suffix;
          url = url.slice(0, -1);
        } else {
          break;
        }
      } else {
        break;
      }
    }
    return { url, suffix };
  }

  function makeLinkEl(displayText, fullUrl) {
    const a = document.createElement('a');
    a.className = 'note-link';
    a.href = fullUrl;
    a.dataset.url = fullUrl;
    a.title = fullUrl;
    a.textContent = displayText;
    return a;
  }

  function appendTextWithAutoLinks(parent, text, linksEnabled) {
    if (!text) return;
    if (!linksEnabled) {
      parent.appendChild(document.createTextNode(text));
      return;
    }

    const re = /(^|[\s(])((?:https?:\/\/|www\.)[^\s<>"']+)/gi;
    let lastIndex = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      const prefix = m[1];
      const rawToken = m[2];
      const tokenStart = m.index + prefix.length;

      if (tokenStart > lastIndex) {
        parent.appendChild(document.createTextNode(text.slice(lastIndex, tokenStart)));
      }

      const { url: stripped, suffix } = trimUrlTrailing(rawToken);
      const valid = stripped.includes('.') ? safeHttpUrl(stripped) : null;
      if (valid) {
        parent.appendChild(makeLinkEl(stripped, valid));
        if (suffix) parent.appendChild(document.createTextNode(suffix));
      } else {
        parent.appendChild(document.createTextNode(rawToken));
      }

      lastIndex = m.index + m[0].length;
    }

    if (lastIndex < text.length) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex)));
    }
  }

  function findClosing(str, from, delim) {
    const dlen = delim.length;
    for (let i = from; i <= str.length - dlen; i++) {
      if (str[i] === '\\' && i + 1 < str.length && ESCAPABLE.includes(str[i + 1])) {
        i++;
        continue;
      }
      if (str.startsWith(delim, i)) {
        // Prefer the outermost closing pair if followed immediately by another identical char (e.g. ***bolditalic***)
        if (delim === '**' && str[i + 2] === '*' && str[i + 3] !== '*') {
          return i + 1;
        }
        return i;
      }
    }
    return -1;
  }

  function findMarkdownLinkEnd(str, openBracketIdx) {
    let closeBracket = -1;
    for (let i = openBracketIdx + 1; i < str.length; i++) {
      if (str[i] === '\\' && i + 1 < str.length && ESCAPABLE.includes(str[i + 1])) {
        i++;
        continue;
      }
      if (str[i] === ']') {
        closeBracket = i;
        break;
      }
    }
    if (closeBracket === -1 || str[closeBracket + 1] !== '(') return null;

    let closeParen = -1;
    let depth = 0;
    for (let i = closeBracket + 2; i < str.length; i++) {
      if (str[i] === '(') depth++;
      else if (str[i] === ')') {
        if (depth === 0) {
          closeParen = i;
          break;
        }
        depth--;
      }
    }
    if (closeParen === -1) return null;

    const label = str.slice(openBracketIdx + 1, closeBracket);
    const rawUrl = str.slice(closeBracket + 2, closeParen);
    return { label, rawUrl, endIdx: closeParen + 1 };
  }

  function parseInlineInto(parent, str, linksEnabled) {
    let plain = '';
    const flush = () => {
      if (plain) {
        appendTextWithAutoLinks(parent, plain, linksEnabled);
        plain = '';
      }
    };

    let i = 0;
    while (i < str.length) {
      const ch = str[i];

      if (ch === '\\' && i + 1 < str.length && ESCAPABLE.includes(str[i + 1])) {
        plain += str[i + 1];
        i += 2;
        continue;
      }

      if (str.startsWith('**', i)) {
        const end = findClosing(str, i + 2, '**');
        if (end > i + 2) {
          const inner = str.slice(i + 2, end);
          if (!/^\s/.test(inner) && !/\s$/.test(inner)) {
            flush();
            const el = document.createElement('strong');
            parseInlineInto(el, inner, linksEnabled);
            parent.appendChild(el);
            i = end + 2;
            continue;
          }
        }
      }

      if (ch === '*' && !str.startsWith('**', i)) {
        const end = findClosing(str, i + 1, '*');
        if (end > i + 1) {
          const inner = str.slice(i + 1, end);
          if (!/^\s/.test(inner) && !/\s$/.test(inner)) {
            flush();
            const el = document.createElement('em');
            parseInlineInto(el, inner, linksEnabled);
            parent.appendChild(el);
            i = end + 1;
            continue;
          }
        }
      }

      if (str.startsWith('++', i)) {
        const end = findClosing(str, i + 2, '++');
        if (end > i + 2) {
          const inner = str.slice(i + 2, end);
          if (!/^\s/.test(inner) && !/\s$/.test(inner)) {
            flush();
            const el = document.createElement('u');
            parseInlineInto(el, inner, linksEnabled);
            parent.appendChild(el);
            i = end + 2;
            continue;
          }
        }
      }

      if (ch === '[') {
        const linkInfo = findMarkdownLinkEnd(str, i);
        if (linkInfo) {
          const valid = safeHttpUrl(linkInfo.rawUrl);
          if (valid && linkInfo.label.length > 0) {
            flush();
            const a = makeLinkEl('', valid);
            parseInlineInto(a, linkInfo.label, false);
            parent.appendChild(a);
            i = linkInfo.endIdx;
            continue;
          }
        }
      }

      plain += ch;
      i++;
    }

    flush();
  }

  function toDom(md, opts) {
    const links = !(opts && opts.links === false);
    const frag = document.createDocumentFragment();
    if (typeof md !== 'string' || !md) return frag;

    if (opts && opts.inlineOnly) {
      appendTextWithAutoLinks(frag, md, links);
      return frag;
    }

    const lines = md.replace(/\r\n?/g, '\n').split('\n');
    let i = 0;

    while (i < lines.length) {
      const line = lines[i];

      if (/^\d+\. (.*)$/.test(line)) {
        const ol = document.createElement('ol');
        while (i < lines.length) {
          const m = lines[i].match(/^\d+\. (.*)$/);
          if (!m) break;
          const li = document.createElement('li');
          parseInlineInto(li, m[1], links);
          if (!li.hasChildNodes()) li.appendChild(document.createElement('br'));
          ol.appendChild(li);
          i++;
        }
        frag.appendChild(ol);
        continue;
      }

      if (line.startsWith('- ')) {
        const ul = document.createElement('ul');
        while (i < lines.length && lines[i].startsWith('- ')) {
          const li = document.createElement('li');
          parseInlineInto(li, lines[i].slice(2), links);
          if (!li.hasChildNodes()) li.appendChild(document.createElement('br'));
          ul.appendChild(li);
          i++;
        }
        frag.appendChild(ul);
        continue;
      }

      if (line.startsWith('# ')) {
        const h = document.createElement('h3');
        parseInlineInto(h, line.slice(2), links);
        if (!h.hasChildNodes()) h.appendChild(document.createElement('br'));
        frag.appendChild(h);
        i++;
        continue;
      }

      const p = document.createElement('p');
      if (line === '') {
        p.appendChild(document.createElement('br'));
      } else {
        parseInlineInto(p, line, links);
      }
      frag.appendChild(p);
      i++;
    }

    return frag;
  }

  // ---- DOM -> Markdown ----

  function escapeMd(str) {
    return str
      .replace(/\\/g, '\\\\')
      .replace(/\*/g, '\\*')
      .replace(/\+/g, '\\+')
      .replace(/#/g, '\\#')
      .replace(/\[/g, '\\[');
  }

  function wrapDelim(inner, delim) {
    if (!inner) return '';
    const m = inner.match(/^(\s*)([\s\S]*?)(\s*)$/);
    if (!m || !m[2]) return inner;
    return m[1] + delim + m[2] + delim + m[3];
  }

  function serializeInlineNode(node) {
    if (node.nodeType === 3) {
      return escapeMd((node.nodeValue || '').replace(/\u00A0/g, ' ').replace(/\r?\n/g, ' '));
    }
    if (node.nodeType !== 1) return '';
    const tag = node.tagName;
    if (tag === 'BR') return '';

    if (tag === 'A') {
      const url = safeHttpUrl((node.dataset && node.dataset.url) || node.getAttribute('href') || '');
      const rawText = (node.textContent || '').replace(/\u00A0/g, ' ').replace(/\r?\n/g, ' ');
      if (url) {
        if (rawText === url || ('https://' + rawText) === url) {
          return escapeMd(rawText);
        }
        return '[' + escapeMd(rawText || url) + '](' + url + ')';
      }
      return escapeMd(rawText);
    }

    let inner = '';
    for (let c = node.firstChild; c; c = c.nextSibling) {
      inner += serializeInlineNode(c);
    }

    if (tag === 'B' || tag === 'STRONG') return wrapDelim(inner, '**');
    if (tag === 'I' || tag === 'EM') return wrapDelim(inner, '*');
    if (tag === 'U') return wrapDelim(inner, '++');
    return inner;
  }

  const BLOCK_TAGS = new Set(['DIV', 'P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'UL', 'OL', 'LI', 'BLOCKQUOTE']);

  function serializeInlineChildren(el) {
    let out = '';
    for (let c = el.firstChild; c; c = c.nextSibling) {
      out += serializeInlineNode(c);
    }
    return out;
  }

  function collectBlocks(container, lines) {
    let run = '';
    let hasRunContent = false;
    const flushRun = () => {
      if (hasRunContent) {
        lines.push(run);
        run = '';
        hasRunContent = false;
      }
    };

    const children = Array.from(container.childNodes);
    for (let idx = 0; idx < children.length; idx++) {
      const node = children[idx];
      if (node.nodeType === 3) {
        const txt = serializeInlineNode(node);
        if (txt !== '') {
          run += txt;
          hasRunContent = true;
        }
        continue;
      }
      if (node.nodeType !== 1) continue;

      const tag = node.tagName;
      if (tag === 'BR') {
        const isTrailingInBlock = idx === children.length - 1 && hasRunContent;
        if (!isTrailingInBlock) {
          lines.push(hasRunContent ? run : '');
          run = '';
          hasRunContent = false;
        }
        continue;
      }

      if (!BLOCK_TAGS.has(tag)) {
        run += serializeInlineNode(node);
        hasRunContent = true;
        continue;
      }

      flushRun();

      if (tag === 'H1' || tag === 'H2' || tag === 'H3' || tag === 'H4' || tag === 'H5' || tag === 'H6') {
        const txt = serializeInlineChildren(node);
        lines.push(txt ? '# ' + txt : '');
      } else if (tag === 'UL') {
        for (const li of node.children) {
          if (li.tagName === 'LI') {
            lines.push('- ' + serializeInlineChildren(li));
          }
        }
      } else if (tag === 'OL') {
        let num = 1;
        for (const li of node.children) {
          if (li.tagName === 'LI') {
            lines.push(num + '. ' + serializeInlineChildren(li));
            num++;
          }
        }
      } else {
        const beforeCount = lines.length;
        collectBlocks(node, lines);
        if (lines.length === beforeCount) {
          lines.push('');
        }
      }
    }

    flushRun();
  }

  function fromDom(rootElement) {
    if (!rootElement) return '';
    const lines = [];
    collectBlocks(rootElement, lines);
    return lines.join('\n').replace(/\n+$/, '');
  }

  function toPlain(md) {
    if (typeof md !== 'string' || !md) return '';
    const frag = toDom(md, { links: false });
    const out = [];
    for (const child of frag.childNodes) {
      const tag = child.tagName;
      if (tag === 'UL') {
        for (const li of child.children) out.push('• ' + (li.textContent || ''));
      } else if (tag === 'OL') {
        let idx = 1;
        for (const li of child.children) out.push(idx++ + '. ' + (li.textContent || ''));
      } else {
        out.push(child.textContent || '');
      }
    }
    return out.join('\n').trim();
  }

  window.noteFormat = {
    toDom,
    fromDom,
    toPlain,
    safeHttpUrl,
  };
})();

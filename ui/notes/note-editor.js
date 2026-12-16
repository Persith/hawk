/* Hawk · Notas: the reminder's text editor with its formatting bar (Negrito, Itálico, Sublinhado, Título, the two
   lists, Link), shared by note.html (Editar) and new.html (Nova nota). The bar's buttons are in each page's HTML
   (.fmt-bar [data-cmd], .link-bar with its field and ✓ / ×); this wires them to a contenteditable editor.
   What the editor holds is read with noteFormat.fromDom (note-format.js): the note is saved as simple markdown.
     const ed = noteEditor.mount({ editor, bar, linkBar, linkUrl, linkOk, linkCancel, onChange, onMsg, isActive })
     ed.refresh()  the buttons' state again      ed.reset()  link field closed, nothing pending */
(() => {
  function mount(o) {
    const { editor, bar, linkBar, linkUrl, linkOk, linkCancel } = o;
    const onChange = o.onChange || (() => {});
    const onMsg = o.onMsg || (() => {});
    const isActive = o.isActive || (() => true);
    let savedRange = null;

    const up = (node, test) => {
      let cur = node && node.nodeType === 3 ? node.parentElement : node;
      while (cur && cur !== editor) { if (test(cur)) return cur; cur = cur.parentElement; }
      return null;
    };
    const block = (node) => up(node, (el) => /^(H1|H2|H3|H4|H5|H6|LI|P|DIV)$/.test(el.tagName));
    const anchor = (node) => up(node, (el) => el.tagName === 'A');
    const inEditor = () => {
      const sel = window.getSelection();
      return !!(sel && sel.rangeCount && editor.contains(sel.anchorNode));
    };

    function refresh() {
      if (!isActive()) return;
      const inEd = inEditor();
      const sel = window.getSelection();
      const blk = inEd ? block(sel.anchorNode) : null;
      const heading = !!(blk && /^H[1-6]$/.test(blk.tagName));
      const state = {
        // a title is bold by itself: Negrito is not shown as on there
        bold: inEd && !heading && document.queryCommandState('bold'),
        italic: inEd && document.queryCommandState('italic'),
        underline: inEd && document.queryCommandState('underline'),
        heading,
        ordered: inEd && document.queryCommandState('insertOrderedList'),
        unordered: inEd && document.queryCommandState('insertUnorderedList'),
        link: !!(inEd && anchor(sel.anchorNode)) || !linkBar.hidden,
      };
      bar.querySelectorAll('[data-cmd]').forEach((b) => b.classList.toggle('active', !!state[b.dataset.cmd]));
    }

    function openLink() {
      const sel = window.getSelection();
      if (inEditor()) savedRange = sel.getRangeAt(0).cloneRange();
      else { savedRange = document.createRange(); savedRange.selectNodeContents(editor); savedRange.collapse(false); }
      const a = inEditor() ? anchor(sel.anchorNode) : null;
      linkUrl.value = a ? (a.dataset.url || a.getAttribute('href') || '') : '';
      linkBar.hidden = false;
      refresh();
      onChange();
      setTimeout(() => { linkUrl.focus(); linkUrl.select(); }, 10);
    }
    function restore() {
      editor.focus();
      if (savedRange) { const sel = window.getSelection(); sel.removeAllRanges(); sel.addRange(savedRange); }
    }
    function closeLink(back) {
      linkBar.hidden = true;
      if (back) restore();
      savedRange = null;
      refresh();
      onChange();
    }
    function applyLink() {
      const url = window.noteFormat.safeHttpUrl(linkUrl.value.trim());
      if (!url) { onMsg('Use um link http:// ou https://'); linkUrl.focus(); return; }
      restore();
      const sel = window.getSelection();
      const existing = sel.rangeCount ? anchor(sel.getRangeAt(0).commonAncestorContainer) : null;
      if (existing && sel.isCollapsed) {
        existing.href = url; existing.dataset.url = url; existing.title = url;
      } else if (sel.rangeCount) {
        const range = sel.getRangeAt(0);
        const text = range.toString();
        const a = document.createElement('a');
        a.className = 'note-link';
        a.href = url; a.dataset.url = url; a.title = url;
        a.textContent = text.trim() ? text : url;
        range.deleteContents();
        range.insertNode(a);
        const after = document.createRange();
        after.setStartAfter(a);
        after.collapse(true);
        sel.removeAllRanges();
        sel.addRange(after);
      }
      savedRange = null;
      linkBar.hidden = true;
      refresh();
      onChange();
    }

    function run(cmd) {
      if (!inEditor()) editor.focus();
      if (cmd === 'link') { if (linkBar.hidden) openLink(); else closeLink(true); return; }
      if (cmd === 'heading') {
        const sel = window.getSelection();
        const blk = sel ? block(sel.anchorNode) : null;
        document.execCommand('formatBlock', false, blk && /^H[1-6]$/.test(blk.tagName) ? 'p' : 'h3');
      } else {
        document.execCommand({ bold: 'bold', italic: 'italic', underline: 'underline', ordered: 'insertOrderedList', unordered: 'insertUnorderedList' }[cmd]);
      }
      refresh();
      onChange();
    }

    // the buttons never take the focus away from the text
    bar.addEventListener('mousedown', (e) => {
      const b = e.target.closest('[data-cmd]');
      if (!b) return;
      e.preventDefault();
      run(b.dataset.cmd);
    });
    linkOk.addEventListener('mousedown', (e) => e.preventDefault());
    linkCancel.addEventListener('mousedown', (e) => e.preventDefault());
    linkOk.addEventListener('click', applyLink);
    linkCancel.addEventListener('click', () => closeLink(true));
    linkUrl.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' && e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Enter') applyLink(); else closeLink(true);
    });

    // only plain text comes in when pasting (nothing from a web page's HTML)
    editor.addEventListener('paste', (e) => {
      e.preventDefault();
      document.execCommand('insertText', false, (e.clipboardData || window.clipboardData)?.getData('text/plain') || '');
    });
    editor.addEventListener('click', (e) => { if (e.target.closest('a')) e.preventDefault(); });
    editor.addEventListener('input', () => { refresh(); onChange(); });
    editor.addEventListener('keyup', refresh);
    editor.addEventListener('mouseup', refresh);
    document.addEventListener('selectionchange', refresh);
    editor.addEventListener('keydown', (e) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const cmd = { b: 'bold', i: 'italic', u: 'underline', k: 'link' }[e.key.toLowerCase()];
      if (cmd) { e.preventDefault(); run(cmd); }
    });

    return {
      refresh,
      reset() { savedRange = null; linkBar.hidden = true; },
      linkOpen: () => !linkBar.hidden,
      closeLink,
    };
  }
  window.noteEditor = { mount };
})();

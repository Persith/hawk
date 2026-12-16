/* Spelling suggestions for a text box in Hawk's windows (reply, WhatsApp).
   Click a misspelled (red-underlined) word -> suggestions above it -> click one to replace it.
   api: { checkAt(x, y), onSpell(fn), replaceWord(text) } from the window's preload (main.js does the work). */
(function (root) {
  function attachSpelling(input, api) {
    const pop = document.createElement('div');
    pop.className = 'spell-pop';
    pop.hidden = true;
    document.body.append(pop);
    const hide = () => { pop.hidden = true; };

    // a plain click (no text selected) on the box: ask about the word under the pointer
    input.addEventListener('mouseup', (e) => {
      if (e.button !== 0 || input.selectionStart !== input.selectionEnd) { hide(); return; }
      api.checkAt(e.clientX, e.clientY);
    });
    api.onSpell(({ word, suggestions, x, y }) => {
      if (!word || document.activeElement !== input) { hide(); return; } // spelled right, or another box
      const label = document.createElement('span');
      label.textContent = suggestions.length ? 'Corrigir para' : 'Sem sugestões';
      pop.replaceChildren(label, ...suggestions.map((s) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = s;
        // keep the focus (and the selected word) in the text box, or the replacement has nothing to act on
        b.addEventListener('mousedown', (ev) => ev.preventDefault());
        b.addEventListener('click', () => { api.replaceWord(s); hide(); });
        return b;
      }));
      pop.hidden = false;
      // above the word, kept inside the window
      const r = pop.getBoundingClientRect();
      pop.style.left = `${Math.max(8, Math.min(x - 16, window.innerWidth - r.width - 8))}px`;
      pop.style.top = `${Math.max(8, y - r.height - 12)}px`;
    });
    input.addEventListener('input', hide);
    input.addEventListener('scroll', hide);
    document.addEventListener('mousedown', (e) => { if (!pop.contains(e.target) && e.target !== input) hide(); });
    return { isOpen: () => !pop.hidden, hide };
  }
  root.attachSpelling = attachSpelling;
})(this);

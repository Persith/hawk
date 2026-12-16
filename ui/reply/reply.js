/* Reply window: Claude's last answer + a box to send the next task to the same session. */
(() => {
  const $ = (id) => document.getElementById(id);
  const input = $('input');
  const send = $('send');
  const hint = $('hint');
  let ready = false;
  let sending = false;

  // Small Markdown subset for Claude's answers. The text is HTML-escaped first, so only the tags
  // added here can appear: code blocks, inline code, bold, italics, headings, lists, links as text.
  function markdown(src) {
    const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    const inline = (s) => esc(s)
      .replace(/`([^`]+)`/g, '<code>$1</code>')
      .replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>')
      .replace(/(^|[^*])\*([^*\s][^*]*)\*/g, '$1<i>$2</i>')
      .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<u title="$2">$1</u>');
    const out = [];
    let list = null;
    const closeList = () => { if (list) { out.push(`</${list}>`); list = null; } };
    const blocks = String(src || '').replace(/\r\n/g, '\n').split(/^```[^\n]*\n([\s\S]*?)^```\s*$/m);
    blocks.forEach((part, i) => {
      if (i % 2 === 1) { closeList(); out.push(`<pre><code>${esc(part.replace(/\n$/, ''))}</code></pre>`); return; }
      part.split('\n').forEach((line) => {
        let m;
        if ((m = /^(#{1,4})\s+(.*)$/.exec(line))) { closeList(); out.push(`<h${m[1].length + 1}>${inline(m[2])}</h${m[1].length + 1}>`); }
        else if ((m = /^\s*[-*]\s+(.*)$/.exec(line))) { if (list !== 'ul') { closeList(); list = 'ul'; out.push('<ul>'); } out.push(`<li>${inline(m[1])}</li>`); }
        else if ((m = /^\s*\d+[.)]\s+(.*)$/.exec(line))) { if (list !== 'ol') { closeList(); list = 'ol'; out.push('<ol>'); } out.push(`<li>${inline(m[1])}</li>`); }
        else if (!line.trim()) { closeList(); }
        else { closeList(); out.push(`<p>${inline(line)}</p>`); }
      });
    });
    closeList();
    return out.join('');
  }

  let agent = 'Claude'; // 'Claude' | 'Codex' (the GPT Codex card)
  function setReady(on) {
    ready = on;
    input.disabled = !on || sending;
    send.disabled = !on || sending;
    input.placeholder = on ? `Próxima tarefa para o ${agent}…` : 'Esta sessão não está mais esperando resposta pelo Hawk.';
    hint.textContent = on ? 'Ctrl+Enter envia · Esc fecha' : `Continue pelo ${agent === 'Codex' ? 'Codex' : 'Claude Code'} (ou ele já recebeu outra mensagem).`;
  }

  async function load() {
    const t = await window.reply.get();
    if (!t) { window.reply.close(); return; }
    const isAg = t.source === 'antigravity';
    const isCodex = t.source === 'codex';
    agent = isCodex ? 'Codex' : 'Claude';
    document.querySelector('.logo').src = `../renderer/icons/${isAg ? 'antigravity.png' : isCodex ? 'chatgpt.svg' : 'claude.svg'}`;
    $('form').hidden = isAg; // read only: Hawk can't send Antigravity the next task
    $('project').textContent = isAg ? 'Antigravity' : isCodex ? 'Codex' : 'Claude'; // only the app, never the session's folder name
    $('prompt').textContent = t.prompt ? `“${t.prompt.split('\n')[0]}”` : '';
    $('answer').innerHTML = markdown(t.message || '(sem texto na última resposta)');
    $('answer').scrollTop = 0;
    sending = false;
    setReady(!!t.ready);
    if (t.ready) input.focus();
  }

  $('form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text || !ready || sending) return;
    sending = true;
    setReady(ready);
    const ok = await window.reply.send(text);
    if (ok) { input.value = ''; window.reply.close(); return; }
    sending = false;
    setReady(false);
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); $('form').requestSubmit(); }
  });
  // spelling: click a misspelled word -> suggestions (src/shared/spell.js)
  const spell = attachSpelling(input, window.reply);

  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (spell.isOpen()) { spell.hide(); return; } // Esc closes the suggestions first, then the window
    window.reply.close();
  });
  $('close').addEventListener('click', () => window.reply.close());

  window.reply.onLoad(load);
  window.reply.onState((s) => { if (!sending) setReady(!!s.ready); });
  load();
})();

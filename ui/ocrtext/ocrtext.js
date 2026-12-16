/* The full text of one the Coletor de texto read (src-tauri/src/ocr.rs): it can be selected, or copied whole
   (the button says "Copiado" for a moment). Fechar, the X or Esc closes the window. */
const $ = (id) => document.getElementById(id);
const COPY = 'Copiar';
let copyTimer = null;

function show(text) {
  const t = String(text || '');
  $('text').textContent = t;
  const lines = t.split(/\r?\n/).length;
  $('meta').textContent = `${lines} ${lines === 1 ? 'linha' : 'linhas'} · ${t.length} caracteres · selecione um trecho ou copie tudo`;
  $('copy').textContent = COPY;
  $('copy').classList.remove('done');
}

$('copy').addEventListener('click', async () => {
  const ok = await ocrText.copy().catch(() => false);
  $('copy').textContent = ok ? 'Copiado ✓' : 'Não deu para copiar';
  $('copy').classList.toggle('done', !!ok);
  clearTimeout(copyTimer);
  copyTimer = setTimeout(() => { $('copy').textContent = COPY; $('copy').classList.remove('done'); }, 2000);
});
$('close').addEventListener('click', () => ocrText.close());
$('closeBtn').addEventListener('click', () => ocrText.close());
window.addEventListener('keydown', (e) => { if (e.key === 'Escape') ocrText.close(); });

ocrText.onText(show);
ocrText.text().then(show);

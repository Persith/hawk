/* WhatsApp window (src/whatsapp): the background bridge banner and "Segundo plano" pill. */
// ---- the background bridge: banner + "Segundo plano" pill
const BANNERS = {
  closed: { text: 'O WhatsApp está fechado. Ao enviar, o Hawk abre ele em segundo plano.', btn: 'Abrir agora', act: () => window.wa.launch(false) },
  noport: { text: 'O WhatsApp foi aberto sem o Hawk, então o envio em segundo plano está desligado. Reinicie o WhatsApp uma vez para ligar.', btn: 'Reiniciar o WhatsApp', act: () => window.wa.launch(true) },
  starting: { text: 'Abrindo o WhatsApp em segundo plano…' },
  loggedout: { text: 'O WhatsApp ainda está carregando (ou não está conectado). Enquanto isso, o envio abre o WhatsApp para você apertar Enter.' },
  broken: { text: 'O WhatsApp mudou numa atualização e o Hawk não consegue mais ler nem enviar por ele com segurança. O envio em segundo plano está pausado até o Hawk ser atualizado; enquanto isso, "Abrir no WhatsApp" continua funcionando (você aperta Enter lá).', kind: 'danger' },
};
function setBridge(s) {
  const was = live();
  bridge = s || { state: 'off' };
  if (live() && !was) { loadDirectory(); if (target) loadLast(target); } // came up: WhatsApp contacts join the search
  if (!live() && was) { dir = null; render(); } // went down: only Hawk's own contacts
  const b = BANNERS[bridge.state];
  $('banner').hidden = !b;
  $('bgPill').hidden = !live();
  $('subtitle').textContent = live() ? 'Escolha a conversa, escreva e envie: o Hawk manda pelo WhatsApp' : 'Escolha o contato, escreva e abra no WhatsApp para enviar';
  if (b) {
    $('banner').className = `banner${b.kind ? ` ${b.kind}` : ''}`;
    $('bannerText').textContent = b.text;
    $('bannerBtn').hidden = !b.btn;
    $('bannerBtn').textContent = b.btn || '';
    $('bannerBtn').onclick = b.act || null;
  }
  setHint();
  renderSug();
}
window.wa.onBridge(setBridge);

(() => {
  const api = window.linuxOnboarding;
  if (!api) return;
  const $ = (id) => document.getElementById(id);

  let currentOk = false;

  const DESKTOP_NAMES = {
    gnome: 'GNOME',
    kde: 'KDE Plasma',
    cinnamon: 'Cinnamon',
    xfce: 'XFCE',
    mate: 'MATE',
    sway: 'Sway',
    hyprland: 'Hyprland',
    cosmic: 'COSMIC',
    outro: 'Linux',
  };

  function msg(text) {
    const el = $('feedback');
    el.hidden = !text;
    el.textContent = text || '';
  }

  function renderVerify(v) {
    if (!v) return;
    currentOk = !!v.ok;
    const badge = $('verifyBadge');
    badge.className = 'badge ' + (v.ok ? 'ok' : 'fail');
    badge.textContent = v.ok ? `✓ Funcionando (${v.method || 'ok'})` : `✗ Não confirmado (${v.method || 'erro'})`;
    let reason = v.reason || '';
    if (v.geometry && Array.isArray(v.geometry.expected)) {
      const exp = `${v.geometry.expected[2]}×${v.geometry.expected[3]} em (${v.geometry.expected[0]}, ${v.geometry.expected[1]})`;
      const act = Array.isArray(v.geometry.actual)
        ? `${v.geometry.actual[2]}×${v.geometry.actual[3]} em (${v.geometry.actual[0]}, ${v.geometry.actual[1]})`
        : 'indisponível';
      reason += ` [Geometria: ${v.geometry.ok ? 'OK' : 'divergente'} · real ${act} / esperado ${exp}]`;
    }
    $('verifyReason').textContent = reason;
  }

  async function init() {
    const info = await api.platformInfo();
    const dName = DESKTOP_NAMES[info.desktop] || info.desktop;
    const ver = info.version ? ` ${info.version}` : '';
    const sess = info.xwayland ? 'Wayland (modo compatível XWayland)' : info.session === 'wayland' ? 'Wayland' : 'X11';
    $('envDetected').textContent = `Você está no ${dName}${ver} com ${sess}`;

    $('secGnome').hidden = !(info.desktop === 'gnome' && (info.rawWayland || info.session === 'wayland'));
    $('secKde').hidden = info.desktop !== 'kde';
    $('secX11').hidden = !(info.session === 'x11' && !info.xwayland && ['xfce', 'cinnamon', 'mate', 'gnome', 'kde'].includes(info.desktop));

    const layerOk = !!(info.features && info.features.layerShell);
    const needWlRule = (info.desktop === 'sway' || info.desktop === 'hyprland') && !layerOk;
    $('secWlroots').hidden = !needWlRule;
    if (needWlRule) {
      const hypr = info.desktop === 'hyprland';
      $('wlConfigPath').textContent = hypr ? '~/.config/hypr/hyprland.conf' : '~/.config/sway/config';
      $('wlRuleSnippet').textContent = hypr
        ? 'windowrulev2 = pin, class:^(hawk)$'
        : 'for_window [app_id="hawk"] floating enable, sticky enable';
    }

    const portalKeys = !!(info.features && info.features.portalGlobalShortcuts);
    if (info.session === 'wayland' && !portalKeys) {
      $('secWaylandKeys').hidden = false;
      $('gnomeKeysRow').hidden = info.desktop !== 'gnome';
      $('manualKeysBox').hidden = info.desktop === 'gnome';
      if (info.desktop !== 'gnome') {
        $('manualKeysText').textContent = [
          'Ctrl+Alt+H  -> hawk --acao toggle',
          'Ctrl+Alt+K  -> hawk --acao play',
          'Ctrl+Alt+J  -> hawk --acao prev',
          'Ctrl+Alt+L  -> hawk --acao next',
          'Ctrl+Alt+M  -> hawk --acao mic',
          'Ctrl+Alt+B  -> hawk --acao bt',
          'Ctrl+Alt+P  -> hawk --acao timer',
          'Ctrl+Alt+N  -> hawk --acao notes',
          'Ctrl+Alt+C  -> hawk --acao picker',
          'Ctrl+Alt+T  -> hawk --acao ocr',
          'Ctrl+Alt+S  -> hawk --acao shot',
        ].join('\n');
      }
    }

    $('secUdev').hidden = !(info.features && info.features.udevDonglePermissionNeeded);
    $('secWaylandShot').hidden = info.session !== 'wayland';

    renderVerify(info.onTop || (await api.verify()));
  }

  $('btnMin').addEventListener('click', () => api.minimize());
  $('btnClose').addEventListener('click', () => {
    if (!currentOk && !confirm('O notch ainda não foi confirmado no topo. Lembrar na próxima abertura?')) {
      api.confirmVisual(false).finally(() => api.close());
      return;
    }
    api.close();
  });

  $('btnVerify').addEventListener('click', async () => {
    const res = await api.verify();
    renderVerify(res);
    if (res && res.ok) msg('Verificação confirmada!');
  });

  $('btnGnomeInstall').addEventListener('click', async () => {
    const r = await api.gnomeInstall();
    msg(r && r.ok ? 'Extensão instalada em ~/.local/share/gnome-shell/extensions/. Saia e entre de novo na sessão para ativá-la.' : (r && r.error) || 'Erro ao instalar extensão.');
  });

  $('btnGnomeLogout').addEventListener('click', () => {
    if (confirm('Isso vai encerrar sua sessão atual do GNOME para carregar a extensão. Salve arquivos abertos antes. Continuar?')) {
      api.gnomeLogout();
    }
  });

  $('btnGnomeExtApp').addEventListener('click', () => api.gnomeExtApp());
  $('btnGnomeTray').addEventListener('click', () => api.gnomeAppIndicator());
  $('btnGnomeXwayland').addEventListener('click', () => {
    if (confirm('Reiniciar o Hawk no modo compatível XWayland?')) api.gnomeXwayland(false);
  });

  $('btnKdeRule').addEventListener('click', async () => {
    const r = await api.kdeRule();
    msg(r && r.ok ? 'Regra do KWin aplicada e recarregada!' : (r && r.error) || 'Não foi possível criar a regra.');
    renderVerify(await api.verify());
  });
  $('btnKdeOpen').addEventListener('click', () => api.kdeOpen());
  $('btnX11Wm').addEventListener('click', () => api.x11Wm());

  $('btnInstallGnomeKeys').addEventListener('click', async () => {
    const r = await api.gnomeShortcuts();
    msg(r && r.ok ? 'Atalhos personalizados gravados no GNOME!' : (r && r.error) || 'Falha ao gravar atalhos.');
  });

  $('btnUdevInstall').addEventListener('click', async () => {
    const r = await api.udevInstall();
    msg(r && r.ok ? 'Regra udev 70-hawk.rules instalada!' : (r && r.error) || 'Falha ao instalar permissões udev.');
    if (r && r.ok) await init();
  });

  $('btnCopyWl').addEventListener('click', () => {
    navigator.clipboard.writeText($('wlRuleSnippet').textContent).then(() => msg('Linha copiada!'));
  });
  $('btnCopyKeys').addEventListener('click', () => {
    navigator.clipboard.writeText($('manualKeysText').textContent).then(() => msg('Comandos copiados!'));
  });

  $('btnConfirmYes').addEventListener('click', async () => {
    await api.confirmVisual(true);
    const v = await api.verify();
    renderVerify(v);
    if (v && v.ok) api.close();
    else msg('Confirmação visual salva.');
  });

  $('btnConfirmNo').addEventListener('click', async () => {
    await api.confirmVisual(false);
    msg('Anotado. Tente uma das opções acima para o seu ambiente.');
  });

  init();
})();

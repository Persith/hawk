/* Compartilhamento de Mouse — Frontend Controller (Pure JS, window.kvm bridge) */
(function () {
  'use strict';

  const $ = (id) => document.getElementById(id);

  const state = {
    os: 'windows',
    pcId: '',
    pcName: 'Hawk-PC',
    defaultPcName: 'Hawk-PC',
    hidden: false,
    clipboard: true,
    clipboardNotice: '',
    screenShare: true,
    compatStatus: null,
    connectIp: { principal: null, porta: 53341, outros: [] },
    firewall: { estado: 'faltando', detalhe: '' },
    tcpPort: 53341,
    edge: { monitorId: '', side: 'right' },
    monitors: [],
    paired: [],
    tempPeers: [],
    reconnecting: null,
    activeSession: null,
    controlState: 'idle',
    incomingPair: null,
    outgoingPair: null,
    screenRequest: null,
    transfers: [],
    clipNotice: '',
    editingName: false,
    unpairTarget: null,
    editIpTarget: null,
    connectingPcId: null,
    connectError: '',
    toastTimer: null,
    probeTimer: null,
  };

  function showToast(msg, durationMs) {
    if (!msg) return;
    const el = $('toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    if (state.toastTimer) clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => {
      el.classList.add('hidden');
    }, durationMs || 3400);
  }

  function formatPairCode(code) {
    const clean = String(code || '000000').replace(/\D/g, '').padStart(6, '0').slice(0, 6);
    return clean.slice(0, 3) + ' ' + clean.slice(3, 6);
  }

  function parseIpAndPort(raw) {
    const txt = String(raw || '').trim();
    if (!txt) {
      return { ok: false, error: 'Informe o IP do outro computador.' };
    }
    let ipPart = txt;
    let portPart = 53341;
    const colonIdx = txt.indexOf(':');
    if (colonIdx !== -1) {
      ipPart = txt.slice(0, colonIdx).trim();
      const portStr = txt.slice(colonIdx + 1).trim();
      if (!/^\d+$/.test(portStr)) {
        return { ok: false, error: 'Porta inválida. Use um número entre 1 e 65535.' };
      }
      portPart = Number(portStr);
      if (portPart < 1 || portPart > 65535) {
        return { ok: false, error: 'Porta fora do intervalo válido (1–65535).' };
      }
    }
    const octets = ipPart.split('.');
    if (octets.length !== 4 || octets.some((o) => !/^\d{1,3}$/.test(o) || Number(o) > 255)) {
      return { ok: false, error: 'Endereço IPv4 inválido. Exemplo: 192.168.1.50' };
    }
    return { ok: true, ip: octets.map((o) => String(Number(o))).join('.'), port: portPart };
  }

  function formatPeerEndpoint(ip, port) {
    if (!ip) return 'Sem IP';
    const p = Number(port) || 53341;
    return p !== 53341 ? ip + ':' + p : ip;
  }

  function statusLabelPt(st) {
    switch (st) {
      case 'controlling':
        return 'Controlando';
      case 'controlled':
        return 'Sendo controlado';
      case 'connected':
        return 'Conectado';
      case 'reconnecting':
        return 'Reconectando';
      case 'online':
        return 'Online';
      default:
        return 'Offline';
    }
  }

  function applyState(payload) {
    if (!payload || typeof payload !== 'object') return;
    if (typeof payload.os === 'string') state.os = payload.os;
    if (typeof payload.pcId === 'string') state.pcId = payload.pcId;
    if (typeof payload.pcName === 'string') state.pcName = payload.pcName;
    if (typeof payload.defaultPcName === 'string') state.defaultPcName = payload.defaultPcName;
    if (typeof payload.hidden === 'boolean') state.hidden = payload.hidden;
    if (typeof payload.clipboard === 'boolean') state.clipboard = payload.clipboard;
    state.clipboardNotice = typeof payload.clipboardNotice === 'string' ? payload.clipboardNotice : '';
    if (typeof payload.screenShare === 'boolean') state.screenShare = payload.screenShare;
    state.compatStatus = payload.compatStatus && typeof payload.compatStatus === 'object' ? payload.compatStatus : null;
    if (typeof payload.tcpPort === 'number') state.tcpPort = payload.tcpPort;
    if (payload.connectIp && typeof payload.connectIp === 'object') {
      state.connectIp = {
        principal: payload.connectIp.principal || null,
        porta: Number(payload.connectIp.porta) || 0,
        outros: Array.isArray(payload.connectIp.outros) ? payload.connectIp.outros : [],
      };
    }
    if (payload.firewall && typeof payload.firewall === 'object') {
      state.firewall = {
        estado: payload.firewall.estado || 'faltando',
        detalhe: payload.firewall.detalhe || '',
      };
    }
    if (payload.edge && typeof payload.edge === 'object') {
      state.edge = {
        monitorId: payload.edge.monitorId || '',
        side: payload.edge.side || 'right',
      };
    }
    if (Array.isArray(payload.monitors)) state.monitors = payload.monitors;
    if (Array.isArray(payload.paired)) state.paired = payload.paired;
    if (Array.isArray(payload.tempPeers)) state.tempPeers = payload.tempPeers;
    if (Array.isArray(payload.transfers)) state.transfers = payload.transfers;
    state.reconnecting = payload.reconnecting || null;
    state.activeSession = payload.activeSession || null;
    state.controlState = payload.controlState || 'idle';
    state.incomingPair = payload.incomingPair || null;
    state.outgoingPair = payload.outgoingPair || null;
    state.screenRequest = payload.screenRequest || null;

    if (state.activeSession) {
      state.connectingPcId = null;
      state.connectError = '';
    }

    renderAll();
  }

  function renderAll() {
    renderPlatformCopy();
    renderHeader();
    renderConnectIp();
    renderFirewallBanner();
    renderReconnectBanner();
    renderConnectErrorBanner();
    renderTempPeersList();
    renderPairedList();
    renderTransfersList();
    renderMonitorMap();
    renderPairingModals();
    renderScreenRequestModal();
  }

  function renderPlatformCopy() {
    const isLinux = state.os === 'linux';
    const noteEl = $('clipboard-wayland-note');
    if (noteEl) {
      if (state.clipboardNotice) {
        noteEl.textContent = state.clipboardNotice;
        noteEl.classList.remove('hidden');
      } else {
        noteEl.textContent = '';
        noteEl.classList.add('hidden');
      }
    }

    const compatCard = $('compat-mode-card');
    if (compatCard) {
      if (isLinux && state.compatStatus) {
        compatCard.classList.remove('hidden');
        const chk = $('toggle-compat-mode');
        if (chk) chk.checked = !!state.compatStatus.enabled;
        const badge = $('compat-mode-badge');
        if (badge) {
          const backendNames = {
            'x11': 'Backend ativo: X11 (nativo)',
            'wayland-portal': 'Backend ativo: Wayland Portais (InputCapture + RemoteDesktop)',
            'compat-evdev': 'Backend ativo: Modo de compatibilidade (evdev/uinput)',
          };
          const activeLabel = backendNames[state.compatStatus.backend] || ('Backend ativo: ' + state.compatStatus.backend);
          const uinputState = state.compatStatus.uinputReady ? 'permissão /dev/uinput OK' : 'sem permissão global udev';
          badge.textContent = activeLabel + ' • ' + uinputState;
        }
        const persistBox = $('compat-udev-persist-box');
        if (persistBox) {
          const showRemove = !state.compatStatus.enabled && !!state.compatStatus.udevInstalled;
          persistBox.classList.toggle('hidden', !showRemove);
        }
      } else {
        compatCard.classList.add('hidden');
      }
    }

    if (!isLinux) return;

    const tipEl = $('keyboard-tip-text');
    if (tipEl && tipEl.dataset.linuxApplied !== '1') {
      tipEl.dataset.linuxApplied = '1';
      tipEl.innerHTML =
        '<strong>Teclado e arquivos:</strong> clique numa janela para focá-la antes de digitar. No Linux, use copiar e colar (<kbd>Ctrl+C</kbd> / <kbd>Ctrl+V</kbd>) para mandar arquivos (arrastar do Windows → Linux salva em <code>Downloads/Hawk</code>).';
    }

    const storageEl = $('about-storage-desc');
    if (storageEl && storageEl.dataset.linuxApplied !== '1') {
      storageEl.dataset.linuxApplied = '1';
      storageEl.innerHTML =
        'Em <strong>Só desta vez</strong>, o acesso vale apenas na sessão atual e desaparece ao desconectar ou fechar o Hawk. Em <strong>Salvar conexão</strong>, o computador e a chave ficam guardados de forma segura no cofre do sistema (libsecret) ou em armazenamento local cifrado para reconectar com um clique.';
    }

    const inputTitle = $('about-input-title');
    const inputDesc = $('about-input-desc');
    if (inputTitle && inputDesc && inputDesc.dataset.linuxApplied !== '1') {
      inputTitle.textContent = '4. Um mouse só, prioridade do dono e sessões Wayland/X11';
      inputDesc.dataset.linuxApplied = '1';
      inputDesc.innerHTML =
        'Ao cruzar a borda, o cursor some neste computador e passa a mover o cursor real do outro PC. Se o dono do outro PC mexer no mouse ou teclado dele, o controle remoto pausa na hora e só retoma depois de <strong>1,5 s</strong> parado. No Linux, o Hawk usa <strong>X11</strong> ou os <strong>portais Wayland</strong> nativos (ou o <strong>Modo de compatibilidade</strong> em compositors sem portais).';
    }

    const filesDesc = $('about-files-desc');
    if (filesDesc && filesDesc.dataset.linuxApplied !== '1') {
      filesDesc.dataset.linuxApplied = '1';
      filesDesc.innerHTML =
        'Copiar/colar (<kbd>Ctrl+C</kbd> / <kbd>Ctrl+V</kbd>) sincroniza textos até <strong>10 MB</strong> e baixa arquivos recebidos para cache/gerenciador de arquivos; arquivos arrastados do Windows para o Linux são salvos em <code>~/Downloads/Hawk</code>. Todo o tráfego usa ChaCha20-Poly1305 com chave X25519; pressione <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Esc</kbd> para soltar o controle na hora.';
    }
  }

  function renderHeader() {
    if (!state.editingName) {
      $('pc-name-label').textContent = state.pcName || state.defaultPcName || 'Hawk-PC';
    }
    if ($('toggle-hidden')) {
      $('toggle-hidden').checked = !!state.hidden;
    }
    if ($('toggle-clipboard')) {
      $('toggle-clipboard').checked = !!state.clipboard;
    }
    if ($('toggle-screen-share')) {
      $('toggle-screen-share').checked = !!state.screenShare;
    }

    const badge = $('status-badge');
    badge.className = 'status-badge';
    if (state.activeSession) {
      const peerName = state.activeSession.name || 'Outro PC';
      if (state.controlState === 'controlling') {
        badge.classList.add('controlling');
        badge.textContent = 'Controlando ' + peerName;
      } else if (state.controlState === 'controlled') {
        badge.classList.add('controlled');
        badge.textContent = 'Sendo controlado por ' + peerName;
      } else {
        badge.classList.add('connected');
        badge.textContent = 'Conectado a ' + peerName;
      }
    } else if (state.reconnecting && state.reconnecting.name) {
      badge.classList.add('active');
      badge.textContent = 'Reconectando…';
    } else if (state.hidden) {
      badge.classList.add('hidden-mode');
      badge.textContent = 'Oculto na rede';
    } else {
      badge.classList.add('active');
      badge.textContent = 'Ativo na rede';
    }
  }

  function renderConnectIp() {
    const valEl = $('local-ip-value');
    const noteEl = $('local-port-note');
    const copyBtn = $('btn-copy-ip');
    const detailsEl = $('other-ips-details');
    const listEl = $('other-ips-list');
    if (!valEl) return;

    const info = state.connectIp || { principal: null, porta: 53341, outros: [] };
    const porta = Number(info.porta) || Number(state.tcpPort) || 53341;

    if (info.principal) {
      valEl.textContent = porta !== 53341 ? info.principal + ':' + porta : info.principal;
      valEl.classList.remove('muted');
      if (copyBtn) copyBtn.disabled = false;
    } else {
      valEl.textContent = 'Nenhum IP de rede encontrado';
      valEl.classList.add('muted');
      if (copyBtn) copyBtn.disabled = true;
    }

    if (noteEl) {
      noteEl.textContent = 'Porta TCP ' + porta;
    }

    if (detailsEl && listEl) {
      const outros = Array.isArray(info.outros) ? info.outros : [];
      listEl.innerHTML = '';
      if (outros.length === 0) {
        detailsEl.classList.add('hidden');
      } else {
        detailsEl.classList.remove('hidden');
        outros.forEach((ip) => {
          const row = document.createElement('div');
          row.className = 'other-ip-item';
          const text = document.createElement('span');
          text.className = 'other-ip-text';
          text.textContent = porta !== 53341 ? ip + ':' + porta : ip;
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.className = 'btn-link-sm';
          btn.textContent = 'Copiar';
          btn.addEventListener('click', () => copyTextIp(text.textContent));
          row.appendChild(text);
          row.appendChild(btn);
          listEl.appendChild(row);
        });
      }
    }
  }

  function copyTextIp(text) {
    if (!text) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        () => showToast('IP copiado: ' + text),
        () => showToast('Não foi possível copiar o IP')
      );
    }
  }

  function renderFirewallBanner() {
    const fwBanner = $('firewall-banner');
    const missingBox = $('firewall-warn-missing');
    const blockedBox = $('firewall-warn-blocked');
    const aboutFwBtn = $('btn-about-firewall');
    if (!fwBanner) return;

    const estado = (state.firewall && state.firewall.estado) || 'faltando';
    const isLinux = state.os === 'linux';
    const missingCopy = $('firewall-missing-copy');
    const blockedCopy = $('firewall-blocked-copy');
    const blockedSteps = $('firewall-blocked-steps');
    if (missingCopy) {
      missingCopy.textContent = isLinux
        ? 'O firewall (ufw / firewalld) ainda não libera a porta TCP 53341–53345 neste PC. Sem isso, o outro PC não consegue conectar aqui.'
        : 'O Firewall do Windows ainda não libera o Hawk neste PC. Sem isso, o outro PC não consegue conectar aqui.';
    }
    if (blockedCopy && isLinux) {
      blockedCopy.innerHTML =
        '<strong>O firewall do Linux está bloqueando as portas do Hawk.</strong> Clique em "Liberar no Firewall" para autorizar TCP 53341–53345.';
    }
    if (blockedSteps) {
      blockedSteps.classList.toggle('hidden', isLinux);
    }
    if (aboutFwBtn) {
      if (isLinux) {
        aboutFwBtn.textContent = 'Liberar no Firewall (TCP 53341–53345)';
      } else {
        aboutFwBtn.textContent =
          estado === 'bloqueado' ? 'Abrir o Firewall do Windows' : 'Liberar no Firewall do Windows';
      }
    }

    // the reason found by the check (rule missing, unchecked, another Hawk folder, firewall unavailable...)
    const detail = $('firewall-detail');
    if (detail) detail.textContent = (state.firewall && state.firewall.detalhe) || '';

    // while the banner is up, check again every 5 s: the rule may be created a moment later or fixed by hand in Windows
    if (estado !== 'ok' && !state.firewallTimer) {
      state.firewallTimer = setInterval(() => {
        window.kvm.state().then(applyState).catch(() => {});
      }, 5000);
    } else if (estado === 'ok' && state.firewallTimer) {
      clearInterval(state.firewallTimer);
      state.firewallTimer = null;
    }

    if (estado === 'ok') {
      fwBanner.classList.add('hidden');
      if (missingBox) missingBox.classList.add('hidden');
      if (blockedBox) blockedBox.classList.add('hidden');
      return;
    }

    fwBanner.classList.remove('hidden');
    if (estado === 'bloqueado') {
      if (missingBox) missingBox.classList.add('hidden');
      if (blockedBox) blockedBox.classList.remove('hidden');
    } else {
      if (blockedBox) blockedBox.classList.add('hidden');
      if (missingBox) missingBox.classList.remove('hidden');
    }
  }

  function renderReconnectBanner() {
    const banner = $('reconnect-banner');
    const label = $('reconnect-label');
    if (!banner || !label) return;
    if (state.reconnecting && state.reconnecting.pcId) {
      label.textContent = 'Reconectando com ' + (state.reconnecting.name || 'Outro PC') + '…';
      banner.classList.remove('hidden');
    } else {
      banner.classList.add('hidden');
    }
  }

  function renderConnectErrorBanner() {
    const banner = $('connect-error-banner');
    const textEl = $('connect-error-text');
    if (!banner || !textEl) return;
    if (state.connectError) {
      textEl.textContent = state.connectError;
      banner.classList.remove('hidden');
    } else {
      banner.classList.add('hidden');
    }
  }

  function buildPeerCard(item, isTemporary) {
    const st = item.status || 'offline';
    const isConnected = st === 'connected' || st === 'controlling' || st === 'controlled';
    const otherConnected = !!(state.activeSession && state.activeSession.pcId !== item.pcId);
    const isPendingConnect = state.connectingPcId === item.pcId;

    const card = document.createElement('div');
    card.className = 'peer-card' + (isConnected ? ' connected-card' : '');

    const top = document.createElement('div');
    top.className = 'peer-top';

    const info = document.createElement('div');
    info.className = 'peer-info';
    const nameEl = document.createElement('div');
    nameEl.className = 'peer-name';
    nameEl.textContent = item.name || 'Computador';
    const metaEl = document.createElement('div');
    metaEl.className = 'peer-meta';
    metaEl.textContent = formatPeerEndpoint(item.lastIp, item.port);
    info.appendChild(nameEl);
    info.appendChild(metaEl);

    const tag = document.createElement('span');
    tag.className = 'peer-status-tag ' + st;
    tag.textContent = statusLabelPt(st);

    top.appendChild(info);
    top.appendChild(tag);

    const actions = document.createElement('div');
    actions.className = 'peer-actions';

    if (isConnected) {
      const discBtn = document.createElement('button');
      discBtn.type = 'button';
      discBtn.className = 'btn-secondary';
      discBtn.textContent = 'Desconectar';
      discBtn.addEventListener('click', async () => {
        try {
          await window.kvm.disconnect();
        } catch (e) {
          showToast(e.message || 'Erro ao desconectar');
        }
      });
      actions.appendChild(discBtn);
    } else {
      const connBtn = document.createElement('button');
      connBtn.type = 'button';
      connBtn.className = 'btn-primary';
      connBtn.textContent = isPendingConnect ? 'Conectando…' : 'Conectar';
      connBtn.disabled = !item.lastIp || isPendingConnect;
      connBtn.addEventListener('click', async () => {
        state.connectError = '';
        state.connectingPcId = item.pcId;
        renderConnectErrorBanner();
        renderTempPeersList();
        renderPairedList();
        try {
          const res = await window.kvm.connect(item.pcId);
          if (res && res.ok === false) {
            state.connectingPcId = null;
            state.connectError = res.error || 'Falha ao conectar';
            renderConnectErrorBanner();
            renderTempPeersList();
            renderPairedList();
          }
        } catch (e) {
          state.connectingPcId = null;
          state.connectError = e.message || 'Falha ao conectar';
          renderConnectErrorBanner();
          renderTempPeersList();
          renderPairedList();
        }
      });
      actions.appendChild(connBtn);
    }

    const editIpBtn = document.createElement('button');
    editIpBtn.type = 'button';
    editIpBtn.className = 'btn-secondary';
    editIpBtn.textContent = 'Editar IP';
    editIpBtn.addEventListener('click', () => openEditIpModal(item));
    actions.appendChild(editIpBtn);

    const viewBtn = document.createElement('button');
    viewBtn.type = 'button';
    viewBtn.className = 'btn-secondary';
    viewBtn.textContent = 'Ver tela';
    viewBtn.disabled = otherConnected || (!isConnected && !item.lastIp);
    viewBtn.addEventListener('click', async () => {
      viewBtn.disabled = true;
      const prevText = viewBtn.textContent;
      viewBtn.textContent = isConnected ? 'Abrindo…' : 'Conectando…';
      try {
        const res = await window.kvm.screenOpen(item.pcId);
        if (res && res.ok === false) {
          showToast(res.error || 'Não foi possível abrir a tela');
        }
      } catch (e) {
        showToast(e.message || 'Não foi possível abrir a tela');
      } finally {
        viewBtn.textContent = prevText;
        renderTempPeersList();
        renderPairedList();
      }
    });
    actions.appendChild(viewBtn);

    const removeBtn = document.createElement('button');
    removeBtn.type = 'button';
    removeBtn.className = 'btn-danger';
    removeBtn.textContent = 'Remover';
    removeBtn.addEventListener('click', () => openUnpairModal(item, isTemporary));
    actions.appendChild(removeBtn);

    card.appendChild(top);
    card.appendChild(actions);

    if (!isTemporary && item.screenTrusted) {
      const forgetRow = document.createElement('div');
      forgetRow.className = 'peer-forget-row';
      const forgetBtn = document.createElement('button');
      forgetBtn.type = 'button';
      forgetBtn.className = 'peer-forget-link';
      forgetBtn.textContent = 'Esquecer permissão de tela';
      forgetBtn.addEventListener('click', async () => {
        try {
          await window.kvm.screenForget(item.pcId);
          showToast('Permissão de tela removida');
        } catch (e) {
          showToast(e.message || 'Erro ao esquecer permissão');
        }
      });
      forgetRow.appendChild(forgetBtn);
      card.appendChild(forgetRow);
    }

    return card;
  }

  function renderTempPeersList() {
    const card = $('temp-peers-card');
    const listEl = $('temp-list');
    const pill = $('temp-count-pill');
    if (!card || !listEl) return;

    const items = Array.isArray(state.tempPeers) ? state.tempPeers : [];
    if (pill) pill.textContent = String(items.length);
    listEl.innerHTML = '';

    if (items.length === 0) {
      card.classList.add('hidden');
      return;
    }

    card.classList.remove('hidden');
    items.forEach((item) => {
      listEl.appendChild(buildPeerCard(item, true));
    });
  }

  function renderPairedList() {
    const listEl = $('paired-list');
    const emptyEl = $('paired-empty');
    $('paired-count-pill').textContent = String(state.paired.length);
    listEl.innerHTML = '';

    if (state.paired.length === 0) {
      listEl.classList.add('hidden');
      emptyEl.classList.remove('hidden');
      return;
    }

    emptyEl.classList.add('hidden');
    listEl.classList.remove('hidden');

    state.paired.forEach((item) => {
      listEl.appendChild(buildPeerCard(item, false));
    });
  }

  function formatBytesPt(bytes) {
    const n = Number(bytes) || 0;
    if (n < 1024) return n + ' B';
    const units = ['KB', 'MB', 'GB', 'TB'];
    let v = n / 1024;
    let u = 0;
    while (v >= 1024 && u < units.length - 1) {
      v /= 1024;
      u++;
    }
    return v.toFixed(1).replace('.', ',') + ' ' + units[u];
  }

  function renderTransfersList() {
    const listEl = $('transfers-list');
    const emptyEl = $('transfers-empty');
    const clearBtn = $('btn-clear-transfers');
    const countPill = $('transfers-count-pill');
    const clipPill = $('clip-notice-pill');
    if (!listEl || !emptyEl) return;

    if (clipPill) {
      if (state.clipNotice) {
        clipPill.textContent = state.clipNotice;
        clipPill.classList.remove('hidden');
      } else {
        clipPill.classList.add('hidden');
      }
    }

    const items = Array.isArray(state.transfers) ? state.transfers : [];
    countPill.textContent = String(items.length);
    const hasFinished = items.some((t) => t.state !== 'running');
    if (clearBtn) {
      clearBtn.classList.toggle('hidden', !hasFinished);
    }

    listEl.innerHTML = '';
    if (items.length === 0) {
      listEl.classList.add('hidden');
      emptyEl.classList.remove('hidden');
      return;
    }

    emptyEl.classList.add('hidden');
    listEl.classList.remove('hidden');

    items.forEach((t) => {
      const row = document.createElement('div');
      row.className = 'xfer-item';

      const top = document.createElement('div');
      top.className = 'xfer-top';

      const nameEl = document.createElement('span');
      nameEl.className = 'xfer-name';
      const arrow = t.dir === 'out' ? '↑ ' : '↓ ';
      nameEl.textContent = arrow + (t.name || 'Arquivo');
      nameEl.title = t.name || 'Arquivo';
      top.appendChild(nameEl);

      if (t.state === 'running') {
        const cancelBtn = document.createElement('button');
        cancelBtn.type = 'button';
        cancelBtn.className = 'xfer-cancel-btn';
        cancelBtn.textContent = 'Cancelar';
        cancelBtn.addEventListener('click', () => {
          if (window.kvm.cancelTransfer) {
            window.kvm.cancelTransfer(t.id);
          }
        });
        top.appendChild(cancelBtn);
      }

      const track = document.createElement('div');
      track.className = 'xfer-track';
      const fill = document.createElement('div');
      const pct =
        t.size > 0
          ? Math.min(100, Math.round(((Number(t.done) || 0) / Number(t.size)) * 100))
          : t.state === 'done'
          ? 100
          : 0;
      fill.className =
        'xfer-fill' +
        (t.state === 'done' ? ' done' : t.state === 'error' || t.state === 'canceled' ? ' error' : '');
      fill.style.width = pct + '%';
      track.appendChild(fill);

      const meta = document.createElement('div');
      meta.className = 'xfer-meta';
      const dirSpan = document.createElement('span');
      dirSpan.textContent = t.dir === 'out' ? 'Deste PC → outro' : 'Outro PC → este';

      const statusSpan = document.createElement('span');
      if (t.state === 'running') {
        statusSpan.textContent = formatBytesPt(t.done) + ' / ' + formatBytesPt(t.size);
      } else if (t.state === 'done') {
        statusSpan.textContent = 'Concluído · ' + formatBytesPt(t.size || t.done);
      } else if (t.state === 'canceled') {
        statusSpan.textContent = 'Cancelado';
      } else {
        statusSpan.textContent = 'Falha na transferência';
      }

      meta.appendChild(dirSpan);
      meta.appendChild(statusSpan);

      row.appendChild(top);
      row.appendChild(track);
      row.appendChild(meta);
      listEl.appendChild(row);
    });
  }

  function renderMonitorMap() {
    const posCard = $('position-card');
    const lockPill = $('position-lock-pill');
    const hasConnected = !!state.activeSession;
    const peerLabel =
      (state.activeSession && state.activeSession.name) ||
      (state.paired[0] && state.paired[0].name) ||
      'Outro PC';

    if (hasConnected) {
      posCard.classList.remove('inactive');
      lockPill.className = 'lock-pill ready';
      lockPill.textContent = 'Ativo com ' + peerLabel;
    } else {
      posCard.classList.add('inactive');
      lockPill.className = 'lock-pill';
      lockPill.textContent = 'Conecte um PC para atravessar a borda';
    }

    const stage = $('monitor-stage');
    stage.innerHTML = '';

    const mons = state.monitors.length > 0
      ? state.monitors
      : [{ id: 'DISPLAY1_1920x1080', name: 'Monitor Principal', x: 0, y: 0, width: 1920, height: 1080, primary: true, scale: 1 }];

    let selectedMon =
      mons.find((m) => m.id === state.edge.monitorId) ||
      mons.find((m) => m.primary) ||
      mons[0];

    $('selected-monitor-name').textContent =
      selectedMon.name + ' (' + selectedMon.width + '×' + selectedMon.height + ')';

    const activeSide = state.edge.side || 'right';
    document.querySelectorAll('.edge-btn').forEach((btn) => {
      const s = btn.getAttribute('data-side');
      btn.classList.toggle('active', s === activeSide);
    });

    // Compute proportional bounding box of virtual desktop
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    mons.forEach((m) => {
      minX = Math.min(minX, m.x);
      minY = Math.min(minY, m.y);
      maxX = Math.max(maxX, m.x + m.width);
      maxY = Math.max(maxY, m.y + m.height);
    });

    const totalW = Math.max(1, maxX - minX);
    const totalH = Math.max(1, maxY - minY);

    const wrapRect = $('monitor-stage-wrap').getBoundingClientRect();
    const availW = Math.max(260, (wrapRect.width || 520) - 110);
    const availH = Math.max(120, (wrapRect.height || 210) - 70);
    const scale = Math.min(availW / totalW, availH / totalH);

    const drawW = totalW * scale;
    const drawH = totalH * scale;
    const offsetX = ((wrapRect.width || 520) - drawW) / 2;
    const offsetY = ((wrapRect.height || 210) - drawH) / 2;

    mons.forEach((m, index) => {
      const rx = Math.round(offsetX + (m.x - minX) * scale);
      const ry = Math.round(offsetY + (m.y - minY) * scale);
      const rw = Math.max(90, Math.round(m.width * scale));
      const rh = Math.max(62, Math.round(m.height * scale));
      const isSelected = m.id === selectedMon.id;

      const box = document.createElement('div');
      box.className = 'monitor-rect' + (isSelected ? ' selected' : '');
      box.style.left = rx + 'px';
      box.style.top = ry + 'px';
      box.style.width = rw + 'px';
      box.style.height = rh + 'px';

      const num = document.createElement('div');
      num.className = 'monitor-num';
      num.textContent = String(index + 1);

      const title = document.createElement('div');
      title.className = 'monitor-title';
      title.textContent = m.name || 'Monitor ' + (index + 1);

      const res = document.createElement('div');
      res.className = 'monitor-res';
      res.textContent = m.width + '×' + m.height + (m.scale && m.scale !== 1 ? ' · ' + Math.round(m.scale * 100) + '%' : '');

      box.appendChild(num);
      box.appendChild(title);
      box.appendChild(res);

      if (m.primary) {
        const pBadge = document.createElement('div');
        pBadge.className = 'monitor-primary-badge';
        pBadge.textContent = 'Principal';
        box.appendChild(pBadge);
      }

      if (isSelected) {
        const bar = document.createElement('div');
        bar.className = 'monitor-edge-bar side-' + activeSide;
        box.appendChild(bar);

        const peerTag = document.createElement('div');
        peerTag.className = 'edge-peer-tag';
        if (activeSide === 'left') {
          peerTag.textContent = '← ' + peerLabel;
          peerTag.style.left = '8px';
          peerTag.style.top = '8px';
        } else if (activeSide === 'right') {
          peerTag.textContent = peerLabel + ' →';
          peerTag.style.right = '8px';
          peerTag.style.top = '8px';
        } else if (activeSide === 'top') {
          peerTag.textContent = '↑ ' + peerLabel;
          peerTag.style.top = '6px';
          peerTag.style.left = '50%';
          peerTag.style.transform = 'translateX(-50%)';
        } else if (activeSide === 'bottom') {
          peerTag.textContent = '↓ ' + peerLabel;
          peerTag.style.bottom = '6px';
          peerTag.style.left = '50%';
          peerTag.style.transform = 'translateX(-50%)';
        }
        box.appendChild(peerTag);
      }

      box.addEventListener('click', (e) => {
        const rect = box.getBoundingClientRect();
        const relX = (e.clientX - rect.left) / Math.max(1, rect.width);
        const relY = (e.clientY - rect.top) / Math.max(1, rect.height);
        let chosenSide = activeSide;
        if (isSelected) {
          const dLeft = relX;
          const dRight = 1 - relX;
          const dTop = relY;
          const dBottom = 1 - relY;
          const minD = Math.min(dLeft, dRight, dTop, dBottom);
          if (minD === dLeft) chosenSide = 'left';
          else if (minD === dRight) chosenSide = 'right';
          else if (minD === dTop) chosenSide = 'top';
          else chosenSide = 'bottom';
        }
        updateEdgeSelection(m.id, chosenSide);
      });

      stage.appendChild(box);
    });
  }

  async function updateEdgeSelection(monitorId, side) {
    state.edge = { monitorId, side };
    renderMonitorMap();
    try {
      await window.kvm.setEdge(monitorId, side);
    } catch (e) {
      showToast(e.message || 'Erro ao salvar borda');
    }
  }

  function renderPairingModals() {
    const incModal = $('modal-incoming');
    if (state.incomingPair && state.incomingPair.reqId) {
      const incName = state.incomingPair.name || 'Computador';
      const incIp = state.incomingPair.ip || '--';
      $('incoming-title').textContent =
        incName + ' (' + incIp + ') quer se conectar com este computador';
      $('incoming-code').textContent = formatPairCode(state.incomingPair.code);
      $('incoming-meta').textContent = 'Endereço IP: ' + incIp;
      incModal.classList.remove('hidden');
    } else {
      incModal.classList.add('hidden');
    }

    const outModal = $('modal-outgoing');
    if (state.outgoingPair && state.outgoingPair.reqId) {
      $('outgoing-title').textContent =
        'Aguardando aprovação em ' + (state.outgoingPair.name || 'Computador') + '…';
      $('outgoing-code').textContent = formatPairCode(state.outgoingPair.code);
      outModal.classList.remove('hidden');
    } else {
      outModal.classList.add('hidden');
    }
  }

  function renderScreenRequestModal() {
    const dlg = $('modal-screen-request');
    if (!dlg) return;
    if (state.screenRequest && state.screenRequest.name) {
      $('screen-req-title').textContent =
        (state.screenRequest.name || 'Outro PC') + ' quer ver a sua tela';
      if (!dlg.open) {
        $('chk-screen-dont-ask').checked = false;
        dlg.showModal();
      }
    } else if (dlg.open) {
      dlg.close();
    }
  }

  function openConnectPcModal() {
    $('connect-pc-ip').value = '';
    $('connect-pc-name').value = '';
    $('connect-pc-error').textContent = '';
    $('connect-pc-error').classList.add('hidden');
    $('btn-connect-pc-submit').disabled = false;
    $('btn-connect-pc-submit').textContent = 'Enviar pedido';
    $('modal-connect-pc').classList.remove('hidden');
    $('connect-pc-ip').focus();
  }

  function closeConnectPcModal() {
    $('modal-connect-pc').classList.add('hidden');
  }

  function openEditIpModal(item) {
    state.editIpTarget = item;
    $('edit-ip-desc').textContent =
      'Informe o novo endereço IPv4 (ou IP:porta) de "' + (item.name || 'Computador') + '".';
    $('edit-ip-input').value = formatPeerEndpoint(item.lastIp, item.port);
    $('edit-ip-error').textContent = '';
    $('edit-ip-error').classList.add('hidden');
    $('modal-edit-ip').classList.remove('hidden');
    $('edit-ip-input').focus();
    $('edit-ip-input').select();
  }

  function closeEditIpModal() {
    state.editIpTarget = null;
    $('modal-edit-ip').classList.add('hidden');
  }

  function openUnpairModal(pairedItem, isTemporary) {
    state.unpairTarget = pairedItem;
    $('unpair-desc').textContent = isTemporary
      ? 'Tem certeza que deseja encerrar e remover "' + (pairedItem.name || 'Computador') + '" desta sessão?'
      : 'Tem certeza que deseja remover a conexão salva com "' +
        (pairedItem.name || 'Computador') +
        '"? Será necessário confirmar um novo código de 6 dígitos para conectar novamente.';
    $('modal-unpair').classList.remove('hidden');
  }

  function closeUnpairModal() {
    state.unpairTarget = null;
    $('modal-unpair').classList.add('hidden');
  }

  // PC Name inline editing
  function startPcNameEdit() {
    if (state.editingName) return;
    state.editingName = true;
    const input = $('pc-name-input');
    input.value = state.pcName || '';
    $('pc-name-btn').classList.add('hidden');
    input.classList.remove('hidden');
    input.focus();
    input.select();
  }

  function cancelPcNameEdit() {
    if (!state.editingName) return;
    state.editingName = false;
    $('pc-name-input').classList.add('hidden');
    $('pc-name-btn').classList.remove('hidden');
  }

  async function savePcNameEdit() {
    if (!state.editingName) return;
    const raw = $('pc-name-input').value.trim().slice(0, 40);
    cancelPcNameEdit();
    try {
      const res = await window.kvm.setName(raw);
      if (res && res.name) {
        state.pcName = res.name;
        $('pc-name-label').textContent = res.name;
      }
    } catch (e) {
      showToast(e.message || 'Erro ao salvar nome do computador');
    }
  }

  function bindEvents() {
    $('btn-min').addEventListener('click', () => window.kvm.minimize());
    $('btn-max').addEventListener('click', () => window.kvm.toggleMax());
    $('btn-close').addEventListener('click', () => window.kvm.close());

    $('pc-name-btn').addEventListener('click', startPcNameEdit);
    $('pc-name-input').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        savePcNameEdit();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        cancelPcNameEdit();
      }
    });
    $('pc-name-input').addEventListener('blur', () => {
      savePcNameEdit();
    });

    $('toggle-hidden').addEventListener('change', async (e) => {
      const on = !!e.target.checked;
      try {
        const st = await window.kvm.setHidden(on);
        applyState(st);
        showToast(on ? 'Computador oculto na rede' : 'Computador visível na rede');
      } catch (err) {
        showToast(err.message || 'Erro ao alterar visibilidade');
      }
    });

    $('btn-copy-ip').addEventListener('click', () => {
      const info = state.connectIp || {};
      if (!info.principal) return;
      const porta = Number(info.porta) || Number(state.tcpPort) || 53341;
      copyTextIp(porta !== 53341 ? info.principal + ':' + porta : info.principal);
    });

    $('btn-open-connect-pc').addEventListener('click', openConnectPcModal);
    $('btn-connect-pc-cancel').addEventListener('click', closeConnectPcModal);

    async function submitConnectPc() {
      const errEl = $('connect-pc-error');
      const submitBtn = $('btn-connect-pc-submit');
      const parsed = parseIpAndPort($('connect-pc-ip').value);
      if (!parsed.ok) {
        errEl.textContent = parsed.error;
        errEl.classList.remove('hidden');
        return;
      }
      const nome = $('connect-pc-name').value.trim().slice(0, 40);
      if (!nome) {
        errEl.textContent = 'Dê um nome ao outro PC (ex.: Notebook).';
        errEl.classList.remove('hidden');
        $('connect-pc-name').focus();
        return;
      }
      errEl.classList.add('hidden');
      submitBtn.disabled = true;
      submitBtn.textContent = 'Chamando…';
      try {
        const res = await window.kvm.pairRequest(parsed.ip, parsed.port, nome);
        if (res && res.ok) {
          closeConnectPcModal();
        } else {
          errEl.textContent = (res && res.error) || 'Não foi possível chamar o outro computador.';
          errEl.classList.remove('hidden');
        }
      } catch (e) {
        errEl.textContent = e.message || 'Erro ao enviar pedido de conexão.';
        errEl.classList.remove('hidden');
      } finally {
        submitBtn.disabled = false;
        submitBtn.textContent = 'Enviar pedido';
      }
    }

    $('btn-connect-pc-submit').addEventListener('click', submitConnectPc);
    $('connect-pc-ip').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitConnectPc();
    });
    $('connect-pc-name').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitConnectPc();
    });

    $('btn-edit-ip-cancel').addEventListener('click', closeEditIpModal);
    async function submitEditIp() {
      if (!state.editIpTarget) return;
      const errEl = $('edit-ip-error');
      const parsed = parseIpAndPort($('edit-ip-input').value);
      if (!parsed.ok) {
        errEl.textContent = parsed.error;
        errEl.classList.remove('hidden');
        return;
      }
      errEl.classList.add('hidden');
      try {
        const res = await window.kvm.setPeerIp(state.editIpTarget.pcId, parsed.ip, parsed.port);
        if (res && res.ok === false) {
          errEl.textContent = res.error || 'Erro ao salvar IP.';
          errEl.classList.remove('hidden');
        } else {
          closeEditIpModal();
          showToast('IP atualizado');
          if (!state.activeSession && window.kvm.probe) {
            window.kvm.probe().catch(() => {});
          }
        }
      } catch (e) {
        errEl.textContent = e.message || 'Erro ao salvar IP.';
        errEl.classList.remove('hidden');
      }
    }
    $('btn-edit-ip-save').addEventListener('click', submitEditIp);
    $('edit-ip-input').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') submitEditIp();
    });

    $('btn-cancel-reconnect').addEventListener('click', async () => {
      const pcId = (state.reconnecting && state.reconnecting.pcId) || '';
      try {
        if (window.kvm.reconnectCancel) {
          await window.kvm.reconnectCancel(pcId);
        }
      } catch (_) {}
    });

    $('btn-dismiss-connect-error').addEventListener('click', () => {
      state.connectError = '';
      renderConnectErrorBanner();
    });

    if ($('toggle-clipboard')) {
      $('toggle-clipboard').addEventListener('change', async (e) => {
        const on = !!e.target.checked;
        try {
          if (window.kvm.setClipboard) {
            const st = await window.kvm.setClipboard(on);
            applyState(st);
          }
        } catch (err) {
          showToast(err.message || 'Erro ao alterar área de transferência');
        }
      });
    }

    if ($('toggle-screen-share')) {
      $('toggle-screen-share').addEventListener('change', async (e) => {
        const on = !!e.target.checked;
        try {
          if (window.kvm.setScreenShare) {
            const st = await window.kvm.setScreenShare(on);
            applyState(st);
          }
        } catch (err) {
          showToast(err.message || 'Erro ao alterar compartilhamento de tela');
        }
      });
    }

    if ($('toggle-compat-mode')) {
      $('toggle-compat-mode').addEventListener('change', async (e) => {
        const on = !!e.target.checked;
        if (!window.kvm.setCompatMode) return;
        try {
          const res = await window.kvm.setCompatMode(on);
          if (res && res.compatStatus) {
            state.compatStatus = res.compatStatus;
            renderPlatformCopy();
          }
          if (res && res.ok === false) {
            e.target.checked = !on;
            showToast(res.error || 'Permissão cancelada ou indisponível');
          } else if (!on && res && res.compatStatus && res.compatStatus.udevInstalled) {
            showToast('Modo desligado. A permissão continua no sistema até você removê-la.');
          } else {
            showToast(on ? 'Modo de compatibilidade ativado' : 'Modo de compatibilidade desativado');
          }
        } catch (err) {
          e.target.checked = !on;
          showToast(err.message || 'Erro ao alternar modo de compatibilidade');
        }
      });
    }

    if ($('btn-remove-compat-rules')) {
      $('btn-remove-compat-rules').addEventListener('click', async () => {
        if (!window.kvm.removeCompatRules) return;
        const btn = $('btn-remove-compat-rules');
        btn.disabled = true;
        try {
          const res = await window.kvm.removeCompatRules();
          if (res && res.compatStatus) {
            state.compatStatus = res.compatStatus;
            renderPlatformCopy();
          }
          if (res && res.ok) {
            showToast('Permissão global removida do sistema.');
          } else {
            showToast((res && res.error) || 'Remoção cancelada ou indisponível.');
          }
        } catch (err) {
          showToast(err.message || 'Erro ao remover permissão');
        } finally {
          btn.disabled = false;
        }
      });
    }

    if ($('btn-clear-transfers')) {
      $('btn-clear-transfers').addEventListener('click', async () => {
        try {
          if (window.kvm.clearTransfers) {
            await window.kvm.clearTransfers();
          }
        } catch (_) {}
      });
    }

    $('btn-refresh-monitors').addEventListener('click', async () => {
      try {
        const res = await window.kvm.monitors();
        if (res && Array.isArray(res.monitors)) {
          state.monitors = res.monitors;
          if (res.edge) state.edge = res.edge;
          renderMonitorMap();
          showToast('Monitores atualizados');
        }
      } catch (e) {
        showToast(e.message || 'Erro ao detectar monitores');
      }
    });

    document.querySelectorAll('.edge-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        const side = btn.getAttribute('data-side') || 'right';
        const mons = state.monitors;
        const currentMon =
          (mons.find((m) => m.id === state.edge.monitorId) || mons.find((m) => m.primary) || mons[0] || {}).id || '';
        updateEdgeSelection(currentMon, side);
      });
    });

    async function answerIncoming(modo) {
      if (!state.incomingPair) return;
      const reqId = state.incomingPair.reqId;
      try {
        await window.kvm.pairAnswer(reqId, modo);
      } catch (e) {
        showToast(e.message || 'Erro ao responder pedido');
      }
    }

    $('btn-incoming-reject').addEventListener('click', () => answerIncoming('reject'));
    $('btn-incoming-once').addEventListener('click', () => answerIncoming('once'));
    $('btn-incoming-save').addEventListener('click', () => answerIncoming('save'));

    $('btn-outgoing-cancel').addEventListener('click', async () => {
      try {
        await window.kvm.pairCancel();
      } catch (e) {
        showToast(e.message || 'Erro ao cancelar pedido');
      }
    });

    const screenDlg = $('modal-screen-request');
    if (screenDlg) {
      screenDlg.addEventListener('cancel', async (e) => {
        e.preventDefault();
        state.screenRequest = null;
        renderScreenRequestModal();
        try {
          await window.kvm.screenAnswer(false, false);
        } catch (_) {}
      });
    }

    $('btn-screen-req-deny').addEventListener('click', async () => {
      state.screenRequest = null;
      renderScreenRequestModal();
      try {
        await window.kvm.screenAnswer(false, false);
      } catch (e) {
        showToast(e.message || 'Erro ao recusar pedido de tela');
      }
    });

    $('btn-screen-req-allow').addEventListener('click', async () => {
      const dontAsk = !!$('chk-screen-dont-ask').checked;
      state.screenRequest = null;
      renderScreenRequestModal();
      try {
        await window.kvm.screenAnswer(true, dontAsk);
      } catch (e) {
        showToast(e.message || 'Erro ao permitir visualização');
      }
    });

    $('btn-unpair-cancel').addEventListener('click', closeUnpairModal);
    $('btn-unpair-confirm').addEventListener('click', async () => {
      const target = state.unpairTarget;
      closeUnpairModal();
      if (!target) return;
      try {
        await window.kvm.unpair(target.pcId);
        showToast('Pareamento removido');
      } catch (e) {
        showToast(e.message || 'Erro ao remover pareamento');
      }
    });

    $('btn-about').addEventListener('click', () => {
      $('modal-about').classList.remove('hidden');
    });
    $('btn-about-close').addEventListener('click', () => {
      $('modal-about').classList.add('hidden');
    });

    async function handleAllowFirewall() {
      if (!window.kvm.allowFirewall) return;
      try {
        const res = await window.kvm.allowFirewall();
        if (res && res.firewall) {
          state.firewall = res.firewall;
          renderFirewallBanner();
        }
        if (res && res.ok) {
          showToast(state.os === 'linux' ? 'Porta liberada no Firewall!' : 'Acesso liberado no Firewall do Windows!');
        } else if (res && res.firewall && res.firewall.estado === 'bloqueado') {
          showToast(
            state.os === 'linux'
              ? 'O firewall do Linux ainda bloqueia o Hawk.'
              : 'O Windows tem uma regra bloqueando o Hawk. Siga os passos para liberar.'
          );
        } else {
          showToast('Permissão do Firewall cancelada ou ainda pendente.');
        }
      } catch (e) {
        showToast(e.message || 'Erro ao solicitar liberação no Firewall');
      }
    }

    async function handleOpenFirewallSettings() {
      if (!window.kvm.openFirewallSettings) return;
      try {
        await window.kvm.openFirewallSettings();
      } catch (e) {
        showToast(e.message || 'Erro ao abrir configurações do Firewall');
      }
    }

    if ($('btn-allow-firewall')) {
      $('btn-allow-firewall').addEventListener('click', handleAllowFirewall);
    }
    if ($('btn-open-firewall-settings')) {
      $('btn-open-firewall-settings').addEventListener('click', handleOpenFirewallSettings);
    }
    if ($('btn-about-firewall')) {
      $('btn-about-firewall').addEventListener('click', () => {
        const estado = (state.firewall && state.firewall.estado) || 'faltando';
        if (estado === 'bloqueado') {
          handleOpenFirewallSettings();
        } else {
          handleAllowFirewall();
        }
      });
    }

    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        if (!$('modal-about').classList.contains('hidden')) {
          $('modal-about').classList.add('hidden');
        } else if (!$('modal-connect-pc').classList.contains('hidden')) {
          closeConnectPcModal();
        } else if (!$('modal-edit-ip').classList.contains('hidden')) {
          closeEditIpModal();
        } else if (!$('modal-unpair').classList.contains('hidden')) {
          closeUnpairModal();
        }
      }
    });

    window.addEventListener('resize', () => {
      renderMonitorMap();
    });

    window.addEventListener('focus', () => {
      window.kvm.state().then(applyState).catch(() => {});
      if (state.os === 'linux' && window.kvm.syncClipboard) {
        window.kvm.syncClipboard().catch(() => {});
      }
    });

    // Bridge Event Listeners
    if (window.kvm.onState) {
      window.kvm.onState((st) => applyState(st));
    }
    if (window.kvm.onPairIncoming) {
      window.kvm.onPairIncoming((info) => {
        state.incomingPair = info;
        renderPairingModals();
      });
    }
    if (window.kvm.onPairResult) {
      window.kvm.onPairResult((res) => {
        if (res && res.ok) {
          showToast('Conectado com ' + (res.name || 'Computador') + '!');
        } else if (res && res.error) {
          showToast(res.error, 5500);
        }
      });
    }
    if (window.kvm.onConnectResult) {
      window.kvm.onConnectResult((res) => {
        if (!res) return;
        if (state.connectingPcId === res.pcId) {
          state.connectingPcId = null;
        }
        if (res.ok) {
          state.connectError = '';
        } else {
          state.connectError = res.error || 'Não foi possível conectar ao computador.';
          showToast(state.connectError.split('\n')[0], 5500);
        }
        renderConnectErrorBanner();
        renderTempPeersList();
        renderPairedList();
      });
    }
    if (window.kvm.onScreenRequest) {
      window.kvm.onScreenRequest((req) => {
        state.screenRequest = req || null;
        renderScreenRequestModal();
      });
    }
    if (window.kvm.onControl) {
      window.kvm.onControl((ev) => {
        if (ev && ev.state) {
          state.controlState = ev.state;
          renderHeader();
        }
      });
    }
    if (window.kvm.onOwnerPause) {
      window.kvm.onOwnerPause((ev) => {
        if (ev && ev.paused && ev.message) {
          showToast(ev.message, 3200);
        }
      });
    }
    if (window.kvm.onTransfer) {
      window.kvm.onTransfer((rec) => {
        if (!rec || !rec.id) return;
        const idx = state.transfers.findIndex((t) => t.id === rec.id);
        if (idx >= 0) {
          state.transfers[idx] = rec;
        } else {
          state.transfers.unshift(rec);
        }
        renderTransfersList();
      });
    }
    if (window.kvm.onClip) {
      window.kvm.onClip((ev) => {
        if (!ev) return;
        const from = ev.from || 'Outro PC';
        if (ev.kind === 'files') {
          const n = Number(ev.count) || 1;
          state.clipNotice = (n === 1 ? '1 arquivo pronto de ' : n + ' arquivos prontos de ') + from;
        } else if (ev.kind === 'text') {
          state.clipNotice = 'Texto copiado de ' + from;
        }
        renderTransfersList();
      });
    }
  }

  async function runProbeIfIdle() {
    if (
      document.hidden ||
      state.activeSession ||
      state.reconnecting ||
      (state.paired.length === 0 && state.tempPeers.length === 0)
    ) {
      return;
    }
    if (window.kvm.probe) {
      try {
        await window.kvm.probe();
      } catch (_) {}
    }
  }

  async function init() {
    bindEvents();
    try {
      const st = await window.kvm.state();
      applyState(st);
      runProbeIfIdle();
    } catch (_) {
      renderAll();
    }
    if (!state.probeTimer) {
      state.probeTimer = setInterval(runProbeIfIdle, 10000);
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();

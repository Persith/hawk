/* global window, document, localStorage, IntersectionObserver */
(function () {
  'use strict';

  const ROOT_PATH = '/storage/emulated/0';
  const PAGE_LIMIT = 80;
  const MAX_DRAG_BYTES = 300 * 1024 * 1024;
  const ZIP_SIZE_THRESHOLD = 100 * 1024 * 1024; // 100 MB
  const VIEW_STORAGE_KEY = 'hawk_phone_view_mode';

  function loadSavedViewMode() {
    try {
      return localStorage.getItem(VIEW_STORAGE_KEY) === 'list' ? 'list' : 'preview';
    } catch (_) {
      return 'preview';
    }
  }

  const state = {
    connState: 'waiting', // 'waiting' | 'connected' | 'disconnected'
    connecting: false,
    manualDisconnect: false,
    lastIp: '',

    tab: 'folders', // folders | images | videos | audios | large | duplicates | installed | apps
    viewMode: loadSavedViewMode(), // 'preview' | 'list'
    currentPath: ROOT_PATH,
    searchQuery: '',
    searchDebounce: null,
    isGlobalSearch: false,

    // Sorting (folders always before files)
    sortBy: 'name', // 'name' | 'size' | 'mtime'
    sortDir: 'asc', // 'asc' | 'desc'

    // Displayed items in current view
    items: [],
    totalItems: 0,
    offset: 0,
    loadingMore: false,
    hasMore: false,

    // Selection state
    selectedPaths: new Set(),
    lastClickedIndex: -1,

    // Apps (WhatsApp) state
    apps: [],
    appsMenuOpen: false,
    activeApp: null,
    activeAppKind: 'image',
    waFilter: 'all', // 'all' | 'received' | 'sent'

    // Large files
    largeMinMb: 100,

    // Duplicates & Junk
    dupSection: 'dups', // 'dups' | 'junk'
    dupScanning: false,
    dupGroups: [],
    dupSelected: new Set(),
    junkItems: [],
    junkTotalSize: 0,

    // Installed apps
    installedApps: [],
    showSystemApps: false,

    // Viewer state
    viewerOpen: false,
    viewerIndex: -1,

    // Audio mini player state
    audioItem: null,

    // Transfers map: id -> transfer payload
    transfers: new Map(),

    // Dialog callbacks
    dialogResolve: null,
    pickerResolve: null,
    pickerPath: ROOT_PATH,
    pcName: '',
    pcNameEditing: false,
  };

  const $ = (id) => document.getElementById(id);

  let thumbObserver = null;

  function initThumbObserver() {
    if (thumbObserver) thumbObserver.disconnect();
    thumbObserver = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (!entry.isIntersecting) return;
          const img = entry.target;
          if (img.dataset.loaded) {
            thumbObserver.unobserve(img);
            return;
          }
          if (img.dataset.appPkg) {
            img.dataset.loaded = '1';
            window.phone
              .url('/app-icon', { pkg: img.dataset.appPkg })
              .then((u) => {
                img.src = u;
              })
              .catch(() => {});
          } else if (img.dataset.phonePath) {
            img.dataset.loaded = '1';
            window.phone
              .url('/thumb', {
                path: img.dataset.phonePath,
                mtime: String(img.dataset.mtime || '0'),
              })
              .then((u) => {
                img.src = u;
              })
              .catch(() => {});
          }
          thumbObserver.unobserve(img);
        });
      },
      { root: $('content-scroll'), rootMargin: '180px' }
    );
  }

  function initScrollSentinel() {
    const sentinel = $('scroll-sentinel');
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries[0] && entries[0].isIntersecting) {
          if (state.hasMore && !state.loadingMore && state.connState === 'connected') {
            loadMoreMediaPage();
          }
        }
      },
      { root: $('content-scroll'), rootMargin: '220px' }
    );
    obs.observe(sentinel);
  }

  function formatBytes(bytes) {
    if (bytes === undefined || bytes === null || isNaN(bytes)) return '--';
    const b = Number(bytes);
    if (b < 1024) return b + ' B';
    const units = ['KB', 'MB', 'GB', 'TB'];
    let val = b / 1024;
    let u = 0;
    while (val >= 1024 && u < units.length - 1) {
      val /= 1024;
      u++;
    }
    return (
      val.toLocaleString('pt-BR', {
        minimumFractionDigits: val < 10 ? 1 : 0,
        maximumFractionDigits: 1,
      }) +
      ' ' +
      units[u]
    );
  }

  function formatDate(ms) {
    if (!ms) return '--';
    const d = new Date(Number(ms));
    if (isNaN(d.getTime())) return '--';
    const pad = (n) => String(n).padStart(2, '0');
    return (
      pad(d.getDate()) +
      '/' +
      pad(d.getMonth() + 1) +
      '/' +
      d.getFullYear() +
      ' ' +
      pad(d.getHours()) +
      ':' +
      pad(d.getMinutes())
    );
  }

  function formatDuration(ms) {
    if (!ms || ms <= 0) return '0:00';
    const totalSec = Math.floor(Number(ms) / 1000);
    const h = Math.floor(totalSec / 3600);
    const m = Math.floor((totalSec % 3600) / 60);
    const s = totalSec % 60;
    const pad = (n) => String(n).padStart(2, '0');
    if (h > 0) return h + ':' + pad(m) + ':' + pad(s);
    return m + ':' + pad(s);
  }

  let toastTimer = null;
  function showToast(msg) {
    const el = $('toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      el.classList.add('hidden');
    }, 3200);
  }

  function getFileSvg(item, sizePx) {
    const sz = sizePx || 16;
    if (item.dir) {
      return '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>';
    }
    const mime = (item.mime || '').toLowerCase();
    const name = (item.name || '').toLowerCase();
    if (mime.startsWith('image/') || /\.(jpg|jpeg|png|webp|gif|heic)$/i.test(name)) {
      return '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><polyline points="21 15 16 10 5 21"/></svg>';
    }
    if (mime.startsWith('video/') || /\.(mp4|mkv|mov|webm|3gp)$/i.test(name)) {
      return '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="23 7 16 12 23 17 23 7"/><rect x="1" y="5" width="15" height="14" rx="2"/></svg>';
    }
    if (mime.startsWith('audio/') || /\.(mp3|m4a|aac|ogg|opus|wav|flac)$/i.test(name)) {
      return '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>';
    }
    return '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>';
  }

  function isImageItem(item) {
    if (item.dir) return false;
    const m = (item.mime || '').toLowerCase();
    return m.startsWith('image/') || /\.(jpg|jpeg|png|webp|gif|bmp|heic)$/i.test(item.name || '');
  }

  function isVideoItem(item) {
    if (item.dir) return false;
    const m = (item.mime || '').toLowerCase();
    return m.startsWith('video/') || /\.(mp4|mkv|mov|webm|3gp)$/i.test(item.name || '');
  }

  function isAudioItem(item) {
    if (item.dir) return false;
    const m = (item.mime || '').toLowerCase();
    return m.startsWith('audio/') || /\.(mp3|m4a|aac|ogg|opus|wav|flac)$/i.test(item.name || '');
  }

  function sortItemsList(arr) {
    const by = state.sortBy;
    const dirMul = state.sortDir === 'desc' ? -1 : 1;
    return arr.slice().sort((a, b) => {
      if (!!a.dir !== !!b.dir) return a.dir ? -1 : 1;
      if (by === 'size') {
        const diff = (Number(a.size) || 0) - (Number(b.size) || 0);
        if (diff !== 0) return diff * dirMul;
      } else if (by === 'mtime') {
        const diff = (Number(a.mtime) || 0) - (Number(b.mtime) || 0);
        if (diff !== 0) return diff * dirMul;
      }
      return (a.name || '').localeCompare(b.name || '', 'pt-BR', { sensitivity: 'base' }) * dirMul;
    });
  }

  // Connect by IP
  const DEFAULT_PHONE_PORT = 53318;

  function renderPhoneFirewall(fw) {
    const box = $('phone-fw-banner');
    if (!box) return;
    if (!fw || fw.estado !== 'faltando') {
      box.classList.add('hidden');
      return;
    }
    if ($('phone-fw-detail') && fw.detalhe) $('phone-fw-detail').textContent = fw.detalhe;
    box.classList.remove('hidden');
  }

  async function initPhoneConnection() {
    try {
      const res = await window.phone.start();
      if (res && res.ok) {
        if (res.firewall) renderPhoneFirewall(res.firewall);
        if (typeof res.lastIp === 'string' && res.lastIp.trim()) {
          state.lastIp = res.lastIp.trim();
          const inp = $('ip-input');
          if (inp && !inp.value.trim()) {
            inp.value = state.lastIp;
          }
        }
        return;
      }
      if (res && res.error) {
        setIpError(res.error);
      }
    } catch (err) {
      setIpError((err && err.message) || 'Falha ao inicializar servidor local.');
    }
  }

  function setIpError(msg) {
    const el = $('ip-error');
    if (!el) return;
    if (msg) {
      el.textContent = msg;
      el.classList.remove('hidden');
    } else {
      el.textContent = '';
      el.classList.add('hidden');
    }
  }

  function setConnectingUi(active) {
    state.connecting = !!active;
    const inp = $('ip-input');
    const btnConn = $('btn-connect-ip');
    const btn192 = $('btn-prefix-192');
    const btn10 = $('btn-prefix-10');
    const waitRow = $('connect-waiting-row');
    if (inp) inp.disabled = !!active;
    if (btnConn) btnConn.disabled = !!active;
    if (btn192) btn192.disabled = !!active;
    if (btn10) btn10.disabled = !!active;
    if (waitRow) waitRow.classList.toggle('hidden', !active);
  }

  function fillIpPrefix(prefix) {
    if (state.connecting) return;
    const inp = $('ip-input');
    if (!inp) return;
    setIpError('');
    inp.value = prefix;
    inp.focus();
    try {
      inp.setSelectionRange(prefix.length, prefix.length);
    } catch (_) {}
  }

  function parseIpAndPort(rawText) {
    const raw = String(rawText || '').trim();
    if (!raw) {
      return { ok: false, error: 'Digite o IP exibido no celular.' };
    }

    const parts = raw.split(':');
    if (parts.length > 2) {
      return {
        ok: false,
        error: 'Formato inválido. Use IP ou IP:porta (ex.: 10.0.0.118).',
      };
    }

    const ipPart = parts[0].trim();
    let port = DEFAULT_PHONE_PORT;
    if (parts.length === 2) {
      const portStr = parts[1].trim();
      if (!/^\d+$/.test(portStr)) {
        return { ok: false, error: 'Porta inválida. Use números de 1 a 65535.' };
      }
      port = Number(portStr);
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        return { ok: false, error: 'Porta inválida. Use números de 1 a 65535.' };
      }
    }

    const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(ipPart);
    if (!m) {
      return {
        ok: false,
        error: 'IP inválido. Digite 4 números de 0 a 255 separados por ponto.',
      };
    }

    const octets = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
    if (octets.some((o) => !Number.isInteger(o) || o < 0 || o > 255)) {
      return {
        ok: false,
        error: 'IP inválido. Cada número precisa estar entre 0 e 255.',
      };
    }

    return { ok: true, ip: octets.join('.'), port };
  }

  async function submitConnectIp() {
    if (state.connecting) return;
    const inp = $('ip-input');
    const parsed = parseIpAndPort(inp ? inp.value : '');
    if (!parsed.ok) {
      setIpError(parsed.error);
      if (inp) inp.focus();
      return;
    }

    if (!window.phone || typeof window.phone.connectIp !== 'function') {
      setIpError('Canal phone-connect-ip indisponível na ponte.');
      return;
    }

    setIpError('');
    setConnectingUi(true);
    try {
      const res = await window.phone.connectIp(parsed.ip, parsed.port);
      if (!res || !res.ok) {
        if (!res || !res.canceled) {
          setIpError((res && res.error) || 'Não foi possível conectar ao celular.');
        }
        return;
      }
      if (typeof res.lastIp === 'string' && res.lastIp.trim()) {
        state.lastIp = res.lastIp.trim();
      }
    } catch (err) {
      setIpError((err && err.message) || 'Falha ao tentar conectar ao celular.');
    } finally {
      setConnectingUi(false);
    }
  }

  function cancelConnectIp() {
    if (!state.connecting) return;
    if (window.phone && typeof window.phone.cancelConnect === 'function') {
      window.phone.cancelConnect().catch(() => {});
    }
    setConnectingUi(false);
  }

  function disconnectPhone() {
    state.manualDisconnect = true;
    if (window.phone && typeof window.phone.disconnect === 'function') {
      window.phone.disconnect().catch(() => {});
    }
  }

  function applyConnectionState(payload) {
    if (!payload) return;
    const prev = state.connState;
    state.connState = payload.state || 'waiting';

    if (state.connState === 'connected') {
      setConnectingUi(false);
      setIpError('');
      $('pairing-screen').classList.add('hidden');
      $('workspace').classList.remove('hidden');
      $('toolbar').classList.remove('hidden');
      $('net-diag-wrap').classList.remove('hidden');
      updateDeviceCard(payload.device, payload.mode, payload.status);

      if (prev !== 'connected') {
        state.tab = 'folders';
        state.activeApp = null;
        state.appsMenuOpen = false;
        activateTab('folders', true);
        window.phone.request('status').then((st) => updateDeviceCard(null, null, st)).catch(() => {});
      }
    } else if (state.connState === 'disconnected') {
      setConnectingUi(false);
      $('top-badge').classList.add('hidden');
      $('net-diag-wrap').classList.add('hidden');
      $('net-popover').classList.add('hidden');
      clearWorkspaceForDisconnect();
      $('workspace').classList.add('hidden');
      $('pairing-screen').classList.remove('hidden');
      if (prev === 'connected' && !state.manualDisconnect) {
        showToast('Celular desconectado');
      }
      state.manualDisconnect = false;
      const inp = $('ip-input');
      if (inp && !inp.value.trim() && state.lastIp) {
        inp.value = state.lastIp;
      }
    } else {
      $('workspace').classList.add('hidden');
      $('pairing-screen').classList.remove('hidden');
      $('top-badge').classList.add('hidden');
      $('net-diag-wrap').classList.add('hidden');
      $('net-popover').classList.add('hidden');
    }
  }

  function clearWorkspaceForDisconnect() {
    state.items = [];
    state.selectedPaths.clear();
    state.dupGroups = [];
    state.dupSelected.clear();
    state.junkItems = [];
    state.installedApps = [];
    $('items-container').innerHTML = '';
    $('list-header').classList.add('hidden');
    $('breadcrumbs-bar').classList.add('hidden');
    $('apps-bar').classList.add('hidden');
    $('large-bar').classList.add('hidden');
    $('duplicates-bar').classList.add('hidden');
    $('installed-bar').classList.add('hidden');
    $('dup-progress-card').classList.add('hidden');
    $('bulk-bar').classList.add('hidden');
    $('empty-state').classList.add('hidden');
    $('toolbar').classList.add('hidden');
  }

  function updateDeviceCard(device, mode, status) {
    const displayName =
      (device && (device.name || device.model)) ||
      (status && status.name) ||
      null;
    if (displayName) {
      $('dev-model').textContent = displayName;
      const badge = $('top-badge');
      badge.textContent = displayName;
      badge.title = displayName;
      badge.classList.remove('hidden');
    }
    const m = mode || (device && device.mode) || (status && status.mode);
    if (m) {
      $('dev-mode').textContent = m === 'background' ? 'Segundo plano' : 'Só com a tela ativa';
    }
    if (status) {
      if (typeof status.battery === 'number') {
        $('dev-battery').textContent = status.battery + '%' + (status.charging ? ' ⚡' : '');
      }
      if (typeof status.storageTotal === 'number' && status.storageTotal > 0) {
        const free = Number(status.storageFree) || 0;
        const total = Number(status.storageTotal);
        const usedPct = Math.min(100, Math.max(0, Math.round(((total - free) / total) * 100)));
        $('dev-storage-fill').style.width = usedPct + '%';
        $('dev-storage-text').textContent =
          formatBytes(free) + ' livres de ' + formatBytes(total);
      }
    }
  }

  // Network diagnostics pill & popover
  function handleNetDiagnostics(data) {
    if (!data || state.connState !== 'connected') return;
    const lat = typeof data.latencyMs === 'number' ? data.latencyMs : null;
    const phone = data.phone || {};
    const pc = data.pc || {};
    const speedBps = Number(data.speedBps) || 0;

    const pBand = phone.band || '';
    const pMbps = Number(phone.linkMbps) || 0;
    const pcBand = pc.band || (pc.kind === 'ethernet' ? 'Cabo' : '');
    const pcMbps = Number(pc.linkMbps) || 0;

    const pillParts = [];
    if (lat !== null) pillParts.push(lat + ' ms');
    if (pBand) pillParts.push(pBand);
    $('net-pill-text').textContent = pillParts.join(' · ') || 'Rede';

    $('net-lat').textContent = lat !== null ? lat + ' ms' : '--';
    $('net-phone').textContent = pBand
      ? pBand + (pMbps > 0 ? ' · ' + pMbps + ' Mbps' : '')
      : '--';
    $('net-pc').textContent = pcBand
      ? pcBand + (pcMbps > 0 ? ' · ' + pcMbps + ' Mbps' : '')
      : '--';
    $('net-speed').textContent = speedBps > 0 ? formatBytes(speedBps) + '/s' : '--';

    const warnings = [];
    if (pBand === '2.4 GHz') {
      warnings.push(
        'O celular está em 2,4 GHz: as transferências ficam limitadas a ~5 MB/s. Conecte os dois em 5 GHz.'
      );
    } else if (pc.kind === 'wifi' && pcBand === '2.4 GHz') {
      warnings.push(
        'O PC está em 2,4 GHz: as transferências ficam mais lentas. Use 5 GHz ou cabo.'
      );
    }
    if ((pMbps > 0 && pMbps < 100) || (pcMbps > 0 && pcMbps < 100)) {
      warnings.push('Link abaixo de 100 Mbps detectado na rede local.');
    }
    if (lat !== null && lat > 100) {
      warnings.push('Latência alta (' + lat + ' ms) entre PC e celular.');
    }

    const warnBox = $('net-warning-box');
    const warnIcon = $('net-warn-icon');
    const pill = $('net-pill');
    if (warnings.length > 0) {
      warnIcon.classList.remove('hidden');
      pill.classList.add('warn');
      warnBox.textContent = warnings[0];
      warnBox.classList.remove('hidden');
    } else {
      warnIcon.classList.add('hidden');
      pill.classList.remove('warn');
      warnBox.classList.add('hidden');
    }
  }

  // Navigation & Reset (Item 1)
  function defaultSortForTab(tab) {
    if (tab === 'folders') return { by: 'name', dir: 'asc' };
    if (tab === 'large') return { by: 'size', dir: 'desc' };
    if (tab === 'installed') return { by: 'name', dir: 'asc' };
    return { by: 'mtime', dir: 'desc' };
  }

  function resetTabFiltersAndPosition(tab) {
    state.currentPath = ROOT_PATH;
    state.searchQuery = '';
    $('search-input').value = '';
    $('btn-clear-search').classList.add('hidden');
    clearSelection();

    const defSort = defaultSortForTab(tab);
    state.sortBy = defSort.by;
    state.sortDir = defSort.dir;

    state.waFilter = 'all';
    document.querySelectorAll('[data-wa-filter]').forEach((b) => {
      b.classList.toggle('active', b.dataset.waFilter === 'all');
    });

    state.largeMinMb = 100;
    document.querySelectorAll('[data-min-mb]').forEach((b) => {
      b.classList.toggle('active', b.dataset.minMb === '100');
    });

    state.showSystemApps = false;
    $('chk-system-apps').checked = false;

    state.dupSection = 'dups';
    document.querySelectorAll('[data-dup-sec]').forEach((b) => {
      b.classList.toggle('active', b.dataset.dupSec === 'dups');
    });

    $('content-scroll').scrollTop = 0;
  }

  function activateTab(tab, forceReload) {
    const validTabs = ['folders', 'images', 'videos', 'audios', 'large', 'duplicates', 'installed', 'apps'];
    if (!validTabs.includes(tab)) tab = 'folders';

    const wasApps = state.tab === 'apps';
    state.tab = tab;

    if (tab === 'apps') {
      if (!wasApps || forceReload) {
        state.appsMenuOpen = true;
      } else {
        state.appsMenuOpen = !state.appsMenuOpen;
      }
      if (!wasApps) {
        state.activeApp = null;
        state.activeAppKind = 'image';
        document.querySelectorAll('[data-app-kind]').forEach((b) => {
          b.classList.toggle('active', b.dataset.appKind === 'image');
        });
      }
    }

    document.querySelectorAll('.nav-item').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.tab === tab);
    });
    const navAppsBtn = document.querySelector('.nav-apps');
    if (navAppsBtn) navAppsBtn.classList.toggle('expanded', state.appsMenuOpen);
    $('apps-submenu').classList.toggle('hidden', !state.appsMenuOpen);

    resetTabFiltersAndPosition(tab);
    syncSubbarsAndControls();
    refreshCurrentView();
  }

  function syncSubbarsAndControls() {
    const tab = state.tab;
    $('breadcrumbs-bar').classList.toggle('hidden', tab !== 'folders');
    $('apps-bar').classList.toggle('hidden', !(tab === 'apps' && state.activeApp));
    $('large-bar').classList.toggle('hidden', tab !== 'large');
    $('duplicates-bar').classList.toggle('hidden', tab !== 'duplicates');
    $('installed-bar').classList.toggle('hidden', tab !== 'installed');

    $('btn-new-folder').classList.toggle('hidden', tab !== 'folders');
    $('btn-upload').classList.toggle(
      'hidden',
      tab === 'large' || tab === 'duplicates' || tab === 'installed'
    );
    $('btn-download-top').classList.toggle(
      'hidden',
      tab === 'duplicates' || tab === 'installed'
    );
    $('chk-select-all').closest('.check-all-wrap').classList.toggle(
      'hidden',
      tab === 'duplicates' || tab === 'installed'
    );

    const supportsViewToggle =
      tab === 'folders' ||
      tab === 'images' ||
      tab === 'videos' ||
      (tab === 'apps' && !!state.activeApp && ['image', 'video', 'sticker'].includes(state.activeAppKind));
    $('view-toggle').classList.toggle('hidden', !supportsViewToggle);

    document.querySelectorAll('#view-toggle .view-btn').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.view === state.viewMode);
    });

    const isGrid = currentViewUsesGrid();
    const supportsSort =
      tab === 'folders' ||
      tab === 'images' ||
      tab === 'videos' ||
      tab === 'audios' ||
      tab === 'large' ||
      (tab === 'apps' && !!state.activeApp);
    $('sort-wrap').classList.toggle('hidden', !(isGrid && supportsSort));
    $('sort-select').value = state.sortBy + ':' + state.sortDir;

    document.querySelectorAll('#list-header .col-sort').forEach((btn) => {
      const col = btn.dataset.sort;
      const active = col === state.sortBy;
      btn.classList.toggle('active', active);
      btn.classList.toggle('asc', active && state.sortDir === 'asc');
      btn.classList.toggle('desc', active && state.sortDir === 'desc');
      const arrow = btn.querySelector('.sort-arrow');
      if (arrow) {
        arrow.textContent = active ? (state.sortDir === 'asc' ? '▲' : '▼') : '';
      }
    });
  }

  function currentViewUsesGrid() {
    if (state.tab === 'folders' || state.tab === 'images' || state.tab === 'videos') {
      return state.viewMode === 'preview';
    }
    if (state.tab === 'apps') {
      if (!state.activeApp) return false;
      if (['image', 'video', 'sticker'].includes(state.activeAppKind)) {
        return state.viewMode === 'preview';
      }
      return false;
    }
    return false;
  }

  function defaultUploadDestination() {
    if (state.tab === 'folders') return state.currentPath || ROOT_PATH;
    if (state.tab === 'images' || state.tab === 'videos') return ROOT_PATH + '/DCIM/Camera';
    if (state.tab === 'audios') return ROOT_PATH + '/Music';
    return ROOT_PATH + '/Download';
  }

  async function refreshCurrentView() {
    if (state.connState !== 'connected') return;
    clearSelection();
    state.offset = 0;
    state.hasMore = false;
    state.isGlobalSearch = false;

    syncSubbarsAndControls();
    const isGrid = currentViewUsesGrid();
    const hideHeader =
      isGrid ||
      state.tab === 'duplicates' ||
      state.tab === 'installed' ||
      (state.tab === 'apps' && !state.activeApp);
    $('list-header').classList.toggle('hidden', hideHeader);
    $('dup-progress-card').classList.add('hidden');

    const container = $('items-container');
    container.className = 'items-container ' + (isGrid ? 'grid-view' : 'list-view');
    container.innerHTML = '';
    $('empty-state').classList.add('hidden');
    initThumbObserver();

    const q = state.searchQuery.trim();

    try {
      if (state.tab === 'folders') {
        if (q.startsWith('.') || q.length > 2) {
          state.isGlobalSearch = true;
          renderBreadcrumbs(state.currentPath, true);
          const res = await window.phone.request('search', {
            root: ROOT_PATH,
            query: q,
          });
          const list = Array.isArray(res) ? res : (res && res.items) || [];
          state.items = sortItemsList(list);
          state.totalItems = state.items.length;
          renderItems(state.items, false);
        } else {
          renderBreadcrumbs(state.currentPath, false);
          const list = await window.phone.request('list', { path: state.currentPath });
          let arr = Array.isArray(list) ? list : [];
          if (q) {
            const ql = q.toLowerCase();
            arr = arr.filter((it) => (it.name || '').toLowerCase().includes(ql));
          }
          state.items = sortItemsList(arr);
          state.totalItems = state.items.length;
          renderItems(state.items, false);
        }
      } else if (state.tab === 'images' || state.tab === 'videos' || state.tab === 'audios') {
        const kindMap = { images: 'image', videos: 'video', audios: 'audio' };
        const res = await window.phone.request('media', {
          kind: kindMap[state.tab],
          query: q || undefined,
          sort: state.sortBy,
          dir: state.sortDir,
          offset: 0,
          limit: PAGE_LIMIT,
        });
        const items = (res && res.items) || [];
        state.items = items;
        state.totalItems = (res && res.total) || items.length;
        state.offset = items.length;
        state.hasMore = state.offset < state.totalItems;
        renderItems(items, false);
      } else if (state.tab === 'large') {
        const minBytes = state.largeMinMb * 1024 * 1024;
        const list = await window.phone.request('largeFiles', {
          minSize: minBytes,
          limit: 500,
        });
        let arr = Array.isArray(list) ? list : [];
        if (q) {
          const ql = q.toLowerCase();
          arr = arr.filter((it) => (it.name || '').toLowerCase().includes(ql));
        }
        state.isGlobalSearch = true;
        state.items = sortItemsList(arr);
        state.totalItems = state.items.length;
        const totalSum = state.items.reduce((acc, it) => acc + (Number(it.size) || 0), 0);
        $('large-summary').textContent =
          state.items.length + ' arquivos · ' + formatBytes(totalSum) + ' no total';
        renderItems(state.items, false);
      } else if (state.tab === 'duplicates') {
        await loadDuplicatesSection();
      } else if (state.tab === 'installed') {
        await loadInstalledAppsView();
      } else if (state.tab === 'apps') {
        await ensureAppsLoaded();
        if (!state.activeApp) {
          state.items = [];
          state.totalItems = 0;
          $('empty-state').classList.remove('hidden');
          $('empty-text').textContent =
            'Selecione um aplicativo no menu à esquerda para ver os arquivos';
          return;
        }
        const res = await window.phone.request('appMedia', {
          app: state.activeApp,
          kind: state.activeAppKind,
          filter: state.waFilter,
          sort: state.sortBy,
          dir: state.sortDir,
          query: q || undefined,
          offset: 0,
          limit: PAGE_LIMIT,
        });
        const items = (res && res.items) || [];
        state.items = items;
        state.totalItems = (res && res.total) || items.length;
        state.offset = items.length;
        state.hasMore = state.offset < state.totalItems;
        renderItems(items, false);
      }
    } catch (err) {
      showToast(err.message || 'Erro ao carregar arquivos');
      renderItems([], false);
    }
  }

  async function loadMoreMediaPage() {
    if (state.loadingMore || !state.hasMore) return;
    state.loadingMore = true;
    const q = state.searchQuery.trim();
    try {
      let res = null;
      if (state.tab === 'images' || state.tab === 'videos' || state.tab === 'audios') {
        const kindMap = { images: 'image', videos: 'video', audios: 'audio' };
        res = await window.phone.request('media', {
          kind: kindMap[state.tab],
          query: q || undefined,
          sort: state.sortBy,
          dir: state.sortDir,
          offset: state.offset,
          limit: PAGE_LIMIT,
        });
      } else if (state.tab === 'apps' && state.activeApp) {
        res = await window.phone.request('appMedia', {
          app: state.activeApp,
          kind: state.activeAppKind,
          filter: state.waFilter,
          sort: state.sortBy,
          dir: state.sortDir,
          query: q || undefined,
          offset: state.offset,
          limit: PAGE_LIMIT,
        });
      }
      const nextItems = (res && res.items) || [];
      if (nextItems.length === 0) {
        state.hasMore = false;
      } else {
        const startIdx = state.items.length;
        state.items = state.items.concat(nextItems);
        state.offset += nextItems.length;
        state.hasMore = state.offset < ((res && res.total) || state.offset);
        renderItems(nextItems, true, startIdx);
      }
    } catch (_) {
      state.hasMore = false;
    } finally {
      state.loadingMore = false;
    }
  }

  // Duplicates & Junk (Item 9)
  async function loadDuplicatesSection() {
    $('items-container').innerHTML = '';
    $('empty-state').classList.add('hidden');
    $('btn-dup-clean').classList.add('hidden');

    if (state.dupSection === 'dups') {
      state.dupScanning = true;
      $('dup-progress-card').classList.remove('hidden');
      $('dup-progress-label').textContent = 'Listando arquivos…';
      $('dup-progress-fill').style.width = '10%';
      $('dup-summary').textContent = 'Analisando…';
      $('btn-dup-rescan').disabled = true;

      try {
        const res = await window.phone.request('duplicates', { minSize: 10240 });
        state.dupGroups = (res && res.groups) || [];
        preselectDuplicateCopies();
        renderDuplicateGroups();
      } catch (err) {
        $('dup-summary').textContent = err.message || 'Varredura cancelada';
        $('empty-state').classList.remove('hidden');
        $('empty-text').textContent = err.message || 'Nenhum arquivo duplicado analisado';
      } finally {
        state.dupScanning = false;
        $('btn-dup-rescan').disabled = false;
        $('dup-progress-card').classList.add('hidden');
      }
    } else {
      $('dup-summary').textContent = 'Analisando lixo…';
      $('btn-dup-rescan').disabled = true;
      try {
        const res = await window.phone.request('junk', {});
        state.junkItems = (res && res.items) || [];
        state.junkTotalSize = Number(res && res.totalSize) || 0;
        renderJunkList();
      } catch (err) {
        showToast(err.message || 'Erro ao analisar lixo temporário');
      } finally {
        $('btn-dup-rescan').disabled = false;
      }
    }
  }

  function preselectDuplicateCopies() {
    state.dupSelected.clear();
    state.dupGroups.forEach((grp) => {
      const files = Array.isArray(grp.files) ? grp.files : [];
      if (files.length < 2) return;
      let keepIdx = 0;
      files.forEach((f, idx) => {
        const cur = files[keepIdx];
        const fDcim = (f.path || '').toLowerCase().startsWith('/storage/emulated/0/dcim/');
        const cDcim = (cur.path || '').toLowerCase().startsWith('/storage/emulated/0/dcim/');
        if (fDcim && !cDcim) {
          keepIdx = idx;
        } else if (fDcim === cDcim) {
          if ((Number(f.mtime) || Infinity) < (Number(cur.mtime) || Infinity)) {
            keepIdx = idx;
          }
        }
      });
      grp._keepPath = files[keepIdx].path;
      files.forEach((f, idx) => {
        if (idx !== keepIdx) state.dupSelected.add(f.path);
      });
    });
  }

  function renderDuplicateGroups() {
    const container = $('items-container');
    container.innerHTML = '';
    if (state.dupGroups.length === 0) {
      $('dup-summary').textContent = 'Nenhum duplicado encontrado';
      $('btn-dup-clean').classList.add('hidden');
      $('empty-state').classList.remove('hidden');
      $('empty-text').textContent = 'Nenhum arquivo duplicado encontrado acima de 10 KB.';
      return;
    }

    $('empty-state').classList.add('hidden');
    const frag = document.createDocumentFragment();
    state.dupGroups.forEach((grp) => {
      const files = grp.files || [];
      const card = document.createElement('div');
      card.className = 'dup-group';

      const head = document.createElement('div');
      head.className = 'dup-group-head';
      const title = document.createElement('span');
      title.textContent = files.length + ' cópias · ' + formatBytes(grp.size);
      const wasted = document.createElement('span');
      wasted.className = 'dup-group-meta';
      wasted.textContent = formatBytes((files.length - 1) * (Number(grp.size) || 0)) + ' extras';
      head.appendChild(title);
      head.appendChild(wasted);
      card.appendChild(head);

      files.forEach((f) => {
        const row = document.createElement('div');
        row.className = 'dup-copy-row';

        const chkWrap = document.createElement('div');
        chkWrap.className = 'item-check';
        const chk = document.createElement('input');
        chk.type = 'checkbox';
        chk.checked = state.dupSelected.has(f.path);
        const box = document.createElement('span');
        box.className = 'check-box';
        chkWrap.appendChild(chk);
        chkWrap.appendChild(box);

        const thumb = document.createElement('div');
        thumb.className = 'dup-thumb-mini';
        if (isImageItem(f) || isVideoItem(f)) {
          const img = document.createElement('img');
          img.alt = '';
          img.dataset.phonePath = f.path;
          img.dataset.mtime = String(f.mtime || 0);
          thumb.appendChild(img);
          if (thumbObserver) thumbObserver.observe(img);
        } else {
          thumb.innerHTML = getFileSvg(f, 16);
        }

        const info = document.createElement('div');
        info.className = 'file-text-wrap';
        const nm = document.createElement('span');
        nm.className = 'file-title';
        nm.textContent = f.name;
        const pth = document.createElement('span');
        pth.className = 'file-subpath';
        pth.textContent = (f.path || '').replace(ROOT_PATH, '') || '/';
        info.appendChild(nm);
        info.appendChild(pth);

        const dt = document.createElement('div');
        dt.className = 'file-date-cell';
        dt.textContent = formatDate(f.mtime);

        const right = document.createElement('div');
        if (f.path === grp._keepPath) {
          const badge = document.createElement('span');
          badge.className = 'dup-keep-badge';
          badge.textContent = 'Manter';
          right.appendChild(badge);
        }

        row.addEventListener('click', () => {
          if (state.dupSelected.has(f.path)) {
            state.dupSelected.delete(f.path);
            chk.checked = false;
          } else {
            state.dupSelected.add(f.path);
            chk.checked = true;
          }
          updateDuplicatesActionButton();
        });

        row.appendChild(chkWrap);
        row.appendChild(thumb);
        row.appendChild(info);
        row.appendChild(dt);
        row.appendChild(right);
        card.appendChild(row);
      });

      frag.appendChild(card);
    });

    container.appendChild(frag);
    updateDuplicatesActionButton();
  }

  function updateDuplicatesActionButton() {
    let selectedBytes = 0;
    let selectedCount = 0;
    state.dupGroups.forEach((grp) => {
      (grp.files || []).forEach((f) => {
        if (state.dupSelected.has(f.path)) {
          selectedCount++;
          selectedBytes += Number(grp.size) || Number(f.size) || 0;
        }
      });
    });

    $('dup-summary').textContent = state.dupGroups.length + ' grupos';
    const btn = $('btn-dup-clean');
    if (selectedCount > 0) {
      btn.classList.remove('hidden');
      btn.textContent = 'Apagar cópias (' + formatBytes(selectedBytes) + ')';
      btn.dataset.count = String(selectedCount);
      btn.dataset.bytes = String(selectedBytes);
    } else {
      btn.classList.add('hidden');
    }
  }

  function renderJunkList() {
    const container = $('items-container');
    container.innerHTML = '';
    const q = state.searchQuery.trim().toLowerCase();
    const list = q
      ? state.junkItems.filter((it) => (it.path || '').toLowerCase().includes(q))
      : state.junkItems;

    if (list.length === 0) {
      $('dup-summary').textContent = 'Nenhum lixo encontrado';
      $('btn-dup-clean').classList.add('hidden');
      $('empty-state').classList.remove('hidden');
      $('empty-text').textContent = 'Nenhum arquivo temporário, .thumbnails ou pasta vazia encontrada.';
      return;
    }

    $('empty-state').classList.add('hidden');
    $('dup-summary').textContent =
      list.length + ' itens · ' + formatBytes(state.junkTotalSize);
    const btn = $('btn-dup-clean');
    btn.classList.remove('hidden');
    btn.textContent = 'Limpar (' + formatBytes(state.junkTotalSize) + ')';

    const frag = document.createDocumentFragment();
    list.forEach((it) => {
      const row = document.createElement('div');
      row.className = 'file-row';
      const kindLabel =
        it.kind === 'thumbnails'
          ? 'Miniaturas (.thumbnails)'
          : it.kind === 'emptyDir'
          ? 'Pasta vazia'
          : 'Arquivo temporário';
      row.innerHTML =
        '<div></div>' +
        '<div class="file-name-cell">' +
        '<div class="file-icon' + (it.kind === 'emptyDir' ? ' dir' : '') + '">' +
        getFileSvg({ dir: it.kind !== 'temp', name: it.name }) +
        '</div>' +
        '<div class="file-text-wrap"><span class="file-title"></span><span class="file-subpath"></span></div>' +
        '</div>' +
        '<div class="file-size-cell"></div>' +
        '<div class="file-date-cell"></div>' +
        '<div></div>';
      row.querySelector('.file-title').textContent = it.name || kindLabel;
      row.querySelector('.file-subpath').textContent =
        kindLabel + ' · ' + ((it.path || '').replace(ROOT_PATH, '') || '/');
      row.querySelector('.file-size-cell').textContent = formatBytes(it.size);
      row.querySelector('.file-date-cell').textContent = formatDate(it.mtime);
      frag.appendChild(row);
    });
    container.appendChild(frag);
  }

  // Installed Apps (Item 10)
  async function loadInstalledAppsView() {
    $('installed-summary').textContent = 'Carregando aplicativos…';
    const list = await window.phone.request('installedApps', {
      system: state.showSystemApps,
    });
    state.installedApps = Array.isArray(list) ? list : [];
    renderInstalledApps();
  }

  function renderInstalledApps() {
    const container = $('items-container');
    container.innerHTML = '';
    const q = state.searchQuery.trim().toLowerCase();
    let list = state.installedApps;
    if (q) {
      list = list.filter(
        (a) =>
          (a.name || '').toLowerCase().includes(q) ||
          (a.package || '').toLowerCase().includes(q)
      );
    }

    $('installed-summary').textContent = list.length + ' aplicativos';
    if (list.length === 0) {
      $('empty-state').classList.remove('hidden');
      $('empty-text').textContent = 'Nenhum aplicativo encontrado';
      return;
    }
    $('empty-state').classList.add('hidden');

    const frag = document.createDocumentFragment();
    list.forEach((app) => {
      const row = document.createElement('div');
      row.className = 'installed-row';

      const iconWrap = document.createElement('div');
      iconWrap.className = 'installed-icon';
      const img = document.createElement('img');
      img.alt = '';
      img.dataset.appPkg = app.package;
      iconWrap.appendChild(img);
      if (thumbObserver) thumbObserver.observe(img);

      const textWrap = document.createElement('div');
      textWrap.className = 'file-text-wrap';
      const title = document.createElement('span');
      title.className = 'file-title';
      title.textContent = app.name + (app.version ? ' · v' + app.version : '');
      const sub = document.createElement('span');
      sub.className = 'file-subpath';
      sub.textContent = app.package + (app.splitCount > 0 ? ' (Split APKs)' : '');
      textWrap.appendChild(title);
      textWrap.appendChild(sub);

      const sizeEl = document.createElement('div');
      sizeEl.className = 'file-size-cell';
      sizeEl.textContent = formatBytes(app.size);

      const dlBtn = document.createElement('button');
      dlBtn.type = 'button';
      dlBtn.className = 'btn small';
      dlBtn.textContent = 'Baixar APK';
      dlBtn.addEventListener('click', async () => {
        const cleanName = (app.name || app.package).replace(/[<>:"/\\|?*]+/g, '_');
        const ext = app.splitCount > 0 ? 'apks' : 'apk';
        const suggested = cleanName + '_' + (app.version || '1.0') + '.' + ext;
        try {
          const res = await window.phone.downloadApk(app.package, suggested);
          if (res && res.ok === false && res.error) {
            showToast(res.error);
          }
        } catch (err) {
          showToast(err.message || 'Falha ao baixar APK');
        }
      });

      row.appendChild(iconWrap);
      row.appendChild(textWrap);
      row.appendChild(sizeEl);
      row.appendChild(dlBtn);
      frag.appendChild(row);
    });
    container.appendChild(frag);
  }

  // WhatsApp Apps submenu
  async function ensureAppsLoaded() {
    if (state.apps.length === 0) {
      try {
        const list = await window.phone.request('apps', {});
        state.apps = Array.isArray(list) ? list : [];
      } catch (_) {
        state.apps = [{ id: 'whatsapp', name: 'WhatsApp', present: true }];
      }
    }
    if (
      state.activeApp &&
      !state.apps.some((a) => a.id === state.activeApp && a.present !== false)
    ) {
      state.activeApp = null;
    }
    renderAppsSubmenu();
  }

  function renderAppsSubmenu() {
    const holder = $('apps-submenu');
    holder.innerHTML = '';
    const list = state.apps.length
      ? state.apps
      : [{ id: 'whatsapp', name: 'WhatsApp', present: true }];

    const visibleApps = list.filter((app) => app.present !== false || app.id === 'whatsapp');
    visibleApps.forEach((app) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className =
        'nav-subitem' + (state.tab === 'apps' && state.activeApp === app.id ? ' active' : '');
      const dot = document.createElement('span');
      dot.className = 'nav-subitem-dot';
      const label = document.createElement('span');
      label.textContent = app.name;
      btn.appendChild(dot);
      btn.appendChild(label);
      btn.addEventListener('click', () => {
        state.tab = 'apps';
        state.activeApp = app.id;
        state.activeAppKind = 'image';
        state.appsMenuOpen = true;
        document.querySelectorAll('.nav-item').forEach((navBtn) => {
          navBtn.classList.toggle('active', navBtn.dataset.tab === 'apps');
        });
        document.querySelectorAll('[data-app-kind]').forEach((b) => {
          b.classList.toggle('active', b.dataset.appKind === 'image');
        });
        const navAppsBtn = document.querySelector('.nav-apps');
        if (navAppsBtn) navAppsBtn.classList.add('expanded');
        $('apps-submenu').classList.remove('hidden');
        resetTabFiltersAndPosition('apps');
        renderAppsSubmenu();
        syncSubbarsAndControls();
        refreshCurrentView();
      });
      holder.appendChild(btn);
    });
  }

  function renderBreadcrumbs(path, isSearch) {
    const holder = $('breadcrumbs');
    holder.innerHTML = '';

    const rootBtn = document.createElement('button');
    rootBtn.type = 'button';
    rootBtn.className = 'crumb' + (path === ROOT_PATH && !isSearch ? ' current' : '');
    rootBtn.textContent = 'Memória interna';
    rootBtn.addEventListener('click', () => navigateToFolder(ROOT_PATH));
    holder.appendChild(rootBtn);

    if (isSearch) {
      const sep = document.createElement('span');
      sep.className = 'crumb-sep';
      sep.textContent = '›';
      holder.appendChild(sep);

      const sCrumb = document.createElement('span');
      sCrumb.className = 'crumb current';
      sCrumb.textContent = 'Busca: "' + state.searchQuery.trim() + '"';
      holder.appendChild(sCrumb);
      return;
    }

    const rel = path.slice(ROOT_PATH.length).replace(/^\/+/, '');
    if (!rel) return;
    const parts = rel.split('/');
    let accum = ROOT_PATH;

    parts.forEach((part, idx) => {
      accum += '/' + part;
      const targetPath = accum;

      const sep = document.createElement('span');
      sep.className = 'crumb-sep';
      sep.textContent = '›';
      holder.appendChild(sep);

      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'crumb' + (idx === parts.length - 1 ? ' current' : '');
      btn.textContent = part;
      btn.addEventListener('click', () => navigateToFolder(targetPath));
      holder.appendChild(btn);
    });
  }

  function navigateToFolder(path) {
    if (!path.startsWith(ROOT_PATH)) path = ROOT_PATH;
    state.currentPath = path;
    if (state.searchQuery) {
      state.searchQuery = '';
      $('search-input').value = '';
      $('btn-clear-search').classList.add('hidden');
    }
    $('content-scroll').scrollTop = 0;
    refreshCurrentView();
  }

  function renderItems(items, append, startIndexOffset) {
    const container = $('items-container');
    if (!append) {
      container.innerHTML = '';
    }
    const baseIndex = append ? startIndexOffset || 0 : 0;

    if (state.items.length === 0) {
      $('empty-state').classList.remove('hidden');
      $('empty-text').textContent = state.searchQuery
        ? 'Nenhum resultado para "' + state.searchQuery + '"'
        : 'Esta pasta está vazia';
      return;
    }
    $('empty-state').classList.add('hidden');

    const isGrid = currentViewUsesGrid();
    const isSticker = state.tab === 'apps' && state.activeAppKind === 'sticker';
    const frag = document.createDocumentFragment();

    items.forEach((item, localIdx) => {
      const idx = baseIndex + localIdx;
      if (isGrid) {
        frag.appendChild(buildGridCard(item, idx, isSticker));
      } else {
        frag.appendChild(buildListRow(item, idx));
      }
    });

    container.appendChild(frag);
  }

  function buildListRow(item, idx) {
    const row = document.createElement('div');
    row.className = 'file-row' + (state.selectedPaths.has(item.path) ? ' selected' : '');
    row.dataset.path = item.path;
    row.dataset.index = String(idx);
    row.draggable = true;

    const checkWrap = document.createElement('div');
    checkWrap.className = 'item-check';
    const chk = document.createElement('input');
    chk.type = 'checkbox';
    chk.checked = state.selectedPaths.has(item.path);
    const box = document.createElement('span');
    box.className = 'check-box';
    checkWrap.appendChild(chk);
    checkWrap.appendChild(box);

    checkWrap.addEventListener('click', (e) => {
      e.stopPropagation();
      toggleSelectIndex(idx, true, e.shiftKey);
    });
    checkWrap.addEventListener('dblclick', (e) => {
      e.stopPropagation();
    });

    const nameCell = document.createElement('div');
    nameCell.className = 'file-name-cell';
    const icon = document.createElement('div');
    icon.className = 'file-icon' + (item.dir ? ' dir' : '');
    if ((isImageItem(item) || isVideoItem(item)) && thumbObserver) {
      const miniThumb = document.createElement('img');
      miniThumb.className = 'row-thumb-img';
      miniThumb.alt = '';
      miniThumb.dataset.phonePath = item.path;
      miniThumb.dataset.mtime = String(item.mtime || 0);
      icon.appendChild(miniThumb);
      thumbObserver.observe(miniThumb);
    } else {
      icon.innerHTML = getFileSvg(item);
    }

    const textWrap = document.createElement('div');
    textWrap.className = 'file-text-wrap';
    const title = document.createElement('span');
    title.className = 'file-title';
    title.textContent = item.name;
    textWrap.appendChild(title);

    if (state.isGlobalSearch && item.path) {
      const sub = document.createElement('span');
      sub.className = 'file-subpath';
      sub.textContent = item.path.replace(ROOT_PATH, '') || '/';
      textWrap.appendChild(sub);
    }

    nameCell.appendChild(icon);
    nameCell.appendChild(textWrap);

    const sizeCell = document.createElement('div');
    sizeCell.className = 'file-size-cell';
    if (item.dir) {
      sizeCell.textContent = '--';
    } else if (item.duration) {
      sizeCell.textContent = formatDuration(item.duration) + ' · ' + formatBytes(item.size);
    } else {
      sizeCell.textContent = formatBytes(item.size);
    }

    const dateCell = document.createElement('div');
    dateCell.className = 'file-date-cell';
    dateCell.textContent = formatDate(item.mtime);

    const actionsCell = document.createElement('div');
    actionsCell.className = 'file-actions-cell';

    if (isAudioItem(item)) {
      const playBtn = document.createElement('button');
      playBtn.type = 'button';
      playBtn.className = 'row-btn';
      playBtn.title = 'Reproduzir';
      playBtn.innerHTML = '<svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
      playBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        openAudioPlayer(item);
      });
      actionsCell.appendChild(playBtn);
    }

    const dlBtn = document.createElement('button');
    dlBtn.type = 'button';
    dlBtn.className = 'row-btn';
    dlBtn.title = 'Baixar';
    dlBtn.innerHTML = '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>';
    dlBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      triggerDownload([item]);
    });
    actionsCell.appendChild(dlBtn);

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'row-btn del';
    delBtn.title = 'Excluir';
    delBtn.innerHTML = '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>';
    delBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      confirmAndDelete([item.path]);
    });
    actionsCell.appendChild(delBtn);

    row.appendChild(checkWrap);
    row.appendChild(nameCell);
    row.appendChild(sizeCell);
    row.appendChild(dateCell);
    row.appendChild(actionsCell);

    row.addEventListener('click', (e) => {
      if (e.target.closest('.item-check, .row-actions')) return;
      toggleSelectIndex(idx, e.ctrlKey || e.metaKey, e.shiftKey);
    });

    row.addEventListener('dblclick', (e) => {
      if (e.target.closest('.item-check, .row-actions')) return;
      e.stopPropagation();
      openItemAction(item, idx);
    });

    row.addEventListener('dragstart', (e) => handleItemDragStart(e, item));

    return row;
  }

  function buildGridCard(item, idx, isSticker) {
    const card = document.createElement('div');
    card.className =
      'grid-card' +
      (isSticker ? ' checkerboard' : '') +
      (state.selectedPaths.has(item.path) ? ' selected' : '');
    card.dataset.path = item.path;
    card.dataset.index = String(idx);
    card.draggable = true;

    const checkWrap = document.createElement('div');
    checkWrap.className = 'item-check';
    const chk = document.createElement('input');
    chk.type = 'checkbox';
    chk.checked = state.selectedPaths.has(item.path);
    const box = document.createElement('span');
    box.className = 'check-box';
    checkWrap.appendChild(chk);
    checkWrap.appendChild(box);

    checkWrap.addEventListener('click', (e) => {
      e.stopPropagation();
      toggleSelectIndex(idx, true, e.shiftKey);
    });
    checkWrap.addEventListener('dblclick', (e) => {
      e.stopPropagation();
    });

    const thumbWrap = document.createElement('div');
    thumbWrap.className = 'grid-thumb-wrap';

    if (!item.dir && (isImageItem(item) || isVideoItem(item))) {
      const img = document.createElement('img');
      img.className = 'grid-thumb';
      img.alt = item.name || '';
      img.dataset.phonePath = item.path;
      img.dataset.mtime = String(item.mtime || 0);
      thumbWrap.appendChild(img);
      if (thumbObserver) thumbObserver.observe(img);
    } else {
      const holder = document.createElement('div');
      holder.className = 'grid-card-icon-holder' + (item.dir ? ' dir' : '');
      holder.innerHTML = getFileSvg(item, 36);
      const label = document.createElement('span');
      label.className = 'grid-card-ext';
      label.textContent = item.name;
      holder.appendChild(label);
      thumbWrap.appendChild(holder);
    }

    card.appendChild(checkWrap);
    card.appendChild(thumbWrap);

    if (item.duration) {
      const badge = document.createElement('span');
      badge.className = 'grid-badge';
      badge.textContent = formatDuration(item.duration);
      card.appendChild(badge);
    } else {
      const cap = document.createElement('div');
      cap.className = 'grid-caption';
      cap.textContent = item.name;
      card.appendChild(cap);
    }

    card.addEventListener('click', (e) => {
      if (e.target.closest('.item-check')) return;
      toggleSelectIndex(idx, e.ctrlKey || e.metaKey, e.shiftKey);
    });

    card.addEventListener('dblclick', (e) => {
      if (e.target.closest('.item-check')) return;
      e.stopPropagation();
      openItemAction(item, idx);
    });

    card.addEventListener('dragstart', (e) => handleItemDragStart(e, item));

    return card;
  }

  function openItemAction(item, idx) {
    if (item.dir) {
      navigateToFolder(item.path);
      return;
    }
    if (isImageItem(item) || isVideoItem(item)) {
      openViewerAt(idx);
      return;
    }
    if (isAudioItem(item)) {
      openAudioPlayer(item);
      return;
    }
    triggerDownload([item]);
  }

  function toggleSelectIndex(idx, multi, range) {
    const item = state.items[idx];
    if (!item) return;

    if (range && state.lastClickedIndex >= 0 && state.lastClickedIndex < state.items.length) {
      const a = Math.min(state.lastClickedIndex, idx);
      const b = Math.max(state.lastClickedIndex, idx);
      for (let i = a; i <= b; i++) {
        if (state.items[i]) state.selectedPaths.add(state.items[i].path);
      }
    } else if (multi) {
      if (state.selectedPaths.has(item.path)) {
        state.selectedPaths.delete(item.path);
      } else {
        state.selectedPaths.add(item.path);
      }
      state.lastClickedIndex = idx;
    } else {
      state.selectedPaths.clear();
      state.selectedPaths.add(item.path);
      state.lastClickedIndex = idx;
    }

    syncSelectionDOM();
  }

  function selectAllItems() {
    state.items.forEach((it) => state.selectedPaths.add(it.path));
    syncSelectionDOM();
  }

  function clearSelection() {
    state.selectedPaths.clear();
    state.lastClickedIndex = -1;
    syncSelectionDOM();
  }

  function syncSelectionDOM() {
    const count = state.selectedPaths.size;
    const container = $('items-container');
    container.classList.toggle('has-selection', count > 0);

    container.querySelectorAll('[data-path]').forEach((el) => {
      const p = el.dataset.path;
      const sel = state.selectedPaths.has(p);
      el.classList.toggle('selected', sel);
      const input = el.querySelector('input[type="checkbox"]');
      if (input) input.checked = sel;
    });

    $('chk-select-all').checked = state.items.length > 0 && count === state.items.length;
    $('btn-download-top').disabled = count === 0;

    const bulkBar = $('bulk-bar');
    if (count > 0 && state.tab !== 'duplicates' && state.tab !== 'installed') {
      bulkBar.classList.remove('hidden');
      $('bulk-count').textContent =
        count === 1 ? '1 selecionado' : count + ' selecionados';
      $('btn-bulk-rename').classList.toggle('hidden', count !== 1);
    } else {
      bulkBar.classList.add('hidden');
    }
  }

  function handleItemDragStart(e, item) {
    e.preventDefault();
    let paths = Array.from(state.selectedPaths);
    if (!state.selectedPaths.has(item.path)) {
      paths = [item.path];
    }
    const selectedObjs = state.items.filter((it) => paths.includes(it.path));
    const totalSize = selectedObjs.reduce((acc, it) => acc + (Number(it.size) || 0), 0);
    if (totalSize > MAX_DRAG_BYTES) {
      showToast('Arquivos grandes: use Baixar');
      return;
    }
    window.phone
      .dragOut(paths)
      .then((res) => {
        if (res && res.ok === false && res.error) {
          showToast(res.error);
        }
      })
      .catch((err) => {
        showToast(err.message || 'Falha ao arrastar arquivo');
      });
  }

  // Viewer Modal
  async function openViewerAt(idx) {
    const item = state.items[idx];
    if (!item) return;
    state.viewerOpen = true;
    state.viewerIndex = idx;
    $('viewer-scrim').classList.remove('hidden');
    $('viewer-title').textContent = item.name;

    const imgEl = $('viewer-img');
    const vidEl = $('viewer-video');
    vidEl.pause();
    vidEl.removeAttribute('src');
    imgEl.removeAttribute('src');

    const mediaUrl = await window.phone.url('/media', {
      path: item.path,
      mtime: String(item.mtime || 0),
    });

    if (isVideoItem(item)) {
      imgEl.classList.add('hidden');
      vidEl.classList.remove('hidden');
      vidEl.src = mediaUrl;
      vidEl.play().catch(() => {});
    } else {
      vidEl.classList.add('hidden');
      imgEl.classList.remove('hidden');
      imgEl.src = mediaUrl;
    }

    $('viewer-prev').disabled = findAdjacentMediaIndex(idx, -1) === -1;
    $('viewer-next').disabled = findAdjacentMediaIndex(idx, 1) === -1;
  }

  function findAdjacentMediaIndex(fromIdx, step) {
    let i = fromIdx + step;
    while (i >= 0 && i < state.items.length) {
      const it = state.items[i];
      if (isImageItem(it) || isVideoItem(it)) return i;
      i += step;
    }
    return -1;
  }

  function closeViewer() {
    state.viewerOpen = false;
    state.viewerIndex = -1;
    const vidEl = $('viewer-video');
    vidEl.pause();
    vidEl.removeAttribute('src');
    $('viewer-img').removeAttribute('src');
    $('viewer-scrim').classList.add('hidden');
  }

  // Audio Mini Player
  async function openAudioPlayer(item) {
    state.audioItem = item;
    $('audio-player-bar').classList.remove('hidden');
    $('audio-title').textContent = item.name;
    const audio = $('audio-el');
    const url = await window.phone.url('/media', {
      path: item.path,
      mtime: String(item.mtime || 0),
    });
    audio.src = url;
    audio.play().catch(() => {});
  }

  function closeAudioPlayer() {
    const audio = $('audio-el');
    audio.pause();
    audio.removeAttribute('src');
    state.audioItem = null;
    $('audio-player-bar').classList.add('hidden');
  }

  // Dialogs
  function openDialog(opts) {
    return new Promise((resolve) => {
      state.dialogResolve = resolve;
      $('dialog-scrim').classList.remove('hidden');
      $('dialog-title').textContent = opts.title || 'Confirmar';
      $('dialog-text').textContent = opts.text || '';

      const iconEl = $('dialog-icon');
      iconEl.className = 'dialog-icon' + (opts.danger ? ' danger' : '');
      iconEl.innerHTML = opts.danger
        ? '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>'
        : '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>';

      const inputEl = $('dialog-input');
      if (opts.input) {
        inputEl.classList.remove('hidden');
        inputEl.value = opts.initialValue || '';
        inputEl.placeholder = opts.placeholder || '';
        setTimeout(() => {
          inputEl.focus();
          inputEl.select();
        }, 20);
      } else {
        inputEl.classList.add('hidden');
      }

      const confirmBtn = $('dialog-confirm');
      confirmBtn.textContent = opts.confirmText || 'Confirmar';
      confirmBtn.className = 'btn ' + (opts.danger ? 'destructive' : 'primary');
    });
  }

  function closeDialog(result) {
    $('dialog-scrim').classList.add('hidden');
    if (state.dialogResolve) {
      const fn = state.dialogResolve;
      state.dialogResolve = null;
      fn(result);
    }
  }

  // Phone Folder Picker Dialog
  function pickPhoneFolder(titleText) {
    return new Promise((resolve) => {
      state.pickerResolve = resolve;
      state.pickerPath = state.tab === 'folders' ? state.currentPath : ROOT_PATH;
      $('picker-title').textContent = titleText || 'Escolher pasta de destino';
      $('picker-scrim').classList.remove('hidden');
      loadPickerDir(state.pickerPath);
    });
  }

  async function loadPickerDir(path) {
    state.pickerPath = path;
    renderPickerBreadcrumbs(path);
    const listEl = $('picker-list');
    listEl.innerHTML = '';
    try {
      const items = await window.phone.request('list', { path });
      const dirs = (Array.isArray(items) ? items : []).filter((it) => it.dir);
      if (dirs.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'empty-state';
        empty.textContent = 'Nenhuma subpasta aqui';
        listEl.appendChild(empty);
        return;
      }
      dirs.forEach((d) => {
        const row = document.createElement('div');
        row.className = 'picker-folder-row';
        row.innerHTML =
          '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg><span></span>';
        row.querySelector('span').textContent = d.name;
        row.addEventListener('click', () => loadPickerDir(d.path));
        listEl.appendChild(row);
      });
    } catch (err) {
      showToast(err.message || 'Erro ao listar pastas');
    }
  }

  function renderPickerBreadcrumbs(path) {
    const holder = $('picker-breadcrumbs');
    holder.innerHTML = '';
    const rootBtn = document.createElement('button');
    rootBtn.type = 'button';
    rootBtn.className = 'crumb' + (path === ROOT_PATH ? ' current' : '');
    rootBtn.textContent = 'Memória interna';
    rootBtn.addEventListener('click', () => loadPickerDir(ROOT_PATH));
    holder.appendChild(rootBtn);

    const rel = path.slice(ROOT_PATH.length).replace(/^\/+/, '');
    if (!rel) return;
    let accum = ROOT_PATH;
    rel.split('/').forEach((part, idx, arr) => {
      accum += '/' + part;
      const target = accum;
      const sep = document.createElement('span');
      sep.className = 'crumb-sep';
      sep.textContent = '›';
      holder.appendChild(sep);

      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'crumb' + (idx === arr.length - 1 ? ' current' : '');
      b.textContent = part;
      b.addEventListener('click', () => loadPickerDir(target));
      holder.appendChild(b);
    });
  }

  function closePicker(selectedPath) {
    $('picker-scrim').classList.add('hidden');
    if (state.pickerResolve) {
      const fn = state.pickerResolve;
      state.pickerResolve = null;
      fn(selectedPath);
    }
  }

  // File Operations
  async function createNewFolder(baseDir, refreshCallback) {
    const name = await openDialog({
      title: 'Nova pasta',
      text: 'Digite o nome da nova pasta:',
      input: true,
      placeholder: 'Nova pasta',
      confirmText: 'Criar',
    });
    if (!name || !String(name).trim()) return;
    const cleanName = String(name).trim().replace(/[/\\]/g, '_');
    const fullPath = baseDir.replace(/\/+$/, '') + '/' + cleanName;
    try {
      await window.phone.request('mkdir', { path: fullPath });
      if (refreshCallback) refreshCallback(fullPath);
      else refreshCurrentView();
    } catch (err) {
      showToast(err.message || 'Falha ao criar pasta');
    }
  }

  async function renameSingleSelected() {
    if (state.selectedPaths.size !== 1) return;
    const targetPath = Array.from(state.selectedPaths)[0];
    const item = state.items.find((it) => it.path === targetPath);
    const currentName = item ? item.name : targetPath.split('/').pop();

    const newName = await openDialog({
      title: 'Renomear',
      text: 'Novo nome para "' + currentName + '":',
      input: true,
      initialValue: currentName,
      confirmText: 'Renomear',
    });
    if (!newName || !String(newName).trim() || String(newName).trim() === currentName) return;

    try {
      await window.phone.request('rename', {
        path: targetPath,
        name: String(newName).trim(),
      });
      refreshCurrentView();
    } catch (err) {
      showToast(err.message || 'Falha ao renomear');
    }
  }

  async function confirmAndDelete(paths) {
    if (!paths || paths.length === 0) return;
    const count = paths.length;
    const ok = await openDialog({
      title: count === 1 ? 'Excluir item?' : 'Excluir ' + count + ' itens?',
      text:
        count === 1
          ? 'Tem certeza que deseja excluir permanentemente "' +
            paths[0].split('/').pop() +
            '" do celular?'
          : 'Tem certeza que deseja excluir permanentemente ' +
            count +
            ' itens selecionados do celular?',
      danger: true,
      confirmText: 'Excluir',
    });
    if (!ok) return;

    try {
      const res = await window.phone.request('delete', { paths });
      if (res && Array.isArray(res.failed) && res.failed.length > 0) {
        showToast('Alguns itens não puderam ser excluídos');
      }
      if (state.viewerOpen) closeViewer();
      if (state.audioItem && paths.includes(state.audioItem.path)) closeAudioPlayer();
      refreshCurrentView();
    } catch (err) {
      showToast(err.message || 'Falha ao excluir');
    }
  }

  async function moveOrCopySelected(cmd) {
    const paths = Array.from(state.selectedPaths);
    if (paths.length === 0) return;
    const title = cmd === 'move' ? 'Mover para…' : 'Copiar para…';
    const dest = await pickPhoneFolder(title);
    if (!dest) return;

    try {
      const res = await window.phone.request(cmd, { paths, dest });
      if (res && Array.isArray(res.failed) && res.failed.length > 0) {
        showToast('Concluído com ' + res.failed.length + ' falha(s)');
      } else {
        showToast(cmd === 'move' ? 'Itens movidos' : 'Itens copiados');
      }
      refreshCurrentView();
    } catch (err) {
      showToast(err.message || 'Falha na operação');
    }
  }

  async function triggerDownload(itemsOrPaths) {
    if (!itemsOrPaths || itemsOrPaths.length === 0) return;
    const itemObjs = itemsOrPaths.map((x) => {
      if (typeof x === 'string') {
        return state.items.find((it) => it.path === x) || { path: x, dir: false, size: 0 };
      }
      return x;
    });
    const paths = itemObjs.map((it) => it.path);
    const totalBytes = itemObjs.reduce((acc, it) => acc + (Number(it.size) || 0), 0);
    const hasDir = itemObjs.some((it) => !!it.dir);

    // Folders and multi-file batches over 100 MB bundle into a zip; 1 file or small batches save loose.
    const mode = hasDir || (itemObjs.length >= 2 && totalBytes > ZIP_SIZE_THRESHOLD) ? 'zip' : 'plain';

    try {
      const res = await window.phone.download(paths, mode);
      if (res && res.ok === false && res.error) {
        showToast(res.error);
      }
    } catch (err) {
      showToast(err.message || 'Erro ao iniciar download');
    }
  }

  // Transfers Column
  function handleTransferEvent(ev) {
    if (!ev || !ev.id) return;
    state.transfers.set(ev.id, ev);
    renderTransfersPanel();
  }

  function buildTransferCard(t) {
    const card = document.createElement('div');
    card.className = 'xfer-item';

    const top = document.createElement('div');
    top.className = 'xfer-item-top';
    const nameSpan = document.createElement('span');
    nameSpan.className = 'xfer-item-name';
    nameSpan.textContent = (t.dir === 'up' ? '↑ ' : '↓ ') + (t.name || 'Arquivo');
    nameSpan.title = t.name || 'Arquivo';
    top.appendChild(nameSpan);

    if (t.state === 'running' || t.state === 'queued') {
      const cancelBtn = document.createElement('button');
      cancelBtn.type = 'button';
      cancelBtn.className = 'xfer-icon-btn';
      cancelBtn.textContent = 'Cancelar';
      cancelBtn.addEventListener('click', () => window.phone.cancel(t.id));
      top.appendChild(cancelBtn);
    } else if (t.state === 'done' && t.dir === 'down' && t.path) {
      const revBtn = document.createElement('button');
      revBtn.type = 'button';
      revBtn.className = 'xfer-link-btn';
      revBtn.textContent = 'Mostrar na pasta';
      revBtn.addEventListener('click', () => window.phone.reveal(t.path));
      top.appendChild(revBtn);
    }

    const track = document.createElement('div');
    track.className = 'xfer-track';
    const fill = document.createElement('div');
    const pct =
      t.total > 0
        ? Math.min(100, Math.round((Number(t.done) / Number(t.total)) * 100))
        : t.state === 'done'
        ? 100
        : 0;
    fill.className =
      'xfer-fill' +
      (t.state === 'done' ? ' done' : t.state === 'error' || t.state === 'canceled' ? ' error' : '');
    fill.style.width = pct + '%';
    track.appendChild(fill);

    const meta = document.createElement('div');
    meta.className = 'xfer-item-meta';
    const leftMeta = document.createElement('span');
    const rightMeta = document.createElement('span');

    if (t.state === 'queued') {
      leftMeta.textContent = 'Na fila…';
    } else if (t.state === 'running') {
      leftMeta.textContent = formatBytes(t.done) + ' / ' + formatBytes(t.total);
      const spd = Number(t.speed) || 0;
      if (spd > 0 && t.total > t.done) {
        const etaSec = Math.ceil((t.total - t.done) / spd);
        rightMeta.textContent = formatBytes(spd) + '/s · ' + formatDuration(etaSec * 1000);
      } else if (spd > 0) {
        rightMeta.textContent = formatBytes(spd) + '/s';
      }
    } else if (t.state === 'done') {
      leftMeta.textContent = 'Concluído · ' + formatBytes(t.total || t.done);
      if (t.dir === 'up') rightMeta.textContent = 'Enviado';
    } else if (t.state === 'canceled') {
      leftMeta.textContent = 'Cancelado';
    } else if (t.state === 'error') {
      leftMeta.textContent = t.error || 'Falha na transferência';
    }

    meta.appendChild(leftMeta);
    meta.appendChild(rightMeta);

    card.appendChild(top);
    card.appendChild(track);
    card.appendChild(meta);
    return card;
  }

  function renderTransfersPanel() {
    const all = Array.from(state.transfers.values()).reverse();
    const active = all.filter((t) => t.state === 'running' || t.state === 'queued');
    const done = all.filter((t) => t.state !== 'running' && t.state !== 'queued');

    $('xfer-empty').classList.toggle('hidden', all.length > 0);
    $('xfer-clear').classList.toggle('hidden', done.length === 0);

    const activeSection = $('xfer-active-section');
    const activeList = $('xfer-active-list');
    activeList.innerHTML = '';
    if (active.length > 0) {
      activeSection.classList.remove('hidden');
      active.forEach((t) => activeList.appendChild(buildTransferCard(t)));
    } else {
      activeSection.classList.add('hidden');
    }

    const doneSection = $('xfer-done-section');
    const doneList = $('xfer-done-list');
    doneList.innerHTML = '';
    if (done.length > 0) {
      doneSection.classList.remove('hidden');
      done.forEach((t) => doneList.appendChild(buildTransferCard(t)));
    } else {
      doneSection.classList.add('hidden');
    }
  }

  async function loadPcName() {
    if (!window.phone.pcNameGet) return;
    try {
      const res = await window.phone.pcNameGet();
      if (res && res.name) {
        state.pcName = res.name;
        $('pc-name-label').textContent = res.name;
      }
    } catch (_) {}
  }

  function startPcNameEdit() {
    if (state.pcNameEditing) return;
    state.pcNameEditing = true;
    const input = $('pc-name-input');
    input.value = state.pcName || $('pc-name-label').textContent || '';
    $('pc-name-btn').classList.add('hidden');
    input.classList.remove('hidden');
    input.focus();
    input.select();
  }

  function cancelPcNameEdit() {
    if (!state.pcNameEditing) return;
    state.pcNameEditing = false;
    $('pc-name-input').classList.add('hidden');
    $('pc-name-btn').classList.remove('hidden');
  }

  async function savePcNameEdit() {
    if (!state.pcNameEditing) return;
    const raw = $('pc-name-input').value.trim().slice(0, 40);
    cancelPcNameEdit();
    if (!window.phone.pcNameSet) return;
    try {
      const res = await window.phone.pcNameSet(raw);
      if (res && res.name) {
        state.pcName = res.name;
        $('pc-name-label').textContent = res.name;
      }
    } catch (err) {
      showToast((err && err.message) || 'Falha ao salvar nome do PC');
    }
  }

  function applySortChange(by, dir) {
    state.sortBy = by;
    state.sortDir = dir;
    syncSubbarsAndControls();
    if (state.tab === 'folders' || state.tab === 'large') {
      state.items = sortItemsList(state.items);
      initThumbObserver();
      renderItems(state.items, false);
      syncSelectionDOM();
    } else if (
      state.tab === 'images' ||
      state.tab === 'videos' ||
      state.tab === 'audios' ||
      (state.tab === 'apps' && state.activeApp)
    ) {
      refreshCurrentView();
    }
  }

  function bindEvents() {
    $('win-min').addEventListener('click', () => window.phone.minimize());
    $('win-max').addEventListener('click', () => window.phone.toggleMax());
    $('win-close').addEventListener('click', () => {
      window.phone.stop();
      window.phone.close();
    });

    // Net diagnostics popover
    $('net-pill').addEventListener('click', (e) => {
      e.stopPropagation();
      $('net-popover').classList.toggle('hidden');
    });
    document.addEventListener('click', (e) => {
      if (!e.target.closest('#net-diag-wrap')) {
        $('net-popover').classList.add('hidden');
      }
    });

    $('btn-prefix-192').addEventListener('click', () => fillIpPrefix('192.168.'));
    $('btn-prefix-10').addEventListener('click', () => fillIpPrefix('10.0.0.'));
    $('btn-connect-ip').addEventListener('click', () => submitConnectIp());
    let savedAppPath = '';
    $('btn-save-app').addEventListener('click', async () => {
      const btn = $('btn-save-app');
      const status = $('save-app-status');
      btn.disabled = true;
      status.textContent = 'Baixando…';
      $('btn-reveal-app').classList.add('hidden');
      try {
        const res = await window.phone.saveApp();
        if (res && res.ok) {
          savedAppPath = res.path;
          status.textContent = 'Salvo na pasta Downloads como HawkArquivos.apk.';
          $('btn-reveal-app').classList.remove('hidden');
        } else {
          status.textContent = (res && res.error) || 'Não foi possível baixar o app.';
        }
      } catch (err) {
        status.textContent = 'Não foi possível baixar o app.';
      }
      btn.disabled = false;
    });
    $('btn-reveal-app').addEventListener('click', () => { if (savedAppPath) window.phone.reveal(savedAppPath); });
    $('btn-cancel-connect').addEventListener('click', () => cancelConnectIp());
    $('btn-pc-disconnect').addEventListener('click', () => disconnectPhone());

    $('ip-input').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        submitConnectIp();
      } else if (e.key === 'Escape' && state.connecting) {
        e.preventDefault();
        cancelConnectIp();
      }
    });
    $('ip-input').addEventListener('input', () => {
      if (!$('ip-error').classList.contains('hidden')) {
        setIpError('');
      }
    });

    document.querySelectorAll('.nav-item').forEach((btn) => {
      btn.addEventListener('click', () => activateTab(btn.dataset.tab, false));
    });

    // App subtabs (reset filters & scroll per Item 1)
    document.querySelectorAll('[data-app-kind]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const k = btn.dataset.appKind;
        state.activeAppKind = k;
        document.querySelectorAll('[data-app-kind]').forEach((b) => {
          b.classList.toggle('active', b.dataset.appKind === k);
        });
        resetTabFiltersAndPosition('apps');
        syncSubbarsAndControls();
        refreshCurrentView();
      });
    });

    // WhatsApp Recebidos / Enviados filter
    document.querySelectorAll('[data-wa-filter]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const f = btn.dataset.waFilter;
        if (state.waFilter !== f) {
          state.waFilter = f;
          document.querySelectorAll('[data-wa-filter]').forEach((b) => {
            b.classList.toggle('active', b.dataset.waFilter === f);
          });
          refreshCurrentView();
        }
      });
    });

    // Large files threshold
    document.querySelectorAll('[data-min-mb]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mb = Number(btn.dataset.minMb) || 100;
        if (state.largeMinMb !== mb) {
          state.largeMinMb = mb;
          document.querySelectorAll('[data-min-mb]').forEach((b) => {
            b.classList.toggle('active', Number(b.dataset.minMb) === mb);
          });
          refreshCurrentView();
        }
      });
    });

    // Duplicates section switch
    document.querySelectorAll('[data-dup-sec]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const sec = btn.dataset.dupSec;
        if (state.dupSection !== sec) {
          state.dupSection = sec;
          document.querySelectorAll('[data-dup-sec]').forEach((b) => {
            b.classList.toggle('active', b.dataset.dupSec === sec);
          });
          loadDuplicatesSection();
        }
      });
    });

    $('btn-dup-rescan').addEventListener('click', () => loadDuplicatesSection());
    $('btn-dup-cancel').addEventListener('click', () => {
      window.phone.request('cancelScan', {}).catch(() => {});
      $('dup-progress-card').classList.add('hidden');
      state.dupScanning = false;
      $('btn-dup-rescan').disabled = false;
    });

    $('btn-dup-clean').addEventListener('click', async () => {
      if (state.dupSection === 'dups') {
        const paths = Array.from(state.dupSelected);
        if (paths.length === 0) return;
        const bytes = Number($('btn-dup-clean').dataset.bytes) || 0;
        const ok = await openDialog({
          title: 'Apagar ' + paths.length + ' cópias?',
          text:
            'Serão excluídos ' +
            paths.length +
            ' arquivos duplicados e liberados ' +
            formatBytes(bytes) +
            ' no celular.',
          danger: true,
          confirmText: 'Apagar cópias',
        });
        if (!ok) return;
        try {
          await window.phone.request('delete', { paths });
          showToast('Cópias removidas!');
          loadDuplicatesSection();
        } catch (err) {
          showToast(err.message || 'Erro ao apagar cópias');
        }
      } else {
        const paths = state.junkItems.map((it) => it.path);
        if (paths.length === 0) return;
        const ok = await openDialog({
          title: 'Limpar lixo temporário?',
          text:
            'Remover ' +
            paths.length +
            ' itens (' +
            formatBytes(state.junkTotalSize) +
            ') do armazenamento interno?',
          danger: true,
          confirmText: 'Limpar',
        });
        if (!ok) return;
        try {
          await window.phone.request('cleanJunk', { paths });
          showToast('Limpeza concluída!');
          loadDuplicatesSection();
        } catch (err) {
          showToast(err.message || 'Erro ao limpar lixo');
        }
      }
    });

    // Installed system apps toggle
    $('chk-system-apps').addEventListener('change', (e) => {
      state.showSystemApps = !!e.target.checked;
      loadInstalledAppsView();
    });

    // Sortable columns in Grade view
    document.querySelectorAll('#list-header .col-sort').forEach((btn) => {
      btn.addEventListener('click', () => {
        const col = btn.dataset.sort;
        let nextDir = 'asc';
        if (state.sortBy === col) {
          nextDir = state.sortDir === 'asc' ? 'desc' : 'asc';
        }
        applySortChange(col, nextDir);
      });
    });

    // Sort select in Ícones view
    $('sort-select').addEventListener('change', (e) => {
      const parts = String(e.target.value).split(':');
      applySortChange(parts[0] || 'name', parts[1] || 'asc');
    });

    // View mode toggle (saved preference)
    document.querySelectorAll('#view-toggle .view-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.view === 'list' ? 'list' : 'preview';
        if (state.viewMode === mode) return;
        state.viewMode = mode;
        try {
          localStorage.setItem(VIEW_STORAGE_KEY, mode);
        } catch (_) {}
        syncSubbarsAndControls();
        const isGrid = currentViewUsesGrid();
        $('list-header').classList.toggle('hidden', isGrid);
        const container = $('items-container');
        container.className = 'items-container ' + (isGrid ? 'grid-view' : 'list-view');
        initThumbObserver();
        renderItems(state.items, false);
        syncSelectionDOM();
      });
    });

    $('chk-select-all').addEventListener('change', (e) => {
      if (e.target.checked) selectAllItems();
      else clearSelection();
    });

    const searchInput = $('search-input');
    searchInput.addEventListener('input', () => {
      const val = searchInput.value;
      $('btn-clear-search').classList.toggle('hidden', !val);
      if (state.searchDebounce) clearTimeout(state.searchDebounce);
      state.searchDebounce = setTimeout(() => {
        state.searchQuery = val;
        if (state.tab === 'installed') renderInstalledApps();
        else if (state.tab === 'duplicates' && state.dupSection === 'junk') renderJunkList();
        else refreshCurrentView();
      }, 300);
    });

    $('btn-clear-search').addEventListener('click', () => {
      searchInput.value = '';
      $('btn-clear-search').classList.add('hidden');
      state.searchQuery = '';
      if (state.tab === 'installed') renderInstalledApps();
      else if (state.tab === 'duplicates' && state.dupSection === 'junk') renderJunkList();
      else refreshCurrentView();
    });

    $('btn-new-folder').addEventListener('click', () => createNewFolder(state.currentPath));
    $('btn-upload').addEventListener('click', async () => {
      const dest = defaultUploadDestination();
      try {
        const res = await window.phone.uploadPick(dest);
        if (res && res.ok === false && res.error) {
          showToast(res.error);
        }
      } catch (err) {
        showToast(err.message || 'Erro ao enviar arquivos');
      }
    });

    $('btn-download-top').addEventListener('click', () => {
      triggerDownload(Array.from(state.selectedPaths));
    });

    $('btn-refresh').addEventListener('click', () => refreshCurrentView());

    $('btn-bulk-download').addEventListener('click', () => {
      triggerDownload(Array.from(state.selectedPaths));
    });
    $('btn-bulk-move').addEventListener('click', () => moveOrCopySelected('move'));
    $('btn-bulk-copy').addEventListener('click', () => moveOrCopySelected('copy'));
    $('btn-bulk-rename').addEventListener('click', () => renameSingleSelected());
    $('btn-bulk-delete').addEventListener('click', () => {
      confirmAndDelete(Array.from(state.selectedPaths));
    });

    // Audio player
    const audioEl = $('audio-el');
    $('audio-toggle').addEventListener('click', () => {
      if (audioEl.paused) audioEl.play().catch(() => {});
      else audioEl.pause();
    });
    audioEl.addEventListener('play', () => {
      $('audio-icon-play').classList.add('hidden');
      $('audio-icon-pause').classList.remove('hidden');
    });
    audioEl.addEventListener('pause', () => {
      $('audio-icon-pause').classList.add('hidden');
      $('audio-icon-play').classList.remove('hidden');
    });
    audioEl.addEventListener('timeupdate', () => {
      const cur = audioEl.currentTime || 0;
      const dur = audioEl.duration || 0;
      $('audio-cur').textContent = formatDuration(cur * 1000);
      if (dur > 0 && isFinite(dur)) {
        $('audio-dur').textContent = formatDuration(dur * 1000);
        $('audio-seek').value = String((cur / dur) * 100);
      }
    });
    $('audio-seek').addEventListener('input', (e) => {
      const dur = audioEl.duration || 0;
      if (dur > 0 && isFinite(dur)) {
        audioEl.currentTime = (Number(e.target.value) / 100) * dur;
      }
    });
    $('audio-download').addEventListener('click', () => {
      if (state.audioItem) triggerDownload([state.audioItem]);
    });
    $('audio-delete').addEventListener('click', () => {
      if (state.audioItem) confirmAndDelete([state.audioItem.path]);
    });
    $('audio-close').addEventListener('click', () => closeAudioPlayer());

    // Viewer modal
    $('viewer-close').addEventListener('click', () => closeViewer());
    $('viewer-prev').addEventListener('click', () => {
      const prev = findAdjacentMediaIndex(state.viewerIndex, -1);
      if (prev !== -1) openViewerAt(prev);
    });
    $('viewer-next').addEventListener('click', () => {
      const next = findAdjacentMediaIndex(state.viewerIndex, 1);
      if (next !== -1) openViewerAt(next);
    });
    $('viewer-download').addEventListener('click', () => {
      const it = state.items[state.viewerIndex];
      if (it) triggerDownload([it]);
    });
    $('viewer-delete').addEventListener('click', () => {
      const it = state.items[state.viewerIndex];
      if (it) confirmAndDelete([it.path]);
    });

    // Dialogs
    $('dialog-cancel').addEventListener('click', () => closeDialog(null));
    $('dialog-confirm').addEventListener('click', () => {
      const inp = $('dialog-input');
      closeDialog(!inp.classList.contains('hidden') ? inp.value : true);
    });
    $('dialog-input').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        closeDialog($('dialog-input').value);
      }
    });

    $('picker-cancel').addEventListener('click', () => closePicker(null));
    $('picker-confirm').addEventListener('click', () => closePicker(state.pickerPath));
    $('picker-new-folder').addEventListener('click', () => {
      createNewFolder(state.pickerPath, (createdPath) => loadPickerDir(createdPath));
    });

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

    $('xfer-clear').addEventListener('click', () => {
      for (const [id, t] of state.transfers.entries()) {
        if (t.state !== 'running' && t.state !== 'queued') {
          state.transfers.delete(id);
        }
      }
      renderTransfersPanel();
    });

    document.addEventListener('keydown', (e) => {
      const activeTag = document.activeElement ? document.activeElement.tagName : '';
      const inInput = activeTag === 'INPUT' || activeTag === 'TEXTAREA' || activeTag === 'SELECT';

      if (e.key === 'Escape') {
        if (!$('dialog-scrim').classList.contains('hidden')) {
          closeDialog(null);
          return;
        }
        if (!$('picker-scrim').classList.contains('hidden')) {
          closePicker(null);
          return;
        }
        if (state.viewerOpen) {
          closeViewer();
          return;
        }
        if (!$('net-popover').classList.contains('hidden')) {
          $('net-popover').classList.add('hidden');
          return;
        }
        if (inInput && document.activeElement === searchInput && searchInput.value) {
          searchInput.value = '';
          $('btn-clear-search').classList.add('hidden');
          state.searchQuery = '';
          refreshCurrentView();
          return;
        }
        if (state.selectedPaths.size > 0) {
          clearSelection();
          return;
        }
      }

      if (state.viewerOpen) {
        if (e.key === 'ArrowLeft') {
          const prev = findAdjacentMediaIndex(state.viewerIndex, -1);
          if (prev !== -1) openViewerAt(prev);
        } else if (e.key === 'ArrowRight') {
          const next = findAdjacentMediaIndex(state.viewerIndex, 1);
          if (next !== -1) openViewerAt(next);
        }
        return;
      }

      if (inInput || state.connState !== 'connected') return;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
        e.preventDefault();
        selectAllItems();
      } else if (e.key === 'Delete' && state.selectedPaths.size > 0) {
        e.preventDefault();
        confirmAndDelete(Array.from(state.selectedPaths));
      } else if (e.key === 'F2' && state.selectedPaths.size === 1) {
        e.preventDefault();
        renameSingleSelected();
      } else if (e.key === 'Enter' && state.selectedPaths.size === 1) {
        e.preventDefault();
        const p = Array.from(state.selectedPaths)[0];
        const idx = state.items.findIndex((it) => it.path === p);
        if (idx !== -1) openItemAction(state.items[idx], idx);
      } else if (e.key === 'Backspace' && state.tab === 'folders') {
        e.preventDefault();
        if (state.currentPath !== ROOT_PATH) {
          const parent =
            state.currentPath.replace(/\/+$/, '').split('/').slice(0, -1).join('/') || ROOT_PATH;
          navigateToFolder(parent.startsWith(ROOT_PATH) ? parent : ROOT_PATH);
        }
      }
    });

    window.phone.onState((payload) => applyConnectionState(payload));
    window.phone.onTransfer((payload) => {
      handleTransferEvent(payload);
      if (payload && payload.state === 'done' && payload.dir === 'up') {
        refreshCurrentView();
      }
    });

    if (window.phone.onProgress) {
      window.phone.onProgress((p) => {
        if (!p || p.job !== 'duplicates') return;
        $('dup-progress-card').classList.remove('hidden');
        $('dup-progress-label').textContent = p.label || 'Analisando…';
        const pct = p.total > 0 ? Math.min(100, Math.round((p.done / p.total) * 100)) : 25;
        $('dup-progress-fill').style.width = pct + '%';
      });
    }

    if (window.phone.onNet) {
      window.phone.onNet((data) => handleNetDiagnostics(data));
    }

    window.phone.onDragOver((payload) => {
      if (state.connState !== 'connected') return;
      const over = !!(payload && payload.over);
      const overlay = $('drop-overlay');
      if (over) {
        const dest = defaultUploadDestination();
        $('drop-label').textContent = 'Solte para enviar para ' + dest;
        overlay.classList.remove('hidden');
      } else {
        overlay.classList.add('hidden');
      }
    });

    window.phone.onDrop((paths) => {
      $('drop-overlay').classList.add('hidden');
      if (state.connState !== 'connected') return;
      const arr = Array.isArray(paths) ? paths : (paths && paths.paths) || [];
      if (arr.length === 0) return;
      const dest = defaultUploadDestination();
      window.phone.uploadPaths(arr, dest).catch((err) => {
        showToast(err.message || 'Erro ao enviar arquivos soltos');
      });
    });

    if ($('btn-phone-fw-allow') && window.phone.allowFirewall) {
      $('btn-phone-fw-allow').addEventListener('click', async () => {
        const r = await window.phone.allowFirewall().catch(() => null);
        if (r && r.firewall) renderPhoneFirewall(r.firewall);
        showToast(r && r.ok ? 'Porta liberada no firewall!' : (r && r.error) || 'Permissão cancelada ou pendente.');
      });
    }
    if ($('btn-phone-fw-open') && window.phone.openFirewallSettings) {
      $('btn-phone-fw-open').addEventListener('click', () => {
        window.phone.openFirewallSettings().catch(() => {});
      });
    }

    window.addEventListener('beforeunload', () => {
      window.phone.stop();
    });
  }

  function init() {
    initScrollSentinel();
    bindEvents();
    renderTransfersPanel();
    loadPcName();
    initPhoneConnection();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();

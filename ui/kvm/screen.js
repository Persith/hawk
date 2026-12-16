/* Tela do PC pareado — visualizador + controle remoto */
(function () {
  'use strict';

  const $ = (id) => document.getElementById(id);

  const canvas = $('screen-canvas');
  const ctx = canvas.getContext('2d');
  const backCanvas = document.createElement('canvas');
  const backCtx = backCanvas.getContext('2d');
  const viewport = $('viewport');
  const monitorSelect = $('monitor-select');
  const zoomBtn = $('btn-zoom');
  const controlToggle = $('toggle-control');
  const controlHint = $('control-hint');
  const statsPill = $('stats-pill');

  const H264_PROFILES = ['avc1.4D0028', 'avc1.42E01F'];

  const state = {
    status: 'waiting', // waiting | live | denied | stopped | lost
    peerName: 'Outro PC',
    fitMode: true,
    controlOn: false,
    userControlOff: false,
    monitors: [],
    currentMonitor: '',
    codec: 'jpeg', // 'h264' | 'jpeg'
    videoProfile: 'avc1.4D0028',
    probed: null,
    waitingAnnounced: false,
    frameW: 0,
    frameH: 0,
    cx: 0,
    cy: 0,
    cursorVisible: false,
    rttMs: 0,
    lastBitmap: null,
    hasBackFrame: false,
    videoDecoder: null,
    videoLoopGen: 0,
    afterSeq: 0,
    needKeyframe: true,
    lastKeyframeReqAt: 0,
    fetching: false,
    pendingMeta: null,
    frameTimestamps: [],
    pressedCodes: new Set(),
    moveRaf: 0,
    queuedMove: null,
  };

  async function probeSupportedCodecs() {
    if (state.probed) return state.probed;
    if (typeof VideoDecoder !== 'function' || typeof EncodedVideoChunk !== 'function') {
      state.probed = { codecs: ['jpeg'], profiles: [] };
      return state.probed;
    }
    const supported = [];
    for (const codec of H264_PROFILES) {
      try {
        const res = await VideoDecoder.isConfigSupported({
          codec,
          hardwareAcceleration: 'prefer-hardware',
          optimizeForLatency: true,
        });
        if (res && res.supported) supported.push(codec);
      } catch (_) {}
    }
    state.probed = supported.length > 0
      ? { codecs: ['h264', 'jpeg'], profiles: supported }
      : { codecs: ['jpeg'], profiles: [] };
    return state.probed;
  }

  async function announceViewerReady() {
    if (state.waitingAnnounced) return;
    state.waitingAnnounced = true;
    try {
      const probed = await probeSupportedCodecs();
      if (state.status !== 'waiting') return;
      if (window.kvm.screenReady) {
        await window.kvm.screenReady(probed.codecs, probed.profiles);
      }
    } catch (_) {
      state.waitingAnnounced = false;
    }
  }

  function updateTitle() {
    const label = state.peerName ? 'Tela de ' + state.peerName : 'Tela remota';
    $('screen-title').textContent = label;
    document.title = label;
  }

  function updateCanvasLayout() {
    if (state.frameW <= 0 || state.frameH <= 0) return;

    if (state.fitMode) {
      viewport.classList.add('fit-mode');
      viewport.classList.remove('full-mode');
      const pad = 16;
      const vw = Math.max(100, viewport.clientWidth - pad);
      const vh = Math.max(100, viewport.clientHeight - pad);
      const scale = Math.min(vw / state.frameW, vh / state.frameH);
      canvas.style.width = Math.max(1, Math.floor(state.frameW * scale)) + 'px';
      canvas.style.height = Math.max(1, Math.floor(state.frameH * scale)) + 'px';
    } else {
      viewport.classList.remove('fit-mode');
      viewport.classList.add('full-mode');
      canvas.style.width = state.frameW + 'px';
      canvas.style.height = state.frameH + 'px';
    }
  }

  function drawCursorArrow(cxNorm, cyNorm) {
    const x = cxNorm * canvas.width;
    const y = cyNorm * canvas.height;
    const s = Math.max(1, canvas.width / 1280);

    ctx.save();
    ctx.translate(x, y);
    ctx.scale(s, s);
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(0, 17);
    ctx.lineTo(4.3, 13);
    ctx.lineTo(7.4, 19.2);
    ctx.lineTo(9.8, 18);
    ctx.lineTo(6.7, 11.8);
    ctx.lineTo(12.2, 11.8);
    ctx.closePath();

    ctx.lineWidth = 2.2;
    ctx.lineJoin = 'round';
    ctx.strokeStyle = '#111827';
    ctx.stroke();
    ctx.fillStyle = '#ffffff';
    ctx.fill();
    ctx.restore();
  }

  function renderFrameToCanvas() {
    const source = state.codec === 'h264' ? (state.hasBackFrame ? backCanvas : null) : state.lastBitmap;
    if (!source || state.frameW <= 0 || state.frameH <= 0) return;
    if (canvas.width !== state.frameW || canvas.height !== state.frameH) {
      canvas.width = state.frameW;
      canvas.height = state.frameH;
      updateCanvasLayout();
    }
    ctx.drawImage(source, 0, 0, canvas.width, canvas.height);
    if (state.cursorVisible) {
      drawCursorArrow(state.cx, state.cy);
    }
  }

  function updateStatsPill() {
    const now = performance.now();
    state.frameTimestamps = state.frameTimestamps.filter((t) => now - t <= 1000);
    const fps = state.frameTimestamps.length;
    const rttText = state.rttMs > 0 ? state.rttMs + ' ms' : '-- ms';
    statsPill.textContent = fps + ' fps · ' + rttText;
  }

  function renderMonitors() {
    monitorSelect.innerHTML = '';
    if (!Array.isArray(state.monitors) || state.monitors.length <= 1) {
      monitorSelect.classList.add('hidden');
      return;
    }
    state.monitors.forEach((m, idx) => {
      const opt = document.createElement('option');
      opt.value = m.id;
      opt.textContent = (m.name || 'Monitor ' + (idx + 1)) + ' (' + m.width + '×' + m.height + ')';
      if (m.id === state.currentMonitor) {
        opt.selected = true;
      }
      monitorSelect.appendChild(opt);
    });
    monitorSelect.classList.remove('hidden');
  }

  function renderStatusOverlay() {
    const overlay = $('status-overlay');
    const spinner = $('status-spinner');
    const text = $('status-text');
    const sub = $('status-sub');
    const closeBtn = $('btn-overlay-close');

    if (state.status === 'live') {
      overlay.classList.add('hidden');
      canvas.classList.remove('frozen');
      return;
    }

    overlay.classList.remove('hidden');
    closeBtn.classList.toggle('hidden', state.status === 'waiting');
    spinner.classList.toggle('hidden', state.status !== 'waiting');

    if (state.lastBitmap || state.hasBackFrame) {
      canvas.classList.remove('hidden');
      canvas.classList.add('frozen');
    } else {
      canvas.classList.add('hidden');
    }

    if (state.status === 'waiting') {
      text.textContent = 'Aguardando permissão do outro PC…';
      sub.classList.add('hidden');
    } else if (state.status === 'denied') {
      text.textContent = 'O outro PC recusou';
      if (state.reason === 'disabled') {
        sub.textContent = 'A opção de permitir ver a tela está desligada lá.';
        sub.classList.remove('hidden');
      } else if (state.reason === 'timeout') {
        sub.textContent = 'Ninguém respondeu ao pedido dentro de 30 segundos.';
        sub.classList.remove('hidden');
      } else {
        sub.classList.add('hidden');
      }
    } else if (state.status === 'stopped') {
      text.textContent = 'Visualização encerrada';
      sub.textContent = 'O compartilhamento de tela foi interrompido.';
      sub.classList.remove('hidden');
    } else if (state.status === 'lost') {
      text.textContent = 'Conexão perdida';
      sub.textContent = 'A sessão com o outro computador caiu.';
      sub.classList.remove('hidden');
    }
  }

  function applyStatus(st) {
    if (!st || typeof st !== 'object') return;
    if (st.controlOff) {
      // Ctrl+Alt+Esc, caught by Hawk's keyboard hook
      state.userControlOff = true;
      setControl(false);
      return;
    }
    if (typeof st.name === 'string' && st.name.trim()) {
      state.peerName = st.name.trim();
      updateTitle();
    }
    if (Array.isArray(st.monitors)) {
      state.monitors = st.monitors;
      if (typeof st.current === 'string') state.currentMonitor = st.current;
      renderMonitors();
    } else if (typeof st.current === 'string') {
      state.currentMonitor = st.current;
      renderMonitors();
    }
    if (typeof st.state === 'string') {
      const prevStatus = state.status;
      state.status = st.state;
      state.reason = st.reason || '';
      if (state.status !== 'waiting') {
        state.waitingAnnounced = false;
      }
      if (state.status !== 'live') {
        stopVideoPipeline();
        if (state.controlOn) setControl(false);
        if (state.status === 'waiting') {
          if (prevStatus !== 'waiting') state.waitingAnnounced = false;
          announceViewerReady();
        }
      } else {
        // Controlar starts on; it stays off only if the user turned it off in this window
        if (!state.controlOn && !state.userControlOff) {
          setControl(true);
        }
        const nextCodec = st.codec === 'h264' ? 'h264' : 'jpeg';
        const nextProfile = typeof st.profile === 'string' && st.profile ? st.profile : 'avc1.4D0028';
        if (nextCodec === 'h264') {
          startVideoPipeline(nextProfile);
        } else {
          stopVideoPipeline();
          state.codec = 'jpeg';
        }
      }
      renderStatusOverlay();
    }
  }

  function releaseHeldKeys() {
    if (state.pressedCodes.size === 0) return;
    state.pressedCodes.forEach((code) => {
      window.kvm.screenInput({ type: 'key', code, down: false });
    });
    state.pressedCodes.clear();
  }

  function setControl(on) {
    const next = !!on && state.status === 'live';
    if (state.controlOn === next) {
      controlToggle.checked = next;
      return;
    }
    state.controlOn = next;
    controlToggle.checked = next;
    controlHint.classList.toggle('hidden', !next);
    canvas.classList.toggle('controlling', next);

    if (!next) {
      releaseHeldKeys();
      if (state.moveRaf) {
        cancelAnimationFrame(state.moveRaf);
        state.moveRaf = 0;
        state.queuedMove = null;
      }
    }

    // The keyboard goes through Hawk's hook (it also takes the Windows key) only while this window is in front;
    // the switch itself stays on when the window goes to the back
    window.kvm.screenControl(next);
    if (next) {
      viewport.focus();
    }
  }

  function requestKeyframeDebounced() {
    const now = performance.now();
    state.needKeyframe = true;
    if (now - state.lastKeyframeReqAt >= 300) {
      state.lastKeyframeReqAt = now;
      if (window.kvm.screenKeyframe) window.kvm.screenKeyframe();
    }
  }

  function closeVideoDecoderOnly() {
    if (state.videoDecoder) {
      try {
        if (state.videoDecoder.state !== 'closed') state.videoDecoder.close();
      } catch (_) {}
      state.videoDecoder = null;
    }
  }

  function stopVideoPipeline() {
    state.videoLoopGen += 1;
    closeVideoDecoderOnly();
    state.hasBackFrame = false;
    state.afterSeq = 0;
    state.needKeyframe = true;
  }

  function createConfiguredDecoder(gen, profile) {
    closeVideoDecoderOnly();
    const decoder = new VideoDecoder({
      output(frame) {
        if (state.videoLoopGen !== gen) {
          frame.close();
          return;
        }
        const w = frame.displayWidth || frame.codedWidth || state.frameW;
        const h = frame.displayHeight || frame.codedHeight || state.frameH;
        if (w > 0 && h > 0) {
          if (backCanvas.width !== w || backCanvas.height !== h) {
            backCanvas.width = w;
            backCanvas.height = h;
          }
          backCtx.drawImage(frame, 0, 0, w, h);
          state.frameW = w;
          state.frameH = h;
          state.hasBackFrame = true;
        }
        frame.close();

        canvas.classList.remove('hidden');
        if (state.status !== 'live') {
          state.status = 'live';
          renderStatusOverlay();
        }
        renderFrameToCanvas();

        state.frameTimestamps.push(performance.now());
        updateStatsPill();
      },
      error() {
        if (state.videoLoopGen !== gen) return;
        requestKeyframeDebounced();
        try {
          state.videoDecoder = createConfiguredDecoder(gen, state.videoProfile);
        } catch (_) {}
      },
    });

    decoder.configure({
      codec: profile || 'avc1.4D0028',
      hardwareAcceleration: 'prefer-hardware',
      optimizeForLatency: true,
    });
    return decoder;
  }

  function startVideoPipeline(profile) {
    if (state.codec === 'h264' && state.videoDecoder && state.videoProfile === profile) {
      return;
    }
    stopVideoPipeline();
    state.codec = 'h264';
    state.videoProfile = profile || 'avc1.4D0028';
    const gen = ++state.videoLoopGen;

    try {
      state.videoDecoder = createConfiguredDecoder(gen, state.videoProfile);
    } catch (_) {
      state.codec = 'jpeg';
      return;
    }
    runVideoFetchLoop(gen);
  }

  async function runVideoFetchLoop(gen) {
    while (state.videoLoopGen === gen) {
      try {
        const resp = await fetch(
          'http://kvmscreen.localhost/video?after=' + encodeURIComponent(state.afterSeq),
          { cache: 'no-store' },
        );
        if (state.videoLoopGen !== gen) break;
        if (resp.status === 204) continue;
        if (!resp.ok) {
          await new Promise((r) => setTimeout(r, 80));
          continue;
        }

        const buf = await resp.arrayBuffer();
        if (state.videoLoopGen !== gen) break;

        const view = new DataView(buf);
        const bytes = new Uint8Array(buf);
        let offset = 0;

        while (offset + 13 <= bytes.byteLength && state.videoLoopGen === gen) {
          const seq = view.getUint32(offset, false);
          const flags = view.getUint8(offset + 4);
          const tsMs = view.getUint32(offset + 5, false);
          const len = view.getUint32(offset + 9, false);
          offset += 13;
          if (offset + len > bytes.byteLength) break;

          const payload = bytes.subarray(offset, offset + len);
          offset += len;

          const isKey = (flags & 0x01) !== 0;
          if (state.afterSeq > 0 && seq > state.afterSeq + 1) {
            state.needKeyframe = true;
            requestKeyframeDebounced();
          }
          state.afterSeq = Math.max(state.afterSeq, seq);

          if (state.needKeyframe && !isKey) {
            continue;
          }
          if (!state.videoDecoder || state.videoDecoder.state === 'closed') {
            state.videoDecoder = createConfiguredDecoder(gen, state.videoProfile);
          }
          // Backpressure guard: drop delta frames until next keyframe if decoder falls behind
          if (state.videoDecoder.decodeQueueSize > 6 && !isKey) {
            requestKeyframeDebounced();
            continue;
          }

          if (isKey) state.needKeyframe = false;
          try {
            state.videoDecoder.decode(new EncodedVideoChunk({
              type: isKey ? 'key' : 'delta',
              timestamp: tsMs * 1000,
              data: payload,
            }));
            window.kvm.screenAck(seq);
          } catch (_) {
            requestKeyframeDebounced();
          }
        }
      } catch (_) {
        if (state.videoLoopGen !== gen) break;
        await new Promise((r) => setTimeout(r, 80));
      }
    }
  }

  async function processFrameQueue() {
    if (state.fetching) return;
    state.fetching = true;

    while (state.pendingMeta) {
      const meta = state.pendingMeta;
      state.pendingMeta = null;

      if (meta.metaOnly) {
        if (typeof meta.rtt === 'number' && meta.rtt > 0) state.rttMs = meta.rtt;
        updateStatsPill();
        continue;
      }

      if (meta.cursorOnly) {
        state.cx = Number(meta.cx) || 0;
        state.cy = Number(meta.cy) || 0;
        state.cursorVisible = !!meta.cursor;
        if (typeof meta.rtt === 'number' && meta.rtt > 0) state.rttMs = meta.rtt;
        renderFrameToCanvas();
        updateStatsPill();
        continue;
      }

      if (state.codec === 'h264') continue;

      try {
        const resp = await fetch('http://kvmscreen.localhost/frame?seq=' + encodeURIComponent(meta.seq), {
          cache: 'no-store',
        });
        if (!resp.ok) continue;
        const blob = await resp.blob();
        const bitmap = await createImageBitmap(blob);

        if (state.lastBitmap && typeof state.lastBitmap.close === 'function') {
          state.lastBitmap.close();
        }
        state.lastBitmap = bitmap;
        state.frameW = Number(meta.w) || bitmap.width;
        state.frameH = Number(meta.h) || bitmap.height;
        state.cx = Number(meta.cx) || 0;
        state.cy = Number(meta.cy) || 0;
        state.cursorVisible = !!meta.cursor;
        if (typeof meta.rtt === 'number' && meta.rtt > 0) state.rttMs = meta.rtt;

        canvas.classList.remove('hidden');
        if (state.status !== 'live') {
          state.status = 'live';
          renderStatusOverlay();
        }
        renderFrameToCanvas();

        state.frameTimestamps.push(performance.now());
        updateStatsPill();
        window.kvm.screenAck(meta.seq);
      } catch (_) {
        // Ignore transient decode/fetch errors; next frame will recover
      }
    }

    state.fetching = false;
  }

  function pointerToNormalized(e) {
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(1, rect.width);
    const h = Math.max(1, rect.height);
    const x = Math.max(0, Math.min(1, (e.clientX - rect.left) / w));
    const y = Math.max(0, Math.min(1, (e.clientY - rect.top) / h));
    return { x, y };
  }

  function flushQueuedMove() {
    if (!state.queuedMove) return;
    const pt = state.queuedMove;
    state.queuedMove = null;
    window.kvm.screenInput({ type: 'abs-move', x: pt.x, y: pt.y });
  }

  function sendMoveCoalesced(x, y) {
    state.queuedMove = { x, y };
    if (!state.moveRaf) {
      state.moveRaf = requestAnimationFrame(() => {
        state.moveRaf = 0;
        flushQueuedMove();
      });
    }
  }

  function mapMouseButton(btn) {
    switch (btn) {
      case 0: return 'left';
      case 1: return 'middle';
      case 2: return 'right';
      case 3: return 'x1';
      case 4: return 'x2';
      default: return null;
    }
  }

  function bindEvents() {
    $('btn-min').addEventListener('click', () => {
      if (window.kvm.screenMinimize) window.kvm.screenMinimize();
    });
    $('btn-max').addEventListener('click', () => {
      if (window.kvm.screenToggleMax) window.kvm.screenToggleMax();
    });
    $('btn-close').addEventListener('click', () => window.kvm.screenClose());
    $('btn-overlay-close').addEventListener('click', () => window.kvm.screenClose());

    zoomBtn.addEventListener('click', () => {
      state.fitMode = !state.fitMode;
      zoomBtn.textContent = state.fitMode ? 'Ajustar' : '100%';
      zoomBtn.classList.toggle('active', !state.fitMode);
      updateCanvasLayout();
    });

    monitorSelect.addEventListener('change', () => {
      const id = monitorSelect.value;
      if (id) {
        state.currentMonitor = id;
        window.kvm.screenSelect(id);
      }
    });

    controlToggle.addEventListener('change', (e) => {
      state.userControlOff = !e.target.checked;
      setControl(!!e.target.checked);
    });

    window.addEventListener('resize', updateCanvasLayout);

    // Pointer input on canvas
    canvas.addEventListener('pointermove', (e) => {
      if (!state.controlOn || state.status !== 'live') return;
      const { x, y } = pointerToNormalized(e);
      sendMoveCoalesced(x, y);
    });

    canvas.addEventListener('pointerdown', (e) => {
      if (!state.controlOn || state.status !== 'live') return;
      const button = mapMouseButton(e.button);
      if (!button) return;
      e.preventDefault();
      viewport.focus();
      try { canvas.setPointerCapture(e.pointerId); } catch (_) {}
      const { x, y } = pointerToNormalized(e);
      state.queuedMove = null;
      window.kvm.screenInput({ type: 'abs-move', x, y });
      window.kvm.screenInput({ type: 'button', button, down: true });
    });

    canvas.addEventListener('pointerup', (e) => {
      if (!state.controlOn || state.status !== 'live') return;
      const button = mapMouseButton(e.button);
      if (!button) return;
      e.preventDefault();
      try { canvas.releasePointerCapture(e.pointerId); } catch (_) {}
      const { x, y } = pointerToNormalized(e);
      state.queuedMove = null;
      window.kvm.screenInput({ type: 'abs-move', x, y });
      window.kvm.screenInput({ type: 'button', button, down: false });
    });

    canvas.addEventListener('contextmenu', (e) => {
      if (state.controlOn) e.preventDefault();
    });

    canvas.addEventListener('wheel', (e) => {
      if (!state.controlOn || state.status !== 'live') return;
      e.preventDefault();
      const mult = e.deltaMode === 1 ? 120 : 1.2;
      if (e.deltaY !== 0) {
        const mag = Math.max(30, Math.min(360, Math.round(Math.abs(e.deltaY) * mult)));
        const delta = e.deltaY < 0 ? mag : -mag;
        window.kvm.screenInput({ type: 'wheel', delta, horizontal: false });
      }
      if (e.deltaX !== 0) {
        const mag = Math.max(30, Math.min(360, Math.round(Math.abs(e.deltaX) * mult)));
        const delta = e.deltaX > 0 ? mag : -mag;
        window.kvm.screenInput({ type: 'wheel', delta, horizontal: true });
      }
    }, { passive: false });

    // Keyboard input
    window.addEventListener('keydown', (e) => {
      if (!state.controlOn) {
        if (e.code === 'Escape') {
          e.preventDefault();
          window.kvm.screenClose();
        }
        return;
      }

      if (e.code === 'Escape' && e.ctrlKey && e.altKey) {
        e.preventDefault();
        e.stopPropagation();
        setControl(false);
        return;
      }

      if (state.status !== 'live') return;
      e.preventDefault();
      e.stopPropagation();
      if (e.code) {
        state.pressedCodes.add(e.code);
        window.kvm.screenInput({ type: 'key', code: e.code, down: true });
      }
    }, true);

    window.addEventListener('keyup', (e) => {
      if (!state.controlOn || state.status !== 'live') return;
      e.preventDefault();
      e.stopPropagation();
      if (e.code) {
        state.pressedCodes.delete(e.code);
        window.kvm.screenInput({ type: 'key', code: e.code, down: false });
      }
    }, true);

    if (window.kvm.onScreenStatus) {
      window.kvm.onScreenStatus(applyStatus);
    }
    if (window.kvm.onScreenFrame) {
      window.kvm.onScreenFrame((meta) => {
        if (!meta) return;
        state.pendingMeta = meta;
        processFrameQueue();
      });
    }
  }

  async function init() {
    bindEvents();
    try {
      const st = await window.kvm.state();
      if (st && st.screenStatus) {
        applyStatus(st.screenStatus);
      } else {
        if (st && st.screenSession && st.screenSession.name) {
          state.peerName = st.screenSession.name;
          updateTitle();
        }
        announceViewerReady();
      }
    } catch (_) {
      announceViewerReady();
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();

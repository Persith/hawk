/* Controlador da janela kvm-viewing (pedido de tela / pílula de privacidade) */
(function () {
  'use strict';

  const $ = (id) => document.getElementById(id);

  function showMode(mode, name) {
    const cleanName = (name || 'Outro PC').trim() || 'Outro PC';
    const reqEl = $('mode-request');
    const pillEl = $('mode-pill');

    if (mode === 'request') {
      $('request-text').textContent = cleanName + ' quer ver a sua tela';
      $('chk-dont-ask').checked = false;
      pillEl.classList.add('hidden');
      reqEl.classList.remove('hidden');
    } else if (mode === 'pill') {
      $('pill-text').textContent = 'Tela sendo vista por ' + cleanName;
      reqEl.classList.add('hidden');
      pillEl.classList.remove('hidden');
    }
  }

  function applyFromState(st) {
    if (!st || typeof st !== 'object') return;
    if (st.screenSession && st.screenSession.role === 'viewed') {
      showMode('pill', st.screenSession.name);
    } else if (st.screenRequest && st.screenRequest.name) {
      showMode('request', st.screenRequest.name);
    }
  }

  function bindEvents() {
    $('btn-allow').addEventListener('click', () => {
      const dontAsk = !!$('chk-dont-ask').checked;
      window.kvm.screenAnswer(true, dontAsk);
    });

    $('btn-deny').addEventListener('click', () => {
      window.kvm.screenAnswer(false, false);
    });

    $('btn-stop').addEventListener('click', () => {
      window.kvm.screenStop();
    });

    if (window.kvm.onViewingMode) {
      window.kvm.onViewingMode((ev) => {
        if (ev && ev.mode) {
          showMode(ev.mode, ev.name);
        }
      });
    }

    if (window.kvm.onScreenRequest) {
      window.kvm.onScreenRequest((req) => {
        if (req && req.name) {
          showMode('request', req.name);
        }
      });
    }

    if (window.kvm.onState) {
      window.kvm.onState(applyFromState);
    }
  }

  async function init() {
    bindEvents();
    try {
      const st = await window.kvm.state();
      applyFromState(st);
    } catch (_) {}
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();

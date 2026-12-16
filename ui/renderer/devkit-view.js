/* Hawk panel (src/renderer): "Kit Desenvolvedor" screen inside the panel (data-view="devkit").
   Shows one card per tool (same .fm-card style as the full menu); clicking a card or pressing Enter closes the
   panel and opens (or focuses) that tool's independent window (`devkit-<tool>`, `devkit.html?tool=<tool>`). */
(() => {
  const DEVKIT_TOOLS = [
    {
      id: 'cpf',
      title: 'Gerador de CPF',
      sub: 'Gera e valida CPFs por UF, com ou sem pontuação',
      color: '#4b85f8',
      icon: '<rect x="3" y="5" width="18" height="14" rx="2" fill="none" stroke-width="1.9"/><circle cx="9" cy="11" r="2" fill="none" stroke-width="1.9"/><path d="M6.5 15.5c.7-1.2 1.6-1.7 2.5-1.7s1.8.5 2.5 1.7" fill="none" stroke-width="1.9" stroke-linecap="round"/><path d="M14 10h4M14 14h4" fill="none" stroke-width="1.9" stroke-linecap="round"/>',
    },
    {
      id: 'cnpj',
      title: 'Gerador de CNPJ',
      sub: 'Gera e valida CNPJs numéricos ou alfanuméricos',
      color: '#5e5ce6',
      icon: '<path d="M4 20V6a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v14M14 10h4a2 2 0 0 1 2 2v8M8 8h2M8 12h2M8 16h2M2 20h20" fill="none" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    },
    {
      id: 'placa',
      title: 'Placa de Veículo',
      sub: 'Gera e valida placas Mercosul e padrão antigo',
      color: '#30d158',
      icon: '<rect x="2" y="7" width="20" height="10" rx="2" fill="none" stroke-width="1.9"/><path d="M5 9.5h14M6 13h12" fill="none" stroke-width="1.9" stroke-linecap="round"/>',
    },
    {
      id: 'cns',
      title: 'Cartão do SUS',
      sub: 'Números definitivos e provisórios do CNS',
      color: '#64d2ff',
      icon: '<rect x="3" y="5" width="18" height="14" rx="2" fill="none" stroke-width="1.9"/><path d="M12 8.5v7M8.5 12h7" fill="none" stroke-width="2" stroke-linecap="round"/>',
    },
    {
      id: 'cartao',
      title: 'Cartão de Crédito',
      sub: 'Cartões fictícios válidos (Luhn) por bandeira',
      color: '#ff9f0a',
      icon: '<rect x="2" y="5" width="20" height="14" rx="2" fill="none" stroke-width="1.9"/><path d="M2 10h20M6 15h4" fill="none" stroke-width="1.9" stroke-linecap="round"/>',
    },
    {
      id: 'contador',
      title: 'Contador de Caracteres',
      sub: 'Caracteres, palavras, linhas, parágrafos e bytes',
      color: '#bf5af2',
      icon: '<path d="M4 7h16M4 12h11M4 17h14" fill="none" stroke-width="2" stroke-linecap="round"/>',
    },
    {
      id: 'comparador',
      title: 'Comparador de Textos',
      sub: 'Compara dois textos linha a linha e por palavra',
      color: '#ff6b9a',
      icon: '<rect x="3" y="4" width="8" height="16" rx="1.5" fill="none" stroke-width="1.9"/><rect x="13" y="4" width="8" height="16" rx="1.5" fill="none" stroke-width="1.9"/><path d="M5.5 9h3M15.5 13h3" fill="none" stroke-width="1.9" stroke-linecap="round"/>',
    },
    {
      id: 'qrcode',
      title: 'Leitor de QR Code',
      sub: 'Extrai links e textos de imagens ou prints de QR',
      color: '#ffd60a',
      icon: '<rect x="3" y="3" width="7" height="7" rx="1" fill="none" stroke-width="1.9"/><rect x="14" y="3" width="7" height="7" rx="1" fill="none" stroke-width="1.9"/><rect x="3" y="14" width="7" height="7" rx="1" fill="none" stroke-width="1.9"/><path d="M14 14h3v3h-3zM19 14h2v2M14 19h2v2M19 19h2v2" fill="none" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>',
    },
  ];

  let prevView = 'home';
  let activeIdx = 0;

  function launchTool(toolId) {
    if (typeof isServiceOn === 'function' && !isServiceOn('devkit')) return;
    if (typeof panelOff === 'function') {
      panelOff(() => api.devkitOpen(toolId));
    } else {
      setExpanded(false);
      setTimeout(() => api.devkitOpen(toolId), 450);
    }
  }

  function highlightCard(idx) {
    const grid = $('devkitGrid');
    if (!grid) return;
    const cards = [...grid.querySelectorAll('.devkit-card')];
    if (!cards.length) return;
    activeIdx = ((idx % cards.length) + cards.length) % cards.length;
    cards.forEach((c, i) => c.classList.toggle('is-focused', i === activeIdx));
    cards[activeIdx].focus({ preventScroll: true });
  }

  function renderDevkitCards() {
    const grid = $('devkitGrid');
    if (!grid) return;
    grid.replaceChildren(...DEVKIT_TOOLS.map((t, idx) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = `fm-card tools devkit-card${idx === activeIdx ? ' is-focused' : ''}`;
      b.dataset.devkitTool = t.id;
      b.style.setProperty('--fc', t.color);
      b.title = `${t.title} — ${t.sub}`;

      const top = document.createElement('span');
      top.className = 'fm-top';
      const ico = document.createElement('span');
      ico.className = 'fm-ico';
      ico.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${t.icon}</svg>`;
      top.append(ico);

      const text = document.createElement('span');
      text.className = 'fm-text';
      const title = document.createElement('b');
      title.textContent = t.title;
      const sub = document.createElement('small');
      sub.className = 'fm-sub';
      sub.textContent = t.sub;
      text.append(title, sub);

      b.append(top, text);
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        launchTool(t.id);
      });
      b.addEventListener('focus', () => {
        activeIdx = idx;
        grid.querySelectorAll('.devkit-card').forEach((c, i) => c.classList.toggle('is-focused', i === idx));
      });
      return b;
    }));
  }

  function openDevkitView() {
    if (typeof isServiceOn === 'function' && !isServiceOn('devkit')) return;
    prevView = expanded && view && view !== 'devkit' ? view : 'home';
    activeIdx = 0;
    renderDevkitCards();
    pinned = true;
    setView('devkit');
    if (!expanded) setExpanded(true);
    if (api.focus) api.focus(true);
    requestAnimationFrame(() => highlightCard(0));
  }
  window.openDevkitView = openDevkitView;
  window.closeDevkitView = () => {
    const target = prevView && prevView !== 'devkit' ? prevView : 'home';
    prevView = 'home';
    setView(target);
  };

  document.addEventListener('keydown', (e) => {
    if (!expanded || view !== 'devkit') return;
    if (e.target && e.target.closest && e.target.closest('input, textarea')) return;
    const cols = 4;
    const total = DEVKIT_TOOLS.length;
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      highlightCard(activeIdx + 1);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      highlightCard(activeIdx - 1);
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      highlightCard(activeIdx + cols < total ? activeIdx + cols : activeIdx % cols);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      highlightCard(activeIdx - cols >= 0 ? activeIdx - cols : activeIdx + cols * Math.floor((total - 1 - activeIdx) / cols));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const tool = DEVKIT_TOOLS[activeIdx] || DEVKIT_TOOLS[0];
      if (tool) launchTool(tool.id);
    }
  });

  if (api.onServices) {
    api.onServices((map) => {
      if (map && map.devkit === false && view === 'devkit') setView('home');
    });
  }

  renderDevkitCards();
})();

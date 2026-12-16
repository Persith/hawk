/* Hawk · tema "Espírito Etéreo" (etereo). No notch normal, igual ao site (site/style.css, .eyes.etereo):
   brilhos lilás macios que flutuam devagar (cada olho num tempo) e seguem o mouse como o olho padrão.
   O JS só marca o estado; o resto fica no theme.css. */
HawkEyes.register({
  id: 'etereo',
  name: 'Espírito Etéreo',
  color: true,
  glint: false,
  look: 'translate', // the whole eye shifts toward the mouse, like the default one

  mount(eyes, ctx) {
    eyes.forEach((eye, i) => {
      eye.innerHTML = '<div class="et-eye"><i class="et-glow"></i></div>';
      eye.dataset.side = i ? 'right' : 'left';
    });
    const reaction = (s) => (s.scared ? 'scared' : s.picking ? 'picking' : s.alert || s.mood);
    const apply = (s) => eyes.forEach((eye) => {
      eye.dataset.r = reaction(s);
      eye.classList.toggle('glow', s.glow);
      eye.classList.toggle('light', s.light);
      eye.classList.toggle('hold', s.hidden);
      eye.style.setProperty('--pick', s.picking || 'transparent');
    });
    return {
      update(s) { apply(s); },
      destroy() {
        eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('data-r'); e.removeAttribute('data-side'); e.removeAttribute('style'); e.className = 'eye'; });
      },
    };
  },
});

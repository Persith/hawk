/* Hawk · tema "Galáxia" (galaxia). Igual ao site (site/style.css, .eyes.galaxia): íris de nebulosa roxa e azul
   com estrelinhas girando por dentro (cada olho gira para um lado) e uma pupila escura que segue o mouse.
   O JS só move a pupila e marca o estado; o resto fica no theme.css. */
HawkEyes.register({
  id: 'galaxia',
  name: 'Galáxia',
  color: false,
  glint: false,
  look: 'custom',

  mount(eyes, ctx) {
    eyes.forEach((eye, i) => {
      eye.innerHTML = '<div class="gx-eye"><i class="gx-iris"></i><i class="gx-stars"></i><i class="gx-p"></i></div>';
      eye.dataset.side = i ? 'right' : 'left';
    });
    const reaction = (s) => (s.scared ? 'scared' : s.picking ? 'picking' : s.alert || s.mood);
    const apply = (s) => eyes.forEach((eye) => {
      eye.dataset.r = reaction(s);
      eye.classList.toggle('glow', s.glow);
      eye.classList.toggle('hold', s.hidden);
    });
    return {
      update(s) { apply(s); },
      // the pupil goes up to 24% of the iris toward the mouse
      look(l) { eyes.forEach((e) => e.style.setProperty('--gx-t', `${(l.x * 24).toFixed(1)}% ${(l.y * 20).toFixed(1)}%`)); },
      destroy() {
        eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('data-r'); e.removeAttribute('data-side'); e.removeAttribute('style'); e.className = 'eye'; });
      },
    };
  },
});

/* Hawk · tema "Googly Eyes (Olhos Esbugalhados)" (googly). No notch normal, igual ao site (site/style.css,
   .eyes.googly): círculos brancos com a pupila preta que segue o mouse, e uma piscada de vez em quando.
   O JS só move a pupila e marca o estado; o resto fica no theme.css. */
HawkEyes.register({
  id: 'googly',
  name: 'Googly Eyes (Olhos Esbugalhados)',
  color: false,
  glint: false,
  look: 'custom',

  mount(eyes, ctx) {
    eyes.forEach((eye, i) => {
      eye.innerHTML = '<div class="gg-eye"><i class="gg-ball"></i><i class="gg-p"></i></div>';
      eye.dataset.side = i ? 'right' : 'left';
    });
    const reaction = (s) => (s.scared ? 'scared' : s.picking ? 'picking' : s.alert || s.mood);
    const apply = (s) => eyes.forEach((eye) => {
      eye.dataset.r = reaction(s);
      eye.classList.toggle('light', s.light);
      eye.classList.toggle('hold', s.hidden);
    });
    return {
      update(s) { apply(s); },
      // the pupil goes up to 30% of the globe toward the mouse
      look(l) { eyes.forEach((e) => e.style.setProperty('--gg-t', `${(l.x * 30).toFixed(1)}% ${(l.y * 26).toFixed(1)}%`)); },
      destroy() {
        eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('data-r'); e.removeAttribute('data-side'); e.removeAttribute('style'); e.className = 'eye'; });
      },
    };
  },
});

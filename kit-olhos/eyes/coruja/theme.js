/* Hawk · tema "Coruja Observadora" (coruja). No notch normal, igual ao site (site/style.css, .eyes.coruja):
   dois discos âmbar grandes com a pupila escura grande que segue o mouse, e uma piscada de vez em quando.
   O JS só move a pupila e marca o estado; cores e piscada ficam no theme.css. */
HawkEyes.register({
  id: 'coruja',
  name: 'Coruja Observadora',
  color: true,
  glint: false,
  look: 'custom',

  mount(eyes, ctx) {
    eyes.forEach((eye, i) => {
      eye.innerHTML = '<div class="cj-eye"><i class="cj-ball"></i><i class="cj-p"></i></div>';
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
      // the pupil goes up to 22% of the disc toward the mouse
      look(l) { eyes.forEach((e) => e.style.setProperty('--cj-t', `${(l.x * 22).toFixed(1)}% ${(l.y * 18).toFixed(1)}%`)); },
      destroy() {
        eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('data-r'); e.removeAttribute('data-side'); e.removeAttribute('style'); e.className = 'eye'; });
      },
    };
  },
});

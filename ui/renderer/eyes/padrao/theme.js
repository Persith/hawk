/* The Hawk's default eye ("Cápsula com brilho"). All of it is CSS, in hawk-notch.css (body:not(.eyes-custom)):
   this file only registers it. It is the reference for every reaction a theme must have (see LEIA-ME.md). */
HawkEyes.register({
  id: 'padrao',
  name: 'Padrão',
  color: true,
  glint: true,
  colorable: true,
  look: 'translate',
  mount() { return {}; },
});

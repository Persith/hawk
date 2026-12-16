/* MODELO: copie esta pasta para eyes/<id>/, troque o id e o nome, e ponha o id em eyes/temas.js.
   Regras (detalhes no LEIA-ME.md):
   - Tudo do tema fica DENTRO dos dois .eye (eyes[0] esquerdo, eyes[1] direito). Não mexa no #island, no .notch,
     no body nem em classes que o Hawk usa (o núcleo e o Hawk observam essas classes).
   - CSS sempre começando por body[data-eyes="<id>"] (veja theme.css).
   - Cada reação vira uma classe no PRÓPRIO .eye, ou um atributo data-* nele: o CSS faz o resto.
   - destroy() desfaz tudo o que mount() criou. */
HawkEyes.register({
  id: 'modelo',
  name: 'Modelo',
  colorable: false,
  look: 'translate', // ou 'custom' (aí use l.x / l.y em look(), ou as variáveis --look-x / --look-y do .notch)

  mount(eyes, ctx) {
    // o DOM do olho: uma íris e uma pupila em cada .eye
    eyes.forEach((eye, i) => {
      eye.innerHTML = '<i class="iris"><i class="pupil"></i></i>';
      eye.dataset.side = i ? 'right' : 'left';
    });

    // estado -> atributos no .eye (o CSS escolhe o visual de cada um)
    const apply = (s) => eyes.forEach((eye) => {
      eye.dataset.mood = s.mood;                 // idle | working | attention | done | seen
      eye.dataset.alert = s.alert || '';          // battery | timer | whatsapp
      eye.classList.toggle('scared', s.scared);
      eye.classList.toggle('picking', !!s.picking);
      eye.style.setProperty('--pick', s.picking || 'transparent');
      eye.classList.toggle('muted', s.micMuted);
      eye.classList.toggle('music', s.music);
    });

    return {
      update(s) { apply(s); },
      look(l) { /* l.x, l.y de -1 a 1; l.dist; l.speed */ },
      event(name, data) {
        // reação curta: liga uma classe e tira depois da animação
        if (name === 'notify') eyes.forEach((e) => { e.classList.remove('flash'); void e.offsetWidth; e.classList.add('flash'); });
      },
      destroy() { eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('data-mood'); e.removeAttribute('data-alert'); e.removeAttribute('data-side'); e.className = 'eye'; e.removeAttribute('style'); }); },
    };
  },
});

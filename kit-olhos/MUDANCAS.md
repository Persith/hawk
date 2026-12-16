# Mudanças no kit

## Núcleo e lab: nenhuma mudança
`eyes-core.js`, `hawk-notch.css`, `lab.html`, `lab.js` e `lab.css` estão exatamente como vieram. A única mudança fora dos temas é a lista em `eyes/temas.js`, que agora tem os 12 ids (na ordem da seção 5 do LEIA-ME).

## Notas para a integração no Hawk
Nada disso exige mudar o núcleo, mas vale saber:

1. **Ligar e desligar o `frame()`** (`etereo` e `googly`). O LEIA-ME pede que o rastro do etéreo e a física do googly só animem enquanto precisam. Como o núcleo guarda o objeto devolvido por `mount()` e confere `active.api.frame` a cada quadro, esses temas devolvem `frame: null` e fazem `api.frame = frame` quando há algo para animar e `api.frame = null` quando param. O núcleo chama `loop()` depois de `look()`, `event()` e `update()`, então o quadro volta sozinho no próximo movimento/evento. Se um dia o núcleo copiar as funções do objeto (em vez de guardar a referência), esses dois temas deixam de animar — mantenha a referência.
2. **`banguela` e a "Cor dos olhos".** O tema é `colorable: true`, mas trata os padrões do Hawk (`#e9f7ff`, e `#1f2a3a` no painel claro, os valores de `--eye` no `hawk-notch.css`) como "cor não escolhida" e aí usa o verde do desenho. Se o Hawk mudar esses padrões, atualize `DEFAULT_EYE` em `eyes/banguela/theme.js` (ou passe a informação de outro jeito).
3. **`banguela` e as classes do Hawk.** O CSS do formato de cabeça lê (não escreve) estas classes/atributos do `#island`: `collapsed`, `peeking`, `bt-peeking`, `timer-done`, `water-due`, `dragging`, `expanded`, `timer-on`, `mic-muted`, `music`, `wa-msgs`, `data-cc`; e do `body`: `data-edge`, `no-glow`, `light-panel`. Usa as variáveis `--nw`, `--nh`, `--panel` e `--glow`. Se algum nome mudar no Hawk, é lá que se ajusta.
4. **Tamanho dos olhos.** Os temas de olho redondo ou largo limitam `--ew` com `min(..., var(--nw) * 0.2 - var(--eh) * 0.575)`, para os dois olhos caberem em ~40% do notch mesmo com ele alto e estreito. Depende de `--nw` chegar herdado no `.eye` (no lab vem do `:root`).
5. **Navegador.** Os temas usam recursos do Chromium atual (WebView2): propriedades individuais de transform (`translate`, `rotate`, `scale`), a propriedade CSS `d` (a pupila do gato, do dragão e do Banguela muda de forma por transição), `color-mix()`, `:not()` com lista e `mask`.

## Como os temas foram testados
Cada tema foi rodado no `lab.html` (Edge headless dirigido por script) passando por: os 10 estados, todos os controles extras (música, mic, sem internet, CPU, foco, ocioso, graves nos 3 modos), os eventos (`notify`, `shake`, e os que o núcleo gera), mouse lento e rápido, altura 24/34/48, largura 120/168/260, embaixo, sem luz e painel claro. Em todos: nenhum erro no console; com o painel aberto nenhuma animação nem transição do tema fica rodando e nenhum `requestAnimationFrame` é chamado; com `prefers-reduced-motion` nenhuma animação contínua; e trocando de tema várias vezes não sobra nada (DOM, atributos, classes, estilos, timers, animações).

Largura medida dos dois olhos juntos (notch retangular): no máximo 40% do notch em 168×34, 168×48, 120×34, 120×48 e 260×24 (no 168×34, de 20% a 32% conforme o tema). O olho padrão do Hawk chega a 52% em 120×48.

## Prints (`prints/`)
- `<id>-<reação>.png`: as 7 reações pedidas (idle, working, attention, done, whatsapp, battery, scared) de cada tema, tiradas do lab com zoom 3x.
- `<id>-todas.png`: uma folha por tema com as 10 reações e as variações (painel claro, embaixo, tamanho real, e as reações próprias do tema; no Banguela, os ícones ligados e os tamanhos extremos).
- `_visao-geral.png`: os 12 temas lado a lado nas 7 reações.

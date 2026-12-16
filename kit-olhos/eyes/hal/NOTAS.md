# Lente de Câmera — `hal`

Lente redonda: aro metálico, vidro escuro convexo (um reflexo curvo e um ponto de brilho) e um núcleo que brilha em degradê radial com o centro quase branco. Um obturador de 6 lâminas (SVG) fica em volta do núcleo. `look: 'custom'`, `colorable: false`.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | vermelho escuro e calmo `#c8170d`, "respirando" devagar; de tempos em tempos o obturador fecha e abre (piscada) |
| trabalhando | laranja `#ff8a3d`; o núcleo varre de um lado para o outro |
| pedindo você | âmbar `#ffb020`; pulso forte de 1 s |
| terminou | azul `#4b9bff`; uma lâmina sobe por baixo e o núcleo vira um arco que "sorri" |
| visto | verde `#34c759`; o mesmo sorriso |
| WhatsApp | verde `#25d366`; a lente direita dá uma piscadela com o obturador a cada 2,8 s |
| temporizador | amarelo `#ffc53d`, pulso de 1 s |
| bateria | vermelho vivo `#ff3b30`, pulso de 1 s (bem diferente do vermelho escuro e parado do idle) |
| Coletor de Cor | o núcleo vira um disco da cor exata, sem o centro branco |
| arrastado | o diafragma abre ao máximo e a lente treme; o núcleo encolhe num ponto claro que olha de um lado a outro |

## Microfone, graves e mouse
- **Mic mudo:** as lâminas fecham (translação + giro de cada lâmina, 300 ms `ease-out`) até deixar só um furinho. Com algo urgente ligado (atenção, WhatsApp, temporizador, bateria) o furo fica maior para a cor do alerta continuar clara; no Coletor de Cor e no medo o diafragma não fecha.
- **Graves:** com `audioLevel` medido, o brilho do núcleo cresce com o nível. Com `audioLevel: null` e música tocando, um pulso sintético de 120 bpm (0,5 s).
- **Mouse:** a lente fica parada; o núcleo vira para o cursor e o reflexo do vidro desliza para o lado oposto (profundidade).

## Outros
- `light: true`: o aro fica prateado; o vidro continua escuro (contraste alto no painel claro).
- `glow: false`: sem o brilho colorido em volta da lente (o brilho interno do núcleo continua, faz parte da lente).
- `edge: bottom`: nada muda. `hidden`: animações pausadas. `prefers-reduced-motion`: sem respiração, piscada, pulsos, varredura e tremor (o obturador do mic continua, é uma reação de estado).

## Ficou de fora
- Nada do que foi pedido. O `notify` não tem efeito próprio (os alertas já pulsam).

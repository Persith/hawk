# Gato / Felino Noturno — `gato`

Olho amendoado (canto de fora mais alto), íris esmeralda com o centro dourado (escolhi os dois: verde no idle, dourado inteiro trabalhando) e pupila em fenda vertical. A forma da pupila é o `d` de um `<path>` (sempre 2 curvas), então o CSS faz a fenda virar círculo com transição. `look: 'custom'`, `colorable: false`.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | esmeralda `#2bd67b` com centro dourado, fenda vertical; pisca (a pálpebra desce até a de baixo) |
| trabalhando | dourado `#ffc23a`; o olhar vai de um lado para o outro |
| pedindo você | âmbar `#ffb020`, fenda bem fina (alerta), pulso de 1 s |
| terminou | olhos semicerrados e contentes, azul `#4b9bff`, pupila mais redonda; "piscada lenta" de gato satisfeito |
| visto | semicerrados (um pouco menos), verde `#34c759`, calmo |
| WhatsApp | verde `#25d366`; o olho direito dá uma piscadela a cada 2,8 s |
| temporizador | amarelo `#ffc53d`, fenda fina, pulso de 1 s |
| bateria | vermelho `#ff3b30`, fenda fina, pulso de 1 s |
| Coletor de Cor | a íris inteira na cor exata, com uma fenda fina (para aparecer bem a cor) |
| arrastado | pupilas totalmente redondas, olho arregalado, pelos arrepiados (um contorno em zigue-zague) e tremor |

## Dilatar
- A pupila fica **bem redonda e grande** (transição rápida, ~220 ms) quando o cursor chega muito perto (`look.dist` < 60 px), quando uma música começa (evento `music` tocando: por ~2 s) ou com `audioLevel` > 0,6 enquanto toca música. Volta à fenda devagar (~600 ms).
- Nos alertas a fenda fina tem prioridade sobre a dilatação.

## Outros
- **Mouse:** o globo (íris + pupila) gira um pouco para o cursor, e a pupila vai um pouco mais.
- `light: true`: contorno escuro mais grosso em volta do amendoado. `glow: false`: sem brilho em volta.
- `edge: bottom`: nada muda. `hidden`: animações pausadas. `prefers-reduced-motion`: sem piscar, pulso, olhar de lado a lado e tremor; as formas (fenda, círculo, semicerrado) continuam.

## Ficou de fora
- Nada do que foi pedido.

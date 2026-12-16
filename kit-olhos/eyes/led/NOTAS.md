# Matriz de LED (8-bit) — `led`

Cada olho é uma grade 7×7 de LEDs redondos (DOM: 49 `<i>` em `display: grid`). Um disco aceso fraco faz o corpo do olho e uma pupila 3×3 bem acesa faz o olhar; os LEDs apagados guardam um brilho residual. O JS só decide quais LEDs acendem (classes `.dim` / `.on`); cor, brilho e piscadas estão no CSS. `look: 'custom'`, `colorable: false`.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | azul-robô `#5fdcff`; a pupila segue o mouse; pisca apagando a grade linha por linha, de cima para baixo |
| trabalhando | laranja `#ff8a3d`; a pupila varre de um lado para o outro, pulando de célula em célula |
| pedindo você | âmbar `#ffb020`; "!" nos dois olhos alternando com a pupila (1,3 s / 1 s), pulso de 1 s |
| terminou | azul `#4b9bff`; coração por 2 s depois do evento `done`, depois "^" |
| visto | verde `#34c759`; "^" |
| WhatsApp | verde `#25d366`; o olho esquerdo alterna "!" (2 s) e pupila (3 s); o direito dá uma piscadela (linha por linha) a cada 2,8 s |
| temporizador | amarelo `#ffc53d`; "!" alternando com a pupila, pulso de 1 s |
| bateria | vermelho `#ff3b30`; "!" alternando com a pupila, pulso de 1 s |
| Coletor de Cor | o disco inteiro aceso na cor exata, sem pupila e sem brilho em volta |
| arrastado | disco branco com uma pupila de 1 LED que pula de um lado a outro, tremendo |

## Mouse e mini-ícones
- **Mouse:** `look.x/y` vira a célula mais próxima (−2..2): a pupila salta de pixel em pixel, sem deslizar.
- **Ícones** (só por cima dos estados calmos — parado, trabalhando, terminou, visto —, para nunca esconder um alerta): "X" piscando sem internet (2 s de X, 3 s de olho); "Z" com `idleSeconds` ≥ 120 (olho esquerdo fechado, "Z" piscando no direito); nota musical com `music` (no olho esquerdo, 2 s / 3 s).
- Um tique de 10 Hz roda só enquanto algo muda sozinho (ícones, varredura, medo) e para quando o notch some.

## Outros
- `light: true`: o idle fica num azul mais escuro `#0b86c4` e os LEDs apagados ficam cinza-claros. `glow: false`: sem o brilho em volta.
- `edge: bottom`: nada muda. `hidden`: tique parado e animações pausadas. `prefers-reduced-motion`: sem piscar, pulsos, tremor, varredura e "X"/"Z" piscando (os ícones ficam parados); a pupila continua seguindo o mouse.

## Ficou de fora
- `audioLevel` não é usado (a nota musical aparece com `music`).

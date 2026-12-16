# Cyberpunk / HUD Tático — `cyber`

Íris de 3 anéis concêntricos em neon (segmentos, marcas de mira e um par de "colchetes") sobre uma telinha escura com scanline e uma faixa de varredura. `look: 'custom'`, `colorable: false`. Desenho em SVG (viewBox −50..50), olho redondo.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | ciano `#2ef2ff`; o anel pontilhado gira devagar, a faixa de scan desce, pisca a cada ~5,5 s |
| trabalhando | magenta `#ff2bd6`; os anéis giram e o núcleo varre de um lado para o outro |
| pedindo você | âmbar `#ffb020`; pulso forte de 1 s e o anel externo gira rápido |
| terminou | azul `#4b9bff`; no evento `done` os anéis se fecham num "check" (~1,7 s) e depois fica um arco feliz |
| visto | verde `#34c759`; arco feliz, sem o check |
| WhatsApp | verde `#25d366`; o olho direito pisca a cada 2,8 s |
| temporizador | amarelo `#ffc53d`, pulso de 1 s |
| bateria | vermelho `#ff3b30`, pulso de 1 s |
| Coletor de Cor | o núcleo cresce e vira uma amostra da cor exata (contorno fino claro para cores escuras) |
| arrastado | anéis brancos girando rápido e tremendo; núcleo pequeno olhando de um lado a outro |

## Mouse e eventos
- Os anéis giram em sentidos opostos: o JS acumula um ângulo a partir de `look.x` e da velocidade (`--cy-a`) e o CSS suaviza (0,5 s). O núcleo (e um pouco o anel interno) desliza para o cursor por `--look-x/--look-y`.
- `notify`: glitch horizontal de 250 ms — duas cópias do desenho aparecem em fatias deslocadas (`clip-path` + `translate`) e o desenho se separa em RGB. `done`: o check.

## Outros
- `edge: bottom`: nada muda (o desenho é simétrico).
- `glow: false`: sem o brilho neon em volta. `light: true`: a telinha continua escura (é um visor), então o neon mantém o contraste; ganha um contorno escuro fino.
- `hidden`: todas as animações pausadas. `prefers-reduced-motion`: sem giro contínuo, scan, piscar, pulso, tremor e glitch; cores e formas continuam.

## Ficou de fora
- Música, microfone, internet e os sinais ainda não medidos não mudam nada neste tema (não foram pedidos para ele).

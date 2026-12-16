# Espectro de Áudio (Equalizer) — `equalizer`

Cada olho são 4 barras verticais finas (altura por `scale` Y, só transform). `look: 'custom'`, `colorable: false`.

## Sem áudio / com áudio
- **Sem música:** as barras desenham um olho (mais altas no meio). Com o mouse, o pico das barras (a "pupila") anda para o lado do cursor e as barras **inclinam** na direção dele; o olhar vertical sobe/desce o conjunto. No idle as barras têm um degradê frio (ciano → violeta).
- **Com música e `audioLevel` medido:** equalizador real — cada barra segue o nível com uma variação própria e suavização (transição de 90 ms).
- **Com música e `audioLevel: null`:** as 4 barras dançam em alturas e fases diferentes, como as barrinhas do próprio Hawk.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | olho de barras em degradê frio, segue o mouse, pisca |
| trabalhando | laranja `#ff8a3d`; uma onda corre pelas barras |
| pedindo você | âmbar `#ffb020`, todas no máximo, piscando (1 s) |
| terminou | azul `#4b9bff`; as barras se alinham num arco feliz (^) |
| visto | verde `#34c759`; o mesmo arco |
| WhatsApp | verde `#25d366`; o olho direito pisca a cada 2,8 s |
| temporizador | amarelo `#ffc53d`, todas no máximo, piscando (1 s) |
| bateria | vermelho `#ff3b30`, todas no máximo, piscando (1 s) |
| Coletor de Cor | barras mais largas e altas na cor exata |
| arrastado | barras brancas pulando em alturas aleatórias, tremendo |
| microfone mudo | barras baixas e acinzentadas (só por cima dos estados calmos; alerta mantém a cor) |

## Outros
- `light: true`: degradê do idle mais escuro. `glow: false`: sem brilho em volta.
- `edge: bottom`: nada muda. `hidden`: animações pausadas. `prefers-reduced-motion`: sem piscar, onda, dança, pulsos e saltos (as alturas medidas e a inclinação com o mouse continuam).

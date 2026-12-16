# Dragão Elemental — `dragao`

Olho de réptil com pálpebra superior pesada e inclinada (cenho), coberta por uma textura sutil de escamas (padrão SVG embutido, baixa opacidade, só na pálpebra), e íris incandescente (degradê radial com núcleo claro e um "fogo" que tremula por cima). Pupila em fenda. `look: 'custom'`, `colorable: false`.

## Elementos (reação própria do tema)

| elemento | quando | visual |
|---|---|---|
| fogo | `cpuBusy` ou, enquanto não é medido, `mood: working` | laranja `#ff7a1a`, fogo tremulando rápido e brasas subindo |
| gelo | `focus` ou microfone mudo ("modo silencioso") | azul-claro `#9be7ff`, o fogo congela, cristais cintilando em volta |
| trovão | evento `notify` do WhatsApp, por ~3 s | roxo `#9b5cff` com faíscas em zigue-zague e clarões; depois segue o verde obrigatório |

Prioridade: trovão > fogo > gelo. Cores e partículas trocam em ~500 ms (transições). Os elementos só tingem os estados calmos (parado, trabalhando); nos alertas valem as cores obrigatórias, e em terminou/visto as partículas aparecem por cima do azul/verde.

## Reações

| situação | o que o tema faz |
|---|---|
| parado | ouro incandescente (`#fff2c0` → `#ffb02e` → `#b8380a`), fogo calmo; pisca |
| trabalhando | fogo (ver acima); o olhar vai de um lado para o outro |
| pedindo você | âmbar `#ffb020`, pálpebra levantada, fenda fina, pulso de 1 s |
| terminou | azul `#4b9bff`; a pálpebra de baixo sobe e o olho vira um arco feliz (^) |
| visto | verde `#34c759`; o mesmo arco |
| WhatsApp | trovão roxo por ~3 s na chegada, depois verde `#25d366`; o olho direito pisca a cada 2,8 s |
| temporizador | amarelo `#ffc53d`, fenda fina, pulso de 1 s |
| bateria | vermelho `#ff3b30`, fenda fina, pulso de 1 s |
| Coletor de Cor | a íris inteira na cor exata (sem o fogo por cima), fenda fina |
| arrastado | olhos arregalados com sobrancelhas de medo, pupila minúscula, íris pálida, tremor |

## Outros
- **Mouse:** o globo e a pupila viram para o cursor.
- `light: true`: contorno mais grosso; cristais de gelo e faíscas em tons mais escuros para aparecer no claro. `glow: false`: sem brilho em volta.
- `edge: bottom`: nada muda. `hidden`: animações pausadas. `prefers-reduced-motion`: sem tremulação, partículas animadas, piscar, pulsos e tremor; as cores dos elementos continuam.

# Minimalista E-Ink — `eink`

Só contorno fino (≈1 px no tamanho real), preto e branco puro: traço branco no painel escuro, preto no painel claro. Sem sombra, brilho nem degradê (ignora "Luz em volta"). O humor vem da **pálpebra**: uma linha reta por cima de cada olho; tudo o que fica acima dela some (um `clipPath` que anda junto com a linha). `look: 'custom'`, `colorable: false`.

## Reações

| situação | pálpebra / olho |
|---|---|
| parado | reta, meio aberta; pisca de vez em quando (fecha e abre "seco", sem meio-termo) |
| trabalhando | baixa e um pouco inclinada para dentro (foco) |
| pedindo você | totalmente aberta (a linha vira uma sobrancelha levantada) e um "refresh" seco a cada 1 s |
| terminou | o olho vira um arco feliz |
| visto | arco feliz mais fino e baixo (mais calmo) |
| WhatsApp | traço verde `#25d366`; o olho direito dá uma piscadela a cada 2,8 s |
| temporizador | traço amarelo `#ffc53d`, aberto, "refresh" a cada 1 s |
| bateria | traço vermelho `#ff3b30`, aberto, "refresh" a cada 1 s |
| Coletor de Cor | o olho é preenchido com a cor exata (o único preenchimento do tema) |
| arrastado | arregalado, sobrancelhas de preocupação, pupila pequena pulando de um lado a outro |

## Detalhes
- Nos alertas, só o traço muda de cor (sem preenchimento, sem brilho), como pedido.
- A pupila segue o mouse com transição curta (150 ms); todas as mudanças de estado levam ~150 ms. O "piscar" e o medo usam `steps`, para parecer tinta eletrônica.
- `edge: bottom`: nada muda. `hidden`: animações pausadas. `prefers-reduced-motion`: sem piscar, "refresh" e pupila pulando.

## Ficou de fora
- Por ser minimalista, não reage a música, mic, internet nem aos sinais ainda não medidos.

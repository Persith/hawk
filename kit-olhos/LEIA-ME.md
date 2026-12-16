# Hawk · kit de olhos personalizados

Este kit serve para criar **12 temas de olhos** para o Hawk, fora do projeto dele. Quem for fazer (você ou o Claude Code na sua conta) trabalha só nesta pasta e devolve um `.zip`. Depois, o Claude do Hawk coloca os temas no app.

> **Para o Claude Code que for fazer o trabalho:** leia este arquivo inteiro antes de começar. Siga a seção "Arquitetura" à risca, porque os temas vão para o Hawk do jeito que saírem daqui. Teste cada tema no `lab.html` em todas as reações da tabela "Reações obrigatórias". Entregue como descrito em "Entrega". Não acesse a internet para buscar imagens prontas: todo desenho é feito com CSS, SVG ou canvas, por você.

---

## 1. O que é o Hawk (o mínimo para este trabalho)

O Hawk é um "notch" para Windows, uma ilha preta grudada no topo (ou embaixo) da tela, com dois olhos.

- **Tecnologia:** é feito em **Tauri**. A parte de sistema é em Rust e as telas são HTML/CSS/JS rodando no **WebView2**, o Chromium do Windows.
- **Onde ficam os olhos:** inteiramente na parte web. **Ninguém precisa de Rust nem de compilar nada aqui.**
- **Como os olhos reagem:** o Rust manda eventos para a página (o Claude Code trabalhando, mensagem do WhatsApp, bateria fraca, música, etc.). A página liga **classes e atributos no elemento `#island`**, e o CSS muda os olhos.
- **O que o kit copia:** o `hawk-notch.css` reproduz o notch fechado do Hawk, com os mesmos tamanhos, cores e reações.

Tamanhos reais (importante: **os olhos são pequenos**):

| | padrão | faixa (o usuário ajusta em Ajustes > Tamanho) |
|---|---|---|
| notch | 168 × 34 px | largura 120–260, altura 24–48 |
| olho (altura `--eh`) | **15 px** | 10–22 px (44% da altura do notch) |
| olho padrão (largura) | 8 px | 55% da altura |

Na tela real o olho tem uns 15 px de altura, e o lab mostra com **zoom 3x** só para facilitar o trabalho. **Desligue o zoom de vez em quando** para ver se o desenho continua legível no tamanho real. Detalhe que só aparece no zoom não conta.

Os olhos também precisam caber no meio do notch. À esquerda fica um ícone (Claude ou WhatsApp) e à direita as barrinhas da música, cada um a ~12 px da borda. Mantenha os dois olhos juntos em no máximo **~40% da largura do notch**, centralizados.

---

## 2. O que tem no kit

```
kit-olhos/
  LEIA-ME.md          este guia
  lab.html, lab.js, lab.css   o laboratório: o notch com botões para todas as reações
  hawk-notch.css      a cópia do notch e do olho padrão do Hawk (NÃO edite)
  eyes-core.js        o núcleo que liga os temas ao notch (NÃO mude a API; veja seção 3)
  eyes/
    temas.js          a lista de temas carregados (adicione os seus aqui)
    padrao/           o olho padrão (a referência de todas as reações)
    _modelo/          um tema de exemplo para copiar
  referencias/
    banguela-notch.png  o desenho de como o notch e os olhos do Banguela devem ficar
```

### Rodar o laboratório

O lab precisa ser aberto por um servidor local, não com dois cliques no arquivo. Na pasta `kit-olhos`:

```bash
python -m http.server 5180
```

Depois abra `http://localhost:5180/lab.html`.

- **Escolher o tema:** use o menu à direita. Também dá para abrir direto com `lab.html?tema=cyber`.
- **Mouse:** mexer o mouse pela página faz os olhos seguirem.
- **Reações:** os controles ligam cada estado do Hawk.
- **Bloco "Ainda não medidos pelo Hawk":** simula sinais que o Hawk ainda não mede (veja a seção 4).

---

## 3. Arquitetura (como cada tema tem que ser feito)

### 3.1 Um tema = uma pasta

```
eyes/<id>/
  theme.js     registra o tema: HawkEyes.register({...})
  theme.css    todo o visual, com cada seletor começando por body[data-eyes="<id>"]
  NOTAS.md     curto: o que o tema faz em cada reação, e o que ficou de fora
```

- O `id` é curto, em minúsculas e sem acento: `cyber`, `hal`, `led`, `eink`, `gato`, `dragao`, `coruja`, `etereo`, `anime`, `googly`, `equalizer`, `banguela`.
- Ponha o `id` em `eyes/temas.js`.
- Imagens só como **SVG embutido** (no HTML que o tema cria, ou em `url("data:image/svg+xml,...")` no CSS). Não use arquivos PNG nem fontes externas.

### 3.2 O contrato (`eyes-core.js`)

```js
HawkEyes.register({
  id: 'cyber',
  name: 'Cyberpunk / HUD Tático',   // como aparece em Personalizar
  colorable: false,                 // true só no 'padrao' e no 'banguela'
  look: 'translate',                // ou 'custom'
  mount(eyes, ctx) {                // eyes = [esquerdo, direito] (.eye); ctx.state = o estado atual
    // monte o DOM dentro dos dois .eye
    return {
      update(state, prev) {},       // o estado mudou
      look(l) {},                   // o mouse: { x, y } de -1 a 1, dist (px), speed (px/s)
      event(name, data) {},         // reações curtas (lista abaixo)
      frame(t, dt) {},              // OPCIONAL: só se precisar animar por JS (física, rastro)
      destroy() {},                 // desfaça TUDO o que mount criou
    };
  },
});
```

O núcleo cuida do resto:
- liga `body[data-eyes="<id>"]` e `body.eyes-custom`, o que desliga o visual do olho padrão;
- liga `body.eyes-colorable` quando o tema aceita cor;
- lê os sinais do `#island` e monta o **estado**;
- calcula o **mouse** e dispara os **eventos**;
- chama `frame()` só enquanto o notch está visível (para quando o painel abre, quando o lembrete de água está na tela ou quando a janela está minimizada).

**`look`:**
- `'translate'`: o núcleo move o `.eye` inteiro na direção do mouse, como o padrão.
- `'custom'`: o núcleo não move nada. O tema usa `look(l)`, ou as variáveis CSS `--look-x` e `--look-y` (de -1 a 1), que ficam no `.notch`. Use `'custom'` quando o movimento não é "o olho inteiro desliza", como nos anéis que giram, na pupila que pula de pixel em pixel, na física dos olhos esbugalhados ou nas barras que inclinam.

### 3.3 O estado (`state`), sempre completo

| campo | valores | de onde vem no Hawk |
|---|---|---|
| `mood` | `idle` · `working` · `attention` · `done` · `seen` | Claude Code e Antigravity juntos (`#island[data-claude]`) |
| `alert` | `null` · `battery` · `timer` · `whatsapp` | já na prioridade do Hawk: bateria > temporizador > WhatsApp (o WhatsApp não aparece se `mood` for `attention`) |
| `picking` | `null` · `'#rrggbb'` | Coletor de Cor: os olhos mostram a cor sob o mouse e depois a cor copiada |
| `scared` | bool | o usuário está arrastando o Hawk (ele fica pendurado numa corda): **medo** |
| `hidden` | bool | painel aberto ou lembrete de água: o notch some; **não anime nada** |
| `micMuted` | bool | microfone mudo (Ctrl+Alt+M) |
| `music` | bool | música tocando |
| `edge` | `top` · `bottom` | grudado em cima ou embaixo (embaixo, "para cima" é o lado de dentro) |
| `glow` | bool | "Luz em volta" ligada (desligada: sem brilho/sombra colorida em volta) |
| `light` | bool | painel claro: use cores escuras no olho |
| `eyeColor`, `glintColor` | `'#rrggbb'` | só use se `colorable: true` |
| `online` | bool | internet (`navigator.onLine`, já funciona) |
| `cpuBusy`, `focus`, `idleSeconds`, `audioLevel` | ver seção 4 | **o Hawk ainda não mede**: chegam `false` / `0` / `null` |

### 3.4 Eventos (`event(name, data)`)

| evento | quando |
|---|---|
| `notify` `{ kind }` | começou algo urgente: `attention`, `whatsapp`, `battery` ou `timer` |
| `done` | o Claude ou o Antigravity terminou uma tarefa |
| `mic` `{ muted }` | mutou ou desmutou o microfone |
| `music` `{ playing }` | a música começou ou parou |
| `shake` `{ speed }` | o mouse foi chacoalhado (idas e vindas rápidas) |
| `online` / `offline` | a internet voltou ou caiu |

### 3.5 Regras de CSS e DOM

1. **Tudo dentro dos dois `.eye`.** Nunca escreva em `#island`, `.notch`, `body` nem em classes que o Hawk usa: o Hawk e o núcleo observam essas classes, e escrever nelas cria laços.
   - **Exceção só para o `banguela`** (seção 5.12): ele muda o formato do notch e a posição dos ícones laterais, e só por CSS, sempre com `body[data-eyes="banguela"] #island.collapsed` na frente. O JS dele continua mexendo só nos dois `.eye`.
2. **Cada seletor começa por `body[data-eyes="<id>"]`.** Nada global, nem `@keyframes` com nome genérico. Prefixe o nome das animações com o id, por exemplo `cyber-spin`.
3. **Reação = atributo ou classe no próprio `.eye`.** Por exemplo `data-mood`, `data-alert`, `.scared` (veja `_modelo`). O CSS decide o visual, e o JS só liga e desliga.
4. **Tamanho do olho:** o `.eye` tem altura `--eh` e largura `--ew`. O padrão de `--ew` é 55% de `--eh`, mas o tema pode definir `--ew` no seu CSS (por exemplo `--ew: var(--eh)` para um olho redondo). Desenhe dentro desse quadro, sempre em unidades proporcionais a `--eh` (nunca em px fixos), para acompanhar o tamanho do notch. Pode passar um pouco da caixa (brilho, rastro), mas o `.notch` corta o que sair do notch.
5. **Animação barata:**
   - anime só `transform` e `opacity`;
   - `filter: blur` e `box-shadow` só em elementos pequenos;
   - `frame()` só quando precisar mesmo (física, rastro), com no máximo um `<canvas>` pequeno por olho;
   - pare tudo quando `state.hidden`.
6. **`prefers-reduced-motion`:** cada tema tem um bloco `@media (prefers-reduced-motion: reduce)` que tira as animações contínuas. As reações de estado (cor e forma) continuam.
7. **Sem internet, sem script inline:** a página do Hawk só aceita scripts de arquivos locais e imagens `data:`. O `lab.html` tem a mesma regra (CSP), então se funcionou no lab, funciona no Hawk.
8. **`destroy()` limpa tudo:** o DOM criado, os atributos, as classes, os `style` inline, os timers e os listeners. Troque de tema várias vezes no lab e confira que não sobra nada.

### 3.6 Regra da cor

Só o **padrão** e o **Banguela** usam a cor escolhida em Personalizar > "Cor dos olhos" (`state.eyeColor`) e "Brilho dos olhos" (`state.glintColor`). Esses dois têm `colorable: true`. Nos outros temas, com `colorable: false`, essas opções ficam desativadas na tela de Personalizar, e o tema usa só a própria paleta. O lab mostra isso: com um tema não ajustável, o seletor "cor dos olhos" fica desativado.

---

## 4. Reações obrigatórias (todo tema)

Estas são as reações que o olho padrão já tem no Hawk. **Todo tema precisa ter as 10**, cada uma do jeito do tema, mas reconhecível. As **cores de alerta são fixas** em todos os temas, porque o usuário aprende a reconhecê-las: verde do WhatsApp, amarelo do temporizador e vermelho da bateria. Fora isso, cada tema escolhe a própria paleta.

| # | situação | estado | o que o padrão faz | o que o tema precisa transmitir |
|---|---|---|---|---|
| 1 | parado | `mood: idle` | cor do usuário, pisca a cada ~5,5 s, segue o mouse | calmo, vivo (algum piscar/respiro) |
| 2 | trabalhando | `mood: working` | laranja `#ff8a3d`, olha de um lado para o outro | ocupado / concentrado |
| 3 | pedindo você | `mood: attention` | âmbar `#ffb020`, pisca forte (pulso de 1 s) | **urgente**: chama atenção |
| 4 | terminou | `mood: done` | arcos felizes (^ ^) azuis `#4b9bff` | contente, tarefa feita |
| 5 | visto | `mood: seen` | arcos felizes verdes `#34c759` | contente, mais calmo |
| 6 | mensagem do WhatsApp | `alert: whatsapp` | verde `#25d366`, o olho **direito** dá uma piscadela a cada 2,8 s | "tem mensagem" (verde obrigatório) |
| 7 | temporizador terminou | `alert: timer` | amarelo `#ffc53d`, pulso de 1 s | "acabou o tempo" (amarelo obrigatório) |
| 8 | bateria fraca | `alert: battery` | vermelho `#ff3b30`, pulso de 1 s | "bateria" (vermelho obrigatório) |
| 9 | Coletor de Cor | `picking: '#hex'` | os olhos ficam da cor `picking` | **mostrar exatamente a cor** `state.picking` (vale em todos os temas, mesmo os não ajustáveis) |
| 10 | arrastado | `scared: true` | olhos redondos brancos com pupila pequena que olha de um lado a outro, tremendo | **medo** |

Também valem para todos:
- **Seguir o mouse** com o olhar.
- Respeitar `edge: bottom`: embaixo, o notch está grudado na borda de baixo.
- Respeitar `glow: false`: sem brilho em volta.
- Respeitar `light: true`: o painel é claro e precisa de contraste.
- Parar quando `hidden`.

**Prioridade**, quando há mais de uma coisa ao mesmo tempo:

`scared` > `picking` > `battery` > `timer` > `whatsapp` > `attention` > `working` > `done` > `seen` > `idle`

As reações próprias de cada tema (anéis, obturador, chamas...) ficam **por cima do estado do momento**, sem esconder essa leitura. Por exemplo: o HAL pode abrir e fechar o obturador com o mudo, mas com bateria fraca o vermelho pulsando continua claro.

### Sinais que o Hawk ainda não mede

Alguns temas reagem a coisas que o Hawk ainda não mede. **Faça o tema funcionar com e sem eles.** O lab simula todos, e o Claude do Hawk vai ligá-los depois.

| sinal | hoje | enquanto não existir, use |
|---|---|---|
| `audioLevel` (graves 0–1) | `null` | `music: true` → um pulso sintético de ~120 bpm |
| `cpuBusy` | `false` | `mood: working` conta como "uso intenso" |
| `focus` | `false` | nada (só reage quando vier `true`) |
| `idleSeconds` | `0` | nada (só reage quando vier) |
| `online` | já funciona | — |

---

## 5. Os 12 temas

Cada tema: o que é, as reações próprias dele e dicas de implementação. Tudo na seção 4 vale também.

### 5.1 Cyberpunk / HUD Tático — `cyber`
- **Visual:** íris geométrica de **2 ou 3 anéis concêntricos** (traços finos, com segmentos e marcas de mira) em neon. Escolha a paleta pelo estado: idle ciano `#2ef2ff`, working magenta `#ff2bd6`, attention âmbar. Fundo do olho escuro, leve "scanline".
- **Mouse:** use `look: 'custom'`. Os anéis **giram em sentidos opostos** conforme o mouse anda (o ângulo acompanha `look.x`, acumulando com a velocidade) e o núcleo central desliza um pouco na direção do mouse.
- **`notify`:** **glitch horizontal** rápido, de ~250 ms: fatias do olho deslocadas para os lados com `clip-path` e `translate` e cores separadas (RGB split). Depois volta ao normal.
- **done:** os anéis se fecham num "check" ou num arco feliz por 1–2 s.
- **scared:** os anéis giram rápido e tremem.
- **Dica:** SVG com `<circle>` e `stroke-dasharray`, e rotação por `transform` no `<g>` de cada anel.

### 5.2 Lente de Câmera — `hal`
- **Visual:** lente redonda com **reflexo de vidro convexo** (gradiente radial e um brilho curvo no canto) e **núcleo vermelho profundo** que brilha.
- **Obturador mecânico:** 6 lâminas (SVG) em volta do núcleo. **`mic` muted:** as lâminas fecham até quase cobrir o núcleo (um diafragma). **Desmutado:** abrem, com rotação e escala de cada lâmina, em ~300 ms com `ease-out`.
- **Graves:** o brilho do núcleo pulsa com `audioLevel`. Sem medição (`null`) e com `music`, use um pulso sintético.
- **Estados:** a cor do núcleo segue a tabela da seção 4 (o vermelho fica mais escuro e calmo em idle; nos alertas, a cor do alerta). **done:** o núcleo "sorri" (as lâminas formam um arco). **scared:** o diafragma abre ao máximo e treme.
- **Mouse:** `translate` (a lente toda olha), ou `custom` movendo só o reflexo ao contrário, para dar profundidade.

### 5.3 Matriz de LED (8-bit) — `led`
- **Visual:** cada olho é uma **grade de pontos** (por exemplo 5×5 ou 5×7) acesos e apagados, estilo visor de robô. Pontos apagados com leve brilho residual.
- **Mouse:** `look: 'custom'`. A pupila **salta de pixel em pixel**, sem deslizar: mapeie `look.x` e `look.y` para a célula mais próxima.
- **Mini-ícones dentro do olho**, por desenho na grade:
  - **nota musical** com `music`;
  - **"!"** em `attention` e nos alertas, na cor do alerta;
  - **coração ou "^"** em done;
  - **"X" piscando** sem internet;
  - **"Z"** com `idleSeconds` alto.
  - Alterne o ícone com a pupila (por exemplo 2 s de ícone, 3 s de pupila), ou mostre o ícone num olho e a pupila no outro.
- **Piscar:** a grade apaga linha por linha, de cima para baixo.
- **Dica:** uma `<canvas>` pequena por olho (desenhe em `frame()` só quando algo muda), ou uma grade de `<i>` com `display: grid`. Os desenhos de cada ícone ficam numa tabela de bits no JS.

### 5.4 Minimalista E-Ink — `eink`
- **Visual:** só **contorno fino**, preto e branco puro: traço branco no painel escuro, preto no painel claro (`light`). **Sem sombra, sem brilho, sem degradê** (ignora `glow`).
- **Humor pela pálpebra:** uma linha reta (a pálpebra) por cima de cada olho, inclinada conforme o estado:
  - idle: reta, meio aberta;
  - working: baixa e reta (foco);
  - attention: totalmente aberta;
  - done/seen: arco feliz;
  - scared: arregalado.
- **Alertas:** mesmo sendo "preto e branco", as cores de alerta são obrigatórias. Use **só o traço** na cor do alerta, sem preenchimento nem brilho.
- **Movimento mínimo:** sem animações contínuas além do piscar, e transições curtas (~150 ms).

### 5.5 Gato / Felino Noturno — `gato`
- **Visual:** íris **verde-esmeralda** `#2bd67b` ou **dourada** `#ffc23a` brilhante (escolha uma, ou dourado em working), com **pupila em fenda vertical**.
- **Dilatar:** a pupila fica **bem redonda e grande** quando:
  - o cursor chega **muito perto** (`look.dist` < ~60 px);
  - começa uma música agitada (`music` com `audioLevel` alto; sem medição, use o evento `music` ao começar a tocar: dilata por ~2 s).
- **Volta à fenda:** devagar (~600 ms).
- **attention:** fenda fina, alerta. **done:** olhos semicerrados, contentes, como um gato satisfeito. **scared:** pupilas totalmente redondas, pelos arrepiados no contorno opcional.

### 5.6 Dragão Elemental — `dragao`
- **Visual:**
  - **pálpebras com textura sutil de escamas**: padrão SVG em `data:` com opacidade baixa, só na parte de cima do olho;
  - **íris incandescente**: gradiente radial com um núcleo mais claro e um leve "fogo" animado.
- **Elemento conforme o sistema:**
  - **fogo** (laranja `#ff7a1a`) com `cpuBusy`; sem medição, vale `mood: working`;
  - **gelo** (azul-claro `#9be7ff`) com `focus`, ou com `micMuted` como "modo silencioso";
  - **trovão** (roxo `#9b5cff`), com faíscas curtas, ao receber mensagem (`notify` `whatsapp`, por ~3 s).
  - Os alertas de temporizador e bateria mantêm as cores obrigatórias. No WhatsApp, o roxo do trovão aparece só no instante da chegada; depois a reação de mensagem segue o verde obrigatório.
- **Transições:** a cor e as partículas mudam em ~500 ms entre elementos.

### 5.7 Coruja Observadora — `coruja`
- **Visual:** olhos **grandes e perfeitamente redondos** (`--ew: var(--eh)`), com **anéis dourados** `#f2b632` em volta de uma pupila escura grande.
- **Ocioso:** com `idleSeconds` ≥ 180, as piscadas ficam **alternadas, um olho de cada vez**, lentas. Fora disso, as duas juntas e devagar.
- **Mouse:** a cabeça "gira": os dois olhos deslizam juntos para o lado, um pouco mais que o padrão.
- **done:** os olhos fecham devagar, satisfeitos. **attention:** arregalados. **scared:** penas eriçadas, um contorno serrilhado nos anéis.

### 5.8 Espírito Etéreo — `etereo`
- **Visual:** **orbes brilhantes sem borda dura**: gradiente radial que some nas bordas, com uma cor fria e suave que muda devagar.
- **Rastro tipo fogo-fátuo:** quando o mouse anda **rápido** (`look.speed` > ~1500 px/s), cada orbe deixa um rastro curto que some em ~400 ms, na direção oposta ao movimento.
- **Dica:** uma `<canvas>` por olho, um pouco maior que a caixa (até 2× `--eh`), centralizada. Guarde as últimas ~8 posições e desenhe círculos cada vez mais transparentes. Use `frame()` só enquanto houver rastro, e pare quando ele sumir.
- **Estados:** a cor do orbe segue a tabela (suave). Alertas: o orbe inteiro na cor do alerta, pulsando. **scared:** o orbe encolhe e tremula.

### 5.9 Anime Expressivo — `anime`
- **Visual:** íris grandes e ricas: gradiente vertical com 2 ou 3 **pontos de brilho** (um grande no alto e um pequeno embaixo) e cílios superiores opcionais.
- **Formas por evento** (mudam completamente):
  - **arcos felizes (^ ^)** em `done`/`seen`;
  - **espirais (@ @)** sem internet (`online: false`), girando devagar;
  - **chamas nos olhos** em `focus` (e, enquanto não for medido, também em `mood: working` longo, por exemplo depois de 2 min);
  - **gota de suor** opcional em `attention`;
  - **estrelinhas** opcionais no evento `done`, por 1 s.
- **Troca de forma:** com um "pop" curto de escala.
- **Alertas:** a íris inteira na cor do alerta, mantendo os pontos de brilho.

### 5.10 Googly Eyes (Olhos Esbugalhados) — `googly`
- **Visual:** globo branco redondo com contorno fino escuro e **pupila preta solta dentro**.
- **Física:** use `look: 'custom'` e `frame()`. A pupila tem **gravidade** (para baixo; embaixo da tela, com `edge: bottom`, também para baixo da tela), **inércia** e **colide com a borda** do globo, quicando com perda de energia.
- **Forças:**
  - o movimento do mouse empurra a pupila, proporcional à aceleração;
  - **`shake`** joga a pupila forte e ela quica várias vezes;
  - **`notify`** dá um tranco e a pupila sacode.
  - Depois de ~1 s parada, desligue o `frame()` até o próximo empurrão.
- **Estados:** o contorno ou um anel fino do globo na cor do estado; os alertas pintam o globo de leve.
- **done:** a pupila pula de alegria (dois quiques). **scared:** a pupila treme e sacode sem parar.

### 5.11 Espectro de Áudio (Equalizer) — `equalizer`
- **Visual:** cada olho é formado por **4 barras verticais** finas.
- **Sem áudio:** as barras formam o desenho de um olho (mais altas no meio) e **inclinam na direção do cursor**, como uma "pupila" de barras. Use `look: 'custom'`: incline as barras e mude a altura relativa conforme `look.x`.
- **Com áudio (`music`):** viram um **equalizador real**. A altura segue `audioLevel`, com variação por barra e suavização. Sem medição, anime as 4 barras em alturas e fases diferentes, como as barrinhas do próprio Hawk.
- **Estados:** a cor das barras segue a tabela.
  - **done:** as barras formam um arco feliz.
  - **attention:** todas no máximo, piscando.
  - **mic mudo:** barras baixas e acinzentadas.
  - **scared:** barras pulando em alturas aleatórias.

### 5.12 Olhos do Banguela — `banguela` (o notch muda de formato)

**Referência obrigatória:** `referencias/banguela-notch.png`, um desenho feito pelo dono do Hawk. Siga esse desenho. Ele foi feito no Paint, branco com contorno preto: no Hawk, o branco é a **cor do notch** (escura), sem contorno.

**Inspiração:** o dragão "Banguela" (Fúria da Noite) do filme *Como Treinar o Seu Dragão*. **Desenhe tudo do zero** com CSS/SVG, sem copiar imagens, fontes ou recortes do filme.

Este é o único tema que muda o **formato do notch**: no estado fechado, ele vira a **cabeça do Banguela vista de frente**, mas continua grudado na borda da tela como um notch.

**O formato (a cabeça), conforme o desenho:**
- **Topo reto e encostado na borda da tela.** Com `edge: bottom` a cabeça inverte: o lado reto fica embaixo e o queixo aponta para cima.
- **Bochechas** que descem dos dois lados e se encontram num **queixo largo e arredondado** no centro. A cabeça é bem mais larga que alta, como no desenho (cerca de 3,5 : 1).
- **Barbatanas** dos dois lados, na altura dos olhos: duas ou três pontas onduladas que saem para fora, mais finas nas pontas, como no desenho.
- **Duas narinas** pequenas (pontos ou traços curtos) perto do queixo, no centro.
- **Uma silhueta só, preenchida com a cor do notch** (`--panel`), sem contorno.
  - Pode ter uma textura de escamas bem sutil.
  - A luz em volta (`glow`) vira um `filter: drop-shadow(...)` que acompanha o formato.

**Os olhos, conforme o desenho:**
- **Grandes**, cada um ocupando boa parte da altura da cabeça, **inclinados**: o canto de dentro mais baixo, o de fora mais alto, com a pálpebra de cima reta e inclinada, dando a expressão do desenho.
- **Íris verde-amarelada**, `#b6e24a` a `#7ccf3a`. Como o tema tem `colorable: true`, a "Cor dos olhos" do usuário (`state.eyeColor`) substitui esse verde.
- **Pupila grande e preta**, dilatada como no desenho, com **dois pontos de brilho** brancos (um grande no alto, um pequeno embaixo). O "Brilho dos olhos" (`state.glintColor`) muda a cor desses pontos.
- **Pupila em fenda vertical** fina em `attention` e nos alertas (alerta = desconfiado). Volta a ficar grande e redonda quando o cursor chega perto ou em done/seen (feliz).
- As 10 reações da seção 4 continuam valendo. Os alertas pintam a **íris** com a cor obrigatória.
- Com `look: 'custom'`, a pupila anda dentro da íris, e a íris fica parada.

**Os ícones e indicadores laterais saem de dentro do notch e flutuam ao lado da cabeça:**
- No notch normal, ficam dentro da ilha:
  - à esquerda, o ícone do Claude (`.notch-claude`, quando `data-cc="done"`) ou do WhatsApp (`.notch-wa`, com `wa-msgs`);
  - à direita dos olhos, o microfone mudo (`.notch-mic`);
  - à direita, as barrinhas da música (`.notch-eq`);
  - à direita, o tempo do Temporizador (`.notch-timer`, com `timer-on`).
- No Banguela, cada um aparece **fora da cabeça**, ao lado dela (**esquerda:** o ícone do Claude/WhatsApp; **direita:** o microfone, as barrinhas e o tempo), no lugar dos círculos do desenho.
- Cada um fica dentro de uma **caixinha de fundo quadrado/retangular com as quinas arredondadas**:
  - fundo na cor do notch;
  - raio ~8 px;
  - tamanho ~ altura do notch × altura do notch (o tempo do temporizador um pouco mais largo);
  - a mesma luz em volta, se `glow`.
- As caixinhas ficam **alinhadas com os olhos**, separadas da cabeça por ~6 px, e só aparecem quando o item correspondente está visível (mesmas condições acima).

**Como fazer o formato (regras técnicas):**
1. **Só no estado fechado comum:** `body[data-eyes="banguela"] #island.collapsed:not(.peeking):not(.bt-peeking):not(.timer-done):not(.water-due):not(.dragging)`.
   - Nos outros estados volta o retângulo do notch normal, com os olhos do Banguela dentro: música mostrada (`peeking`), lista de dispositivos (`bt-peeking`), mensagem do Temporizador (`timer-done`), lembrete de água (`water-due`) e arrastado (`dragging`).
   - O painel aberto (`expanded`) **nunca muda**.
2. **A ilha vira uma área transparente maior:**
   - largura ~ `calc(var(--nw) + 2 * (var(--nh) + 12px))`, para caber a cabeça e as caixinhas dos lados;
   - altura ~ `calc(var(--nh) * 1.6)`;
   - `background: transparent`, `box-shadow: none`, `border-radius: 0` e `overflow: visible`;
   - desligue a borda desenhada por `#island::after` (`display: none`).
   - O Hawk só capta o mouse dentro do retângulo da ilha, então tudo precisa caber nele.
3. **A cabeça é desenhada em `.notch::before`:**
   - um SVG embutido em `data:` (a silhueta), com `background-color` vindo de `--panel` via `mask-image` do SVG;
   - centralizada, com a largura do notch normal mais as barbatanas.
   - As **narinas** vão em `.notch::after`.
   - Os olhos ficam por cima, nos `.eye` de sempre (aumente `--eh` e `--ew` só no seu CSS, para os olhos grandes do desenho).
4. **As caixinhas laterais** são as próprias `.notch-icon`, `.notch-mic`, `.notch-eq` e `.notch-timer`, reposicionadas pelo CSS do tema (`left` / `right` / `top`), com `background`, `border-radius` e `padding`.
   - Não crie cópias delas: o Hawk liga e desliga essas mesmas.
   - O lab tem todas, nos controles "música tocando", "Claude terminou", "mensagem do WhatsApp", "microfone mudo" e "Temporizador rodando".
5. **Com `edge: bottom`:** a cabeça vira de cabeça para baixo, ou seja, a silhueta com `scaleY(-1)` e os olhos e caixinhas reposicionados.
6. **Teste no lab:** a altura do notch em 24, 34 e 48 px, a largura em 120 e 260, e todos os ícones ligados ao mesmo tempo.

---

---

## 6. Entrega

1. Cada tema na sua pasta `eyes/<id>/` (`theme.js`, `theme.css`, `NOTAS.md`), e todos os ids em `eyes/temas.js`.
2. **Prints:** tire do lab, com zoom 3x, uma imagem de cada tema em **idle, working, attention, done, whatsapp, battery e scared**. Grave em `prints/<id>-<reacao>.png`. Pode juntar as reações de um tema numa imagem só.
3. Se precisar mudar o `eyes-core.js` (por exemplo, um evento novo), **não quebre o que existe**, e explique em `MUDANCAS.md` o quê e por quê. O mesmo vale para o lab.
4. **Antes de zipar, confira:**
   - [ ] cada tema passa pelas 10 reações da seção 4 no lab, sem erro no console (F12);
   - [ ] trocar de tema várias vezes não deixa sobra (DOM, classes, animações);
   - [ ] fica legível com zoom desligado e com a altura do notch em 24 px e em 48 px;
   - [ ] funciona com `edge` embaixo, sem "luz em volta" e com painel claro;
   - [ ] tem o bloco de `prefers-reduced-motion`;
   - [ ] nenhum arquivo ou imagem vem da internet;
   - [ ] (banguela) a cabeça segue `referencias/banguela-notch.png`, os ícones flutuam ao lado em caixinhas arredondadas, e nos estados da regra 1 da seção 5.12 volta o notch normal.
5. Gere o zip da pasta inteira. No PowerShell, na pasta de cima do kit:

```powershell
Compress-Archive -Path kit-olhos -DestinationPath kit-olhos-entrega.zip -Force
```

Mande o `kit-olhos-entrega.zip` de volta.

---

## 7. O que acontece depois (não precisa fazer)

O Claude do Hawk vai cuidar da integração:
- copiar `eyes-core.js` e `eyes/` para `ui/renderer/eyes/` do Hawk;
- pôr o seletor de tema em **Personalizar**, salvar a escolha e desativar "Cor dos olhos" nos temas não ajustáveis;
- passar os mesmos sinais do lab, a partir do Rust;
- medir `audioLevel`, `cpuBusy`, `focus` e `idleSeconds` no Rust, para os temas reagirem de verdade.

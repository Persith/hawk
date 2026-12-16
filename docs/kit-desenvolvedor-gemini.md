# Kit Desenvolvedor do Hawk: o que você (Gemini) precisa fazer

Você vai escrever **a parte web de uma janela** de um app chamado **Hawk**. O Hawk é um "notch" para Windows feito em **Tauri** (Rust + WebView2, o Chromium do Windows). O Rust, o card que abre a janela e a ligação com o app ficam com outra pessoa. **Você entrega só 3 arquivos** (HTML, CSS e JS), completos e prontos para colar.

A janela se chama **Kit Desenvolvedor** e junta ferramentas para quem programa e testa sistemas:

1. Gerador de CPF
2. Gerador de CNPJ
3. Gerador de placa de veículo
4. Gerador de Cartão do SUS (CNS)
5. Gerador de cartão de crédito (só para testes)
6. Contador de caracteres
7. Comparador de textos

---

## 1. O que entregar

Exatamente estes 3 arquivos, cada um **inteiro** num bloco de código com o caminho no título:

```
ui/devkit/devkit.html
ui/devkit/devkit.css
ui/devkit/devkit.js
```

Não entregue nada além disso: nada de Rust, de outros arquivos, de "resto igual" ou de "...". Nenhum trecho pode ficar para completar depois.

---

## 2. Regras obrigatórias (a janela não funciona se quebrar alguma)

1. **JavaScript puro**, sem framework, sem biblioteca, sem `import`/`export` e sem módulos. Um script comum só.
2. **Sem internet:**
   - nenhuma fonte, CDN, imagem ou `fetch` de fora;
   - ícones só como **SVG embutido** no HTML.
3. **Sem script inline.** A página tem esta CSP, que bloqueia `<script>...</script>` e atributos como `onclick=""`:
   ```
   default-src 'self'; connect-src 'self' ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'
   ```
   Todo comportamento fica no `devkit.js`, com `addEventListener`.
4. **Textos da tela em português do Brasil.** Comentários no código em inglês, curtos.
5. **Cores só pelos tokens do tema** (seção 4), nunca com cor fixa.
   - A janela segue o modo claro/escuro do Windows sozinha.
   - Não use `rgba(255,255,255,...)` fixo nem gradientes chamativos.
   - Exceção: um token novo próprio da janela, declarado no `:root` com a versão clara num `@media (prefers-color-scheme: light)`.
6. **Copiar:** use `devkit.copy(texto)`, que devolve uma `Promise<boolean>`. Não use `navigator.clipboard`.
   - Depois de copiar, o botão mostra "Copiado" por ~1,2 s e volta.
7. **Fechar:** use `devkit.close()`. O X do topo e a tecla **Esc** fecham a janela.
   - Exceção: se houver um campo de texto com conteúdo focado, o Esc só tira o foco.
8. **Nada é salvo nem enviado.** Tudo acontece na memória: sem `localStorage` nem rede.
9. **Números aleatórios:** use `crypto.getRandomValues`, não `Math.random`.

### O objeto `devkit` (já existe na página, você só usa)

O arquivo `../shared/tauri-bridge.js` cria esse objeto antes do seu script:

```js
devkit.copy(text)   // copia o texto; Promise<boolean>
devkit.close()      // fecha a janela
```

Para testar no navegador fora do Hawk, ponha no começo do `devkit.js` uma versão falsa usada só quando `window.devkit` não existe:

```js
if (!window.devkit) window.devkit = { copy: (t) => navigator.clipboard.writeText(t).then(() => true, () => false), close: () => window.close() };
```

---

## 3. Esqueleto do HTML (siga esta estrutura)

```html
<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="default-src 'self'; connect-src 'self' ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'">
  <title>Kit Desenvolvedor</title>
  <link rel="stylesheet" href="../shared/theme.css">
  <link rel="stylesheet" href="devkit.css">
</head>
<body>
  <!-- the top bar drags the window (the Hawk does it for .top); keep the class name -->
  <header class="top">
    <span class="title"><span class="logo"><!-- svg: </> --></span><b>Kit Desenvolvedor</b></span>
    <button class="close" id="close" aria-label="Fechar (Esc)"><!-- svg X --></button>
  </header>
  <div class="body">
    <nav class="tools"><!-- one button per tool, on the left --></nav>
    <main class="panel"><!-- one <section> per tool; only the chosen one shows --></main>
  </div>
  <script src="../shared/tauri-bridge.js" data-api="devkit"></script>
  <script src="devkit.js"></script>
</body>
</html>
```

- **A janela tem 760 × 560 px fixos e não é redimensionável.**
  - A barra lateral fica à esquerda, com ~170 px.
  - O painel da ferramenta ocupa o resto e rola por dentro se precisar. A página em si nunca rola.
- **Barra lateral:** uma ferramenta por item, com ícone SVG e nome. O item escolhido fica destacado.
  - As setas ↑/↓ trocam de ferramenta quando o foco está na barra.
  - A janela abre no Gerador de CPF.
- **Os botões dentro de `.top` não podem arrastar a janela.** O Hawk ignora o arraste em `button`, `input`, `textarea` e `select`.

---

## 4. Visual (copie esta base no começo do `devkit.css`)

O tema `../shared/theme.css` já define estes tokens: `--font`, `--win-bg`, `--win-well`, `--win-edge`, `--ink`, `--ink-2`, `--ink-3`, `--line`, `--fill`, `--fill-2`, `--fill-3`, `--sunk`, `--pop`, `--pop-edge`, `--blue`, `--blue-hover`, `--green`, `--red`, `--orange`.

```css
/* colours: ../shared/theme.css (Hawk's standard window look, dark or light following Windows) */
* { box-sizing: border-box; margin: 0; }
html, body { height: 100%; }
body {
  display: flex; flex-direction: column;
  color: var(--ink); font-family: var(--font); font-size: 13px; -webkit-font-smoothing: antialiased;
  background: var(--win-bg); border: 1px solid var(--win-edge); border-radius: 12px; overflow: hidden;
  user-select: none;
}
button { font: inherit; color: inherit; background: none; border: 0; cursor: pointer; padding: 0; }
.top { display: flex; align-items: center; justify-content: space-between; padding: 12px 12px 6px 16px; }
.title { display: flex; align-items: center; gap: 9px; }
.title b { font-size: 14px; }
.close { width: 28px; height: 28px; display: grid; place-items: center; border-radius: 8px; color: var(--ink-2); }
.close:hover { background: var(--fill-2); color: var(--ink); }
```

Estilo das partes:
- **Campos (`input`, `textarea`, `select`):**
  - fundo `var(--fill)`, borda 1px `var(--line)`, raio 8px, texto `var(--ink)`;
  - foco com borda `var(--blue)`;
  - `user-select: text` dentro deles e nos resultados.
- **Botão comum:** `var(--fill-2)`, hover `var(--fill-3)`, raio 8px, altura 30px.
- **Botão principal** ("Gerar", "Comparar"): fundo `var(--blue)`, texto branco, hover `var(--blue-hover)`.
- **Resultado gerado:** uma linha com o valor em fonte monoespaçada (`ui-monospace, Consolas, monospace`), em `var(--fill)` com raio 8px, e um botão "Copiar" pequeno à direita.
- **Opções** (com/sem pontuação, formato da placa, bandeira...): controle segmentado com fundo `var(--sunk)` e a opção ativa em `var(--fill-3)`. Checkbox simples quando for liga/desliga.
- **Sem animações longas:** no máximo transições de 0,15 s em cor e fundo.
- **Tipografia:** título de cada ferramenta com 15px e peso 600, e uma linha de explicação curta abaixo em `var(--ink-2)`.

---

## 5. As ferramentas

### Comum aos geradores (1 a 5)
- Botão **Gerar**, e campo **Quantidade** (1 a 20, padrão 1).
- A lista mostra os valores gerados, cada um com o seu **Copiar**. Com mais de 1 valor, aparece o botão **Copiar todos** (um por linha).
- A janela já abre com 1 valor gerado em cada gerador.
- **Ctrl+Enter** gera de novo na ferramenta aberta.
- Cada gerador tem também um campo **Validar**: o usuário cola um valor e vê na hora "Válido" (`var(--green)`) ou "Inválido" (`var(--red)`), aceitando com ou sem pontuação.

### 5.1 CPF
- **Opção:** com pontuação (`000.000.000-00`) ou só números.
- **Opção:** estado (UF) de emissão, em lista com "Qualquer" + as 27 UFs. O 9º dígito indica a região fiscal:
  0 RS · 1 DF, GO, MS, MT, TO · 2 AC, AM, AP, PA, RO, RR · 3 CE, MA, PI · 4 AL, PB, PE, RN · 5 BA, SE · 6 MG · 7 ES, RJ · 8 SP · 9 PR, SC.
- **Algoritmo:**
  - Gere 9 dígitos aleatórios (o 9º conforme a UF) e calcule os 2 verificadores.
  - 1º verificador: some cada dígito × pesos 10 a 2; resto = soma % 11; o dígito é 0 se o resto < 2, senão 11 − resto.
  - 2º verificador: o mesmo com os 10 dígitos e pesos 11 a 2.
  - Rejeite sequências repetidas (`111.111.111-11`): na validação dão "Inválido" e nunca são geradas.
- **Exemplo válido para testar:** `529.982.247-25`.

### 5.2 CNPJ
- **Opção:** com pontuação (`00.000.000/0000-00`) ou só números.
- **Opção:** formato **Numérico** (o de sempre) ou **Alfanumérico**, o novo, que a Receita usa desde julho de 2026.
  - No alfanumérico, as 12 primeiras posições podem ter letras A–Z maiúsculas e números; os 2 verificadores continuam números.
  - Pontuação: `AB.C1D.2EF/0001-XX`.
- **Algoritmo:**
  - 8 posições da raiz aleatórias + `0001` (matriz) + 2 verificadores.
  - O valor de cada posição é o código ASCII − 48. Nos números dá o próprio dígito; nas letras, A = 17, B = 18, ...
  - 1º verificador: pesos `5 4 3 2 9 8 7 6 5 4 3 2` nas 12 posições; resto = soma % 11; dígito = 0 se o resto < 2, senão 11 − resto.
  - 2º verificador: pesos `6 5 4 3 2 9 8 7 6 5 4 3 2` nas 13 posições, com a mesma regra.
  - Rejeite raiz toda repetida.
- **Exemplo válido para testar:** `11.222.333/0001-81`.

### 5.3 Placa de veículo
- **Opção:** **Mercosul** (`ABC1D23`: 3 letras, número, letra, 2 números) ou **Antiga** (`ABC-1234`).
- Opção "com hífen" na antiga.
- Mostre também a conversão: a placa antiga gerada aparece com o seu equivalente Mercosul ao lado, em `var(--ink-2)`.
  - Regra: o 2º dígito (5º caractere) vira letra, 0→A, 1→B, ... 9→J. Exemplo: `ABC-1234` → `ABC1C34`.
- **Validação:** aceita os dois formatos, com ou sem hífen, maiúsculas ou minúsculas.

### 5.4 Cartão do SUS (CNS)
- **Formato:** 15 dígitos, mostrado como `000 0000 0000 0000`. Opção com/sem espaços.
- **Opção:** **Definitivo** (começa com 1 ou 2) ou **Provisório** (começa com 7, 8 ou 9).
- **Definitivo:**
  1. Gere 11 dígitos começando por 1 ou 2.
  2. soma = Σ dígito × pesos 15 a 5; resto = soma % 11; dv = 11 − resto, e dv = 0 se der 11.
  3. Se dv = 10: soma += 2, refaça o resto e o dv (dv = 11 − resto), e o número = os 11 dígitos + `001` + dv.
  4. Senão: os 11 dígitos + `000` + dv.
- **Provisório:** começa com 7, 8 ou 9, e Σ dígito × pesos 15 a 1 (os 15 dígitos) tem de ser múltiplo de 11.
  - Gere 14 dígitos e ache o 15º (0–9) que fecha a conta.
  - Se nenhum fechar, gere os 14 de novo.
- **Validação:**
  - começa com 1 ou 2: a soma com pesos 15 a 1 tem de ser múltiplo de 11;
  - começa com 7, 8 ou 9: a mesma regra;
  - outros começos: inválido.

### 5.5 Cartão de crédito (somente para testes)
- Mostre fixo no topo, em `var(--orange)`: *"Números fictícios para testar sistemas. Não servem para compras."*
- **Opção:** bandeira, com os prefixos e tamanhos abaixo; o último dígito sai pelo algoritmo de Luhn.

  | Bandeira | Prefixo | Dígitos |
  |---|---|---|
  | Visa | 4 | 16 |
  | Mastercard | 51 a 55, ou 2221 a 2720 | 16 |
  | American Express | 34 ou 37 | 15 |
  | Elo | 636368, 438935, 504175, 451416, 636297, 506699, 509000 | 16 |
  | Hipercard | 606282 | 16 |
  | Diners Club | 36, ou 300 a 305 | 14 |

- **Gera junto:**
  - nome fictício (lista de ~20 nomes e sobrenomes brasileiros comuns, combinados);
  - validade `MM/AA`, de 1 a 6 anos à frente;
  - CVV com 3 dígitos (4 no Amex).
- **Visual:** cada resultado parece um cartãozinho de ~300 × 90 px, com o número em grupos (`4111 1111 1111 1111`; Amex `3714 496353 98431`), o nome, a validade, o CVV e a bandeira em texto.
  - Botões: **Copiar número** e **Copiar tudo** (número, nome, validade e CVV numa linha separados por `;`).
- **Validação** (Luhn + bandeira): mostra "Válido · Visa" ou "Inválido".
- **Luhn:** da direita para a esquerda, dobre um dígito sim, um não (a começar pelo penúltimo); se o dobro passar de 9, tire 9; a soma total tem de ser múltiplo de 10. Para gerar, ache o último dígito que fecha a conta.
- **Exemplo válido para testar:** `4111 1111 1111 1111`.

### 5.6 Contador de caracteres
- Uma `textarea` grande. Os números atualizam ao digitar:
  - caracteres (com espaços);
  - caracteres sem espaços;
  - palavras;
  - linhas;
  - parágrafos (blocos separados por linha em branco);
  - bytes em UTF-8 (`new TextEncoder().encode(t).length`).
- Conte os caracteres por *grapheme*, com `Intl.Segmenter` se existir (o WebView2 tem): um emoji conta como 1.
- **Os números aparecem em "cartões" pequenos acima da caixa:** o número grande e o nome embaixo em `var(--ink-2)`.
- Botões: **Limpar**, e **Colar** (`navigator.clipboard.readText()`; se falhar, ignore).
- Linha extra: tempo de leitura estimado (200 palavras/minuto), por exemplo "~2 min de leitura".

### 5.7 Comparador de textos
- **Duas `textarea` lado a lado:** "Texto original" e "Texto alterado", cada uma com **Colar** e **Limpar**.
- **Botão Comparar** (também com **Ctrl+Enter**).
- **Opções** (checkbox):
  - ignorar maiúsculas/minúsculas;
  - ignorar espaços no começo e no fim das linhas;
  - ignorar linhas em branco.
- **Resultado** numa área abaixo (as caixas encolhem para caber), em fonte monoespaçada:
  - **Diferença por linha:** algoritmo de Myers ou LCS por programação dinâmica.
    - Linha removida: fundo `color-mix(in srgb, var(--red) 16%, transparent)` e marca `−`.
    - Linha adicionada: o mesmo com `var(--green)` e marca `+`.
    - Linha igual: sem fundo.
  - **Linha alterada:** uma removida seguida de uma adicionada. Marque também **dentro dela as palavras** que mudaram (diferença por palavra), com fundo mais forte (30%).
  - Número da linha de cada lado, na margem, em `var(--ink-3)`.
  - Alternância de visualização: **Lado a lado** ou **Unificado**.
  - Resumo no topo: "3 linhas removidas · 5 adicionadas · 2 alteradas", ou "Os textos são iguais" em `var(--green)`.
- **Desempenho:**
  - Se um dos textos passar de 5.000 linhas, mostre um aviso e compare mesmo assim, sem a diferença por palavra.
  - A janela não pode travar: use Myers (O(ND)) ou limite a tabela do LCS.
- Monte o HTML do resultado escapando o texto (`textContent` ou trocando `&` `<` `>`). Nunca jogue o texto do usuário em `innerHTML` sem escapar.

---

## 6. Antes de entregar, confira

- [ ] São só os 3 arquivos, inteiros, com os caminhos certos.
- [ ] Não há script inline, `onclick=""`, nada da internet nem `import`.
- [ ] As cores vêm só dos tokens do tema, e a janela fica boa no modo claro e no escuro.
- [ ] Os exemplos válidos dão "Válido": CPF `529.982.247-25`, CNPJ `11.222.333/0001-81`, cartão `4111 1111 1111 1111`.
- [ ] 20 valores gerados de cada tipo passam na própria validação.
- [ ] No fim do `devkit.js` há uma função `devkitSelfTest()` que gera 200 de cada tipo, valida com as funções de validação e imprime no console quantos passaram.
  - Ela não roda sozinha; só existe para quem quiser chamar.
- [ ] Esc fecha, Ctrl+Enter gera/compara, e Copiar mostra "Copiado".
- [ ] A página não rola: só o painel da ferramenta rola por dentro.
- [ ] O comparador escapa o texto do usuário.

Responda **só com os 3 blocos de código**, cada um com o caminho do arquivo logo acima. Sem explicação longa.

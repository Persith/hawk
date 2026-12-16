# Prompt para o Antigravity: Gerenciador de Arquivos Android do Hawk

> Copie tudo abaixo da linha e cole no Antigravity.

---

# Missão

Você vai construir um módulo novo para um app Windows chamado **Hawk** e um app Android que conversa com ele:

- **Gerenciador de Arquivos Android via Wi-Fi:** o PC mostra um QR Code, o celular lê e conecta; daí o PC navega, busca, baixa, envia, move, copia, renomeia e exclui arquivos do celular.

Você faz o módulo **isolado**. Outra IA (Claude Code), que conhece o projeto inteiro, vai plugar seus arquivos no Hawk.

- Siga **exatamente** os nomes de arquivos, funções, canais e eventos deste documento.
- **Não** edite nem entregue arquivos do Hawk fora da lista da seção 9.

## 1. O que é o Hawk (contexto obrigatório)

### Tecnologia
- **Tauri 2** (Rust + WebView2, o Chromium do Windows), só Windows.
- Interface em **HTML + CSS + JavaScript puro**, sem framework, sem bundler, sem módulos ES: scripts comuns com `<script src>`.
- Pasta do frontend: `ui/`, servida pelo Tauri como `frontendDist`. Cada janela é uma pasta: `ui/<janela>/<janela>.html|.css|.js`.

### Rust (`src-tauri/`)
- Crate `hawk`, edition 2021.
- Dependências que já existem (não troque versões):
  - `tauri = "2"` (features `tray-icon`, `image-png`);
  - `serde`, `serde_json` (`preserve_order`);
  - `tiny_http`, `tungstenite 0.24`;
  - **`windows = "=0.58.0"`, versão travada.** Use só a API dessa versão. Se precisar de features novas da crate `windows`, liste-as na entrega.
- Runtime assíncrono: o Tauri já roda um runtime **tokio** multi-thread. Para tarefas async use `tauri::async_runtime::spawn(...)` e **não crie outro runtime**.

### Como a página fala com o Rust
- Existe **um único comando Tauri**, `ipc(channel, args)`.
- O `src-tauri/src/main.rs` tem um `match channel { ... }` que chama cada módulo.
- Você não edita o `main.rs`. Seu módulo expõe:
  ```rust
  pub fn dispatch(channel: &str, args: &[serde_json::Value]) -> serde_json::Value
  pub fn shutdown()
  ```
  O Claude acrescenta a linha `_ if channel.starts_with("phone-") => return phone::dispatch(channel, a),` e chama `phone::shutdown()` ao sair do app.
- `dispatch` roda numa thread bloqueante (`spawn_blocking`). Pode bloquear brevemente, mas operações longas (transferências) devem ser disparadas em tarefas async e reportadas por eventos.

### Eventos do Rust para a página
- Use `crate::core::emit(event: &str, payload: impl serde::Serialize)`: envia a todas as janelas.
- Outras funções que existem e você pode chamar:
  - `crate::core::app()`, que devolve `&tauri::AppHandle`;
  - `crate::core::log_launch(&str)`, que grava no log;
  - `crate::core::home()`, que devolve `PathBuf` da pasta do usuário.

### A janela
- A janela é criada pelo Claude, no padrão das outras:
  - label `phone`;
  - `WebviewUrl::App("phone/phone.html")`;
  - sem moldura, cantos arredondados, sempre no topo;
  - 1000×680, mínimo 860×560, com Minimizar / Maximizar / Fechar próprios.
- **Não** escreva o código que cria a janela.
- A barra de título é um elemento `<header class="top">`: o Hawk arrasta a janela por ela (exceto botões e campos). Mantenha essa classe.

### A ponte JS
- O arquivo `ui/shared/tauri-bridge.js` (do Hawk) cria `window.phone` antes do seu script.
- Você **entrega o bloco** que vai dentro dele (seção 6). O Claude cola no lugar.
- Na página use **só** `window.phone`. Nunca chame `__TAURI__` direto.

### Regras da página (a janela quebra se violar)
1. **Sem internet:** nenhuma fonte, CDN ou imagem externa. Ícones só como SVG embutido.
2. **CSP da página** (coloque exatamente esta meta no `<head>`; a porta é variável, por isso `http://127.0.0.1:*`):
   ```html
   <meta http-equiv="Content-Security-Policy" content="default-src 'self'; connect-src 'self' ipc: http://ipc.localhost; img-src 'self' data: blob: http://127.0.0.1:*; media-src 'self' blob: http://127.0.0.1:*; style-src 'self' 'unsafe-inline'">
   ```
3. **Sem script inline** (nem `onclick=""`). Todo comportamento em `phone.js` com `addEventListener`.
4. **Textos da tela em português do Brasil.** Comentários no código em inglês, curtos.
5. **Nada de `localStorage`** para dados de arquivos. Pode usar só para lembrar a última aba aberta.

## 2. Visual (siga à risca: é o padrão de todas as janelas do Hawk)

A janela carrega primeiro `../shared/theme.css` (já existe) e depois o seu `phone.css`.

**Use só estes tokens para cores.** Eles mudam sozinhos entre o modo escuro e o claro do Windows:

```
--font  "Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif
--win-bg     fundo da janela (#18181b escuro / #f4f4f5 claro)
--win-well   área rebaixada dentro da janela (#141416 / #e4e4e7)
--win-edge   borda de 1px da janela
--ink --ink-2 --ink-3   texto principal / secundário / dicas
--line       divisórias e contornos
--fill --fill-2 --fill-3  caixas e campos / botões / botões em hover
--sunk       controles segmentados, trilhos
--pop --pop-edge  diálogos sobre a janela
--scrim      véu atrás de diálogos
--shadow
--blue --blue-hover  ação principal
--green --red --orange
```

**Regras visuais:**
- Fundo liso e fosco, sem gradientes chamativos, sem brilho neon e sem `rgba(255,255,255,…)` fixo.
- Para um tom de destaque use `color-mix(in srgb, var(--blue) 14%, transparent)`.
- Uma cor nova própria do módulo: declare no `:root` com a versão clara em `@media (prefers-color-scheme: light)`.

**Estrutura e medidas** (iguais às das janelas que já existem):
- `body`:
  - `display:flex; flex-direction:column; height:100%`;
  - `background:var(--win-bg); border:1px solid var(--win-edge); border-radius:12px; overflow:hidden`;
  - `font:13px var(--font); color:var(--ink); -webkit-font-smoothing:antialiased; user-select:none`.
- Barra de título `.top`:
  - `padding:12px 12px 6px 16px`;
  - à esquerda, `.logo` (quadrado 24×24, `border-radius:7px`, fundo `color-mix` da cor do módulo a 16%, ícone SVG 14–15px na cor) e o título em `<b>` de 14px;
  - à direita, botões 28×28 (`border-radius:8px`, cor `--ink-2`, hover `--fill-2`) para Minimizar, Maximizar/Restaurar e Fechar.
- Botões:
  - `.btn`: `height:36px; padding:0 18px; border-radius:12px; background:var(--fill-2); font-weight:600`, hover `--fill-3`;
  - `.btn.primary`: `background:var(--blue); color:#fff`;
  - `.btn.small`: 30px de altura, raio 9px, fonte 12px;
  - destrutivo: contorno vermelho suave (`box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--red) 45%, transparent); color: var(--red)`).
- Campos: `height:34–38px; border-radius:10–12px; background:var(--fill-2); box-shadow: inset 0 0 0 1px var(--line)`, foco com `inset 0 0 0 1.5px var(--blue)`.
- Cards e painéis: `background:var(--fill); box-shadow: inset 0 0 0 1px var(--line); border-radius:12–14px`.
- Diálogo de confirmação:
  - `.scrim` cobrindo a janela (`--scrim` + `backdrop-filter: blur(6px)`);
  - `.dialog` com `background:var(--pop)`, `border-radius:20px`, borda `--pop-edge`, ícone redondo colorido, título 15px, texto `--ink-2`, botões lado a lado.
- Barras de rolagem: `scrollbar-width: thin; scrollbar-color: var(--fill-3) transparent`.
- Animações curtas (0,15–0,25 s) e respeite `prefers-reduced-motion`.
- Cor do módulo (logo e destaques): verde Android `#3ddc84`, com versão clara mais escura (`#1a9e55`).

## 3. Arquitetura de conexão

### Servidor (Windows, Rust)
- `axum` (com `ws`) + `tokio`, dentro do runtime do Tauri.
- Sobe **só enquanto a janela do gerenciador estiver aberta**: `phone-start` liga, `phone-stop` e `shutdown()` desligam.
- Escuta em `0.0.0.0:<porta>`. Tente 53317 e, se ocupada, a próxima livre até 53337.
- **Descoberta do IPv4:** o IPv4 privado da interface Wi-Fi / Ethernet ativa (192.168.x.x, 10.x.x.x, 172.16–31.x.x). Ignore loopback, APIPA (169.254.x.x) e adaptadores virtuais (Hyper-V, VirtualBox, VMware, WSL, VPN), preferindo a interface que tem gateway padrão. Pode usar `GetAdaptersAddresses` (crate `windows`) ou uma crate pequena, como `local-ip-address`.
- **Sessão:**
  - token aleatório de 32 bytes (hex) gerado no `phone-start`;
  - o QR vale 5 minutos;
  - **um celular por vez**;
  - toda requisição HTTP e o WebSocket exigem o token (query `t=` ou header `X-Hawk-Token`), senão 401;
  - ao fechar a janela, o token morre.
- **O QR Code** contém uma URL HTTP do próprio PC:
  ```
  http://<ip>:<porta>/c?t=<token>
  ```
  - Gere o QR em Rust (crate `qrcode`, saída SVG string) e entregue o SVG para a página.
- **`GET /c?t=…`** (para a câmera nativa do celular):
  - devolve uma página HTML mínima que redireciona imediatamente para
    ```
    intent://connect?h=<ip>&p=<porta>&t=<token>#Intent;scheme=hawkfiles;package=local.hawk.files;S.browser_fallback_url=http%3A%2F%2F<ip>%3A<porta>%2Fapk%3Ft%3D<token>;end
    ```
  - a câmera abre a URL no navegador, e o navegador abre o app com os dados;
  - sem o app instalado, cai em `/apk`, que baixa o APK (se o arquivo `HawkArquivos.apk` existir ao lado do executável do Hawk; senão, uma página explicando como instalar).

**Protocolo:** o servidor é só o PC. O celular é sempre o cliente.

**WebSocket `GET /ws?t=…`** (JSON em texto, um objeto por mensagem):
- PC → celular (comandos):
  ```json
  {"id": 12, "cmd": "<comando>", "args": {...}}
  ```
- Celular → PC (respostas):
  ```json
  {"id": 12, "ok": true, "data": ...}
  ```
  ou
  ```json
  {"id": 12, "ok": false, "error": "mensagem em português"}
  ```
- Celular → PC (eventos sem `id`):
  ```json
  {"event": "hello", "data": {"model": "...", "android": "14", "app": "1.0", "mode": "foreground|background"}}
  ```
  e `{"event":"status", "data": {...}}` (bateria e armazenamento a cada 30 s), e `{"event":"bye"}` ao encerrar.
- Ping/pong a cada 15 s. Sem resposta em 40 s = desconectado.

**Comandos (`cmd`)**, com caminhos absolutos do Android (`/storage/emulated/0/...`):

| cmd | args | data da resposta |
|---|---|---|
| `status` | — | `{battery:%, charging:bool, storageTotal:bytes, storageFree:bytes}` |
| `list` | `{path}` | `[{name, path, dir:bool, size, mtime(ms), mime}]` (pastas primeiro, depois nome) |
| `search` | `{root, query, kinds?:["image"…]}` | igual a `list`; busca recursiva por nome e extensão (`.apk` = extensão); máximo de 2000 resultados, com `{truncated:true}` se passar |
| `media` | `{kind:"image"\|"video"\|"audio", query?, offset, limit}` | `{items:[…+ duration(ms) p/ vídeo e áudio, width, height], total}` via MediaStore, mais recente primeiro |
| `apps` | — | `[{id:"whatsapp", name:"WhatsApp", present:bool}]` (começar só com WhatsApp e WhatsApp Business) |
| `appMedia` | `{app:"whatsapp", kind:"image"\|"video"\|"audio"\|"sticker"\|"document", query?, offset, limit}` | `{items, total}` |
| `mkdir` | `{path}` | `{path}` |
| `rename` | `{path, name}` | `{path}` |
| `delete` | `{paths:[…]}` | `{deleted:n, failed:[{path,error}]}` |
| `move` / `copy` | `{paths:[…], dest}` | `{done:n, failed:[…]}`; nome repetido vira `nome (2).ext` |
| `thumb` | `{path, size:256}` | o celular envia a miniatura por **POST /xfer** (abaixo) e responde `{xfer}` |
| `send` | `{path, xfer}` | o celular faz **POST /xfer/{xfer}** com o arquivo (download para o PC) |
| `receive` | `{xfer, dest, name, size}` | o celular faz **GET /xfer/{xfer}** e grava em `dest/name` (upload para o celular) |
| `setMode` | `{mode:"foreground"\|"background"}` | `{mode}` |

**Pastas do WhatsApp** (no Android 11+ ficam em `Android/media/`). Procure nas duas, a nova primeiro:
- nova: `/storage/emulated/0/Android/media/com.whatsapp/WhatsApp/Media/`
- antiga: `/storage/emulated/0/WhatsApp/Media/`
- WhatsApp Business: `com.whatsapp.w4b` e `WhatsApp Business`
- Subpastas: `WhatsApp Images`, `WhatsApp Video`, `WhatsApp Audio` + `WhatsApp Voice Notes`, `WhatsApp Stickers`, `WhatsApp Documents` (inclua `Sent/` e ignore `.nomedia`, `.Statuses` e arquivos que começam com ponto).

**Transferências pesadas** (HTTP com streaming, nunca o arquivo inteiro na memória):
- Cada transferência tem um `xfer` (id aleatório) criado pelo PC.
- `POST /xfer/{xfer}?t=…`: o celular envia o corpo em streaming. O PC grava direto no disco (`tokio::fs::File` + `BodyExt::into_data_stream` / `StreamReader`), em `Downloads\<nome>` ou numa pasta temporária, e emite progresso.
- `GET /xfer/{xfer}?t=…`: o PC serve o arquivo do disco em streaming (`ReaderStream`) com `Content-Length`. O celular grava no destino e emite progresso pelo próprio fluxo; o PC mede o enviado.
- Vários arquivos: uma fila com **até 3 transferências simultâneas**. Baixar vários **não zipa**: vão soltos para Downloads, mantendo a estrutura quando uma pasta é baixada.
- Nome repetido no destino vira `nome (2).ext`.
- Cancelar uma transferência apaga o arquivo parcial.

**Miniaturas e prévia** (servidas à página pelo próprio servidor, em `127.0.0.1`):
- `GET /thumb?t=…&path=…`: devolve do cache (`%LOCALAPPDATA%\Hawk\phone-cache\thumbs`, chave = hash de caminho + mtime). Se não tiver, pede `thumb` ao celular, espera o POST e serve. Limite o cache a 200 MB (o mais antigo sai).
- `GET /media?t=…&path=…`: baixa para o cache e serve com suporte a `Range` (para `<video>`/`<audio>` com busca). Enquanto o arquivo chega, pode servir progressivo; o essencial é tocar.
- A página monta as URLs com `phone.url('/thumb', {path})`, que já inclui porta e token.

## 4. App Android (projeto completo)

**Tecnologia:**
- **Kotlin**, Android Studio / Gradle (Kotlin DSL), minSdk 26, target/compileSdk 34.
- Bibliotecas:
  - OkHttp (WebSocket e HTTP);
  - CameraX + **ML Kit Barcode Scanning na versão empacotada** (funciona offline, sem Google Play Services);
  - AndroidX.
- Nada de Firebase, analytics ou internet além da rede local.

**Identidade:** nome **"Hawk Arquivos"**, pacote `local.hawk.files`, ícone simples (pasta com um falcão estilizado ou só uma pasta) em verde `#3ddc84` sobre fundo escuro.

**Permissões:**
- `INTERNET`, `ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE`, `WAKE_LOCK`, `CAMERA`;
- `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC`, `POST_NOTIFICATIONS`;
- `MANAGE_EXTERNAL_STORAGE` (+ `READ_EXTERNAL_STORAGE` / `WRITE_EXTERNAL_STORAGE` com `maxSdkVersion` para Android ≤ 10);
- `READ_MEDIA_IMAGES` / `VIDEO` / `AUDIO` para o MediaStore no 13+.
- O app é instalado por fora da Play Store (sideload). Pode usar `MANAGE_EXTERNAL_STORAGE`.

**Dois jeitos de abrir:**
1. **Deep link:** `intent-filter` com `scheme="hawkfiles"` e `host="connect"`. Ao abrir por ele:
   - lê `h`, `p` e `t`;
   - garante a permissão "Acesso a todos os arquivos" (tela explicativa e depois `Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION`; ao voltar com a permissão, conecta sozinho);
   - conecta.
2. **Pelo ícone:**
   - abre direto no **scanner de QR em tempo real** (CameraX + ML Kit), em tela cheia com uma moldura;
   - lê a URL `http://<ip>:<porta>/c?t=…` (aceite também `hawkfiles://connect?...`) e conecta;
   - se a câmera for negada, oferece digitar IP, porta e código.

**Tela conectado:**
- nome do PC/IP;
- bateria e espaço do celular;
- transferências em andamento (lista com progresso);
- botão **Desconectar**;
- a escolha do **modo**, lembrada entre usos.

**Os dois modos:**
1. **Somente com a tela ativa (padrão, mais seguro):** a conexão vive só com o app em primeiro plano e o celular desbloqueado. Minimizou, fechou ou bloqueou: desconecta na hora (`onStop`, `ACTION_SCREEN_OFF`) e manda `{"event":"bye"}`.
2. **Em segundo plano:**
   - **Foreground Service** do tipo `dataSync`, com notificação persistente ("Hawk Arquivos conectado a <PC>") e botão **Desconectar** nela;
   - `WifiManager.WifiLock` (modo de alta performance) e um `PARTIAL_WAKE_LOCK` só enquanto houver transferência.
   - A conexão continua com a tela bloqueada ou o app minimizado.

**Implementação dos comandos:**
- Arquivos com `java.io.File`/NIO; mídia por `MediaStore` (paginado).
- Miniaturas com `ContentResolver.loadThumbnail` (Android 10+) ou `ThumbnailUtils`. Vídeo: um quadro.
- Envio e recebimento em streaming com buffer de 64 KB, sem carregar arquivos na memória.
- Excluir via `File.delete()` e atualizar o MediaStore (`MediaScannerConnection.scanFile`).
- Mensagens de erro em português.

**Interface:**
- Material 3, tema escuro e claro seguindo o sistema, verde `#3ddc84` como destaque.
- Telas: Scanner → Permissão → Conectando → Conectado.

## 5. Interface no Windows (`ui/phone/`)

**Antes de conectar** (tela de pareamento, no centro):
- o QR Code (o SVG vindo do Rust, num quadro claro para a câmera ler mesmo no modo escuro);
- abaixo, o endereço (`192.168.0.10:53317`) e o tempo restante do código, com o botão "Gerar novo código";
- passos curtos: "1. Instale o Hawk Arquivos no celular · 2. Aponte a câmera para o código · 3. Permita o acesso aos arquivos".
- Se não houver rede: "Conecte o PC e o celular na mesma rede Wi-Fi".

**Conectado:** layout com **menu lateral esquerdo** (~200px, fundo `--win-well`) e área principal.
- **Topo do menu:**
  - cartão do aparelho: modelo, bateria com ícone e espaço livre/total em barra;
  - o modo atual ("Só com a tela ativa" ou "Segundo plano"), apenas informativo.
- **Itens do menu** (ícone SVG + nome; o ativo com fundo `--fill-2`):
  1. **Todas as Pastas:**
     - explorador de `/storage/emulated/0`, com breadcrumbs clicáveis;
     - em lista, com colunas Nome / Tamanho / Modificado e ícone por tipo;
     - Nova pasta, Renomear (F2 ou menu) e Excluir.
  2. **Imagens:** grade de miniaturas (rolagem infinita com `media` paginado; lazy-load com `IntersectionObserver`). Clique: visualizador em tamanho original sobre a janela, com setas ←/→, **Baixar** e **Excluir**.
  3. **Vídeos:** grade com miniatura e duração. Clique: player (`<video>` com `phone.url('/media')`), **Baixar** e **Excluir**.
  4. **Áudios:** lista com nome, duração e tamanho. Botão play abre um **mini player** fixo no rodapé (play/pause, barra de progresso, tempo); **Baixar** e **Excluir**.
  5. **Aplicativos:**
     - lista dos apps encontrados (WhatsApp; WhatsApp Business se existir);
     - dentro do WhatsApp, abas internas **Imagens · Vídeos · Áudios · Figurinhas · Documentos**, cada uma com a mesma visualização da categoria correspondente (Figurinhas em grade com fundo xadrez discreto, porque são `.webp` transparentes; Documentos em lista);
     - todas com prévia, baixar e excluir.
- **Barra de ferramentas** (em todas as telas, acima do conteúdo):
  - **Busca** com dica "Buscar por nome ou extensão (ex.: .apk)", com debounce de 300 ms:
    - em Todas as Pastas, um texto que começa com `.` ou mais de 2 letras faz busca **global** (`search` a partir de `/storage/emulated/0`), mostrando o caminho de cada resultado;
    - nas outras telas, filtra a categoria (`media`/`appMedia` com `query`);
    - Esc limpa a busca.
  - **Selecionar todos** (checkbox).
  - **Enviar arquivos:** chama `phone.uploadPick(pastaDestino)`. O destino é a pasta aberta; nas abas filtradas, a pasta padrão da categoria: `DCIM/Camera` para imagens e vídeos, `Music` para áudios, `Download` para os demais.
  - **Baixar:** os selecionados vão para a pasta Downloads do Windows.
  - O **Atualizar**.
- **Seleção múltipla:**
  - todo item (arquivo ou pasta) tem checkbox, que aparece no hover e fica sempre visível quando há algo marcado;
  - Ctrl+clique e Shift+clique também selecionam; Ctrl+A seleciona tudo.
  - Com 1 ou mais marcados, aparece uma **barra de ações em massa** (embaixo, flutuante, estilo `--pop`): "N selecionados · **Baixar para o PC** · **Mover para…** · **Copiar para…** · **Excluir**".
  - Mover e Copiar abrem um **seletor de pasta do celular** (diálogo com navegação de pastas, breadcrumbs e "Nova pasta").
  - Excluir pede confirmação no diálogo, com a quantidade.
- **Transferências:** painel recolhível no canto inferior direito. Cada item mostra nome, barra de progresso, velocidade, tempo restante e cancelar. Ao terminar um download, botão "Mostrar na pasta" (`phone.reveal(caminho)`).
- **Arrastar para dentro (Windows → celular):** arquivos e pastas soltos sobre a janela chegam por `phone.onDrop((paths) => ...)` (o Tauri entrega os caminhos reais). Faça upload para a pasta aberta e mostre um destaque "Solte para enviar para <pasta>" durante o arraste (`phone.onDragOver`).
- **Arrastar para fora (celular → Windows):**
  - ao começar a arrastar itens selecionados (evento `dragstart` no item), chame `phone.dragOut(paths)` e cancele o drag HTML (`e.preventDefault()`);
  - o Rust baixa os arquivos para uma pasta temporária e inicia o **drag nativo do Windows** com esses arquivos (crate `drag` da CrabNebula, a mesma do `tauri-plugin-drag`);
  - soltos no Explorer ou na Área de Trabalho, eles são copiados para lá;
  - se o total passar de 300 MB, não arraste: mostre "Arquivos grandes: use Baixar".
- **Desconectado no meio do uso:** um aviso no topo, "Celular desconectado", com "Mostrar novo código". As transferências pendentes falham com mensagem clara.
- **Teclado:**
  - Esc fecha o visualizador ou o diálogo; se não houver nenhum aberto, limpa a seleção;
  - Delete exclui os selecionados (com confirmação);
  - Enter abre a pasta ou a prévia;
  - Backspace sobe uma pasta.
- **Formatação:** tamanhos e datas em pt-BR (`1,2 MB`, `20/11/2026 14:05`).

## 6. Contrato da ponte (`window.phone`): entregue este bloco pronto

Entregue o bloco abaixo **completo** em `bridge-phone.js`. O Claude cola dentro do `tauri-bridge.js`, onde já existem `call(channel, ...args)` (Promise), `send(channel, ...args)` (sem esperar) e `on(event)(callback)`. A assinatura de cada função é fixa. Pode **acrescentar** funções, nunca mudar as que estão aqui.

```js
if (api === 'phone') {
  window.phone = {
    // pairing
    start: () => call('phone-start'),            // -> {ok, ip, port, token, url, qrSvg, expiresAt} | {ok:false, error}
    newCode: () => call('phone-new-code'),       // new token + QR (the old one stops working)
    stop: () => send('phone-stop'),
    onState: on('phone-state'),                  // {state:'waiting'|'connected'|'disconnected', device?, mode?, status?}
    // commands to the phone (section 3 table): resolves with `data`, rejects with the error text
    request: (cmd, args) => call('phone-request', cmd, args || {}).then((r) => (r && r.ok ? r.data : Promise.reject(new Error((r && r.error) || 'Falha')))),
    url: (path, params) => call('phone-url', path, params || {}), // -> 'http://127.0.0.1:<port>/thumb?t=..&path=..'
    // transfers
    download: (paths) => call('phone-download', paths),            // to the Windows Downloads folder -> {ids:[...]}
    uploadPick: (destDir) => call('phone-upload-pick', destDir),   // Windows' open dialog (multi) -> {ids:[...]} | {cancel:true}
    uploadPaths: (paths, destDir) => call('phone-upload', paths, destDir),
    cancel: (id) => send('phone-cancel', id),
    onTransfer: on('phone-transfer'),            // {id, dir:'down'|'up', name, done, total, speed, state:'queued'|'running'|'done'|'error'|'canceled', path?, error?}
    reveal: (path) => send('phone-reveal', path),// opens Explorer with the file selected
    dragOut: (paths) => call('phone-drag-out', paths), // -> {ok} | {ok:false, error}
    onDrop: on('phone-drop'),                    // [paths] dropped on the window (Windows -> phone)
    onDragOver: on('phone-drag-over'),           // {over:bool}
    // the window
    close: () => send('phone-close'),
    minimize: () => send('phone-min'),
    toggleMax: () => call('phone-max').then((on) => !!on, () => false),
  };
}
```

Os canais `phone-close`, `phone-min`, `phone-max` (a janela) e os eventos `phone-drop` / `phone-drag-over` (vindos do drag-drop do Tauri) são ligados pelo Claude. **Todos os outros `phone-*` são do seu `dispatch`.**

## 7. Rust: estrutura do módulo

- Pasta `src-tauri/src/phone/`:
  - `mod.rs`: `dispatch`, `shutdown`, estado global;
  - `server.rs`: axum, rotas, WS;
  - `session.rs`: token, QR, descoberta do IP;
  - `transfer.rs`: fila, streaming, progresso, cache;
  - `dialog.rs`: abrir arquivos com `IFileOpenDialog` + `FOS_ALLOWMULTISELECT` da crate `windows` 0.58, numa thread STA (`CoInitializeEx(None, COINIT_APARTMENTTHREADED)`), dono = a janela `phone`; pasta Downloads com `SHGetKnownFolderPath(&FOLDERID_Downloads, ...)`;
  - `drag.rs`: drag-out.
- O estado compartilhado fica num `OnceLock`/`Mutex` ou num `tokio::sync` dentro do módulo, sem `tauri::State` (o Claude não registra nada no Builder).
- Pedido → resposta pelo WS: `phone-request` envia o comando com um `id` e espera a resposta numa `oneshot`, com timeout de 20 s (busca global: 60 s).
- Progresso: emita `phone-transfer` no máximo 8 vezes por segundo por transferência.
- **Robustez:**
  - nenhum `unwrap()` em dados vindos do celular ou da rede;
  - erros viram `{ok:false, error:"texto em português"}`;
  - caminhos sempre dentro de `/storage/emulated/0` (rejeite `..`);
  - ao desconectar, cancele as transferências e emita `phone-state`.

## 8. Testes que você deve fazer antes de entregar

- **No Windows:**
  - `cargo check` do módulo dentro de um projeto Tauri 2 mínimo com as mesmas dependências da seção 1 (a crate `windows` travada em `=0.58.0`);
  - a página abrindo num navegador com um `window.phone` falso.
- **No Android:** compilar o APK de release (assinado com uma chave de debug/teste) e testar:
  - os dois jeitos de abrir;
  - os dois modos;
  - baixar e enviar arquivos de 1 GB sem estourar memória.

## 9. Entrega (exatamente estes arquivos, cada um **inteiro**, sem "..." nem "resto igual")

**Windows (para o Claude integrar):**
```
src-tauri/src/phone/mod.rs
src-tauri/src/phone/server.rs
src-tauri/src/phone/session.rs
src-tauri/src/phone/transfer.rs
src-tauri/src/phone/dialog.rs
src-tauri/src/phone/drag.rs
ui/phone/phone.html
ui/phone/phone.css
ui/phone/phone.js
bridge-phone.js            (o bloco da seção 6, pronto para colar)
INTEGRACAO.md              (veja abaixo)
```

**Android:**
```
android/                   (o projeto Gradle completo: settings.gradle.kts, build.gradle.kts, app/..., gradle wrapper)
android/HawkArquivos.apk   (o APK de release já compilado)
```

**O `INTEGRACAO.md` deve listar:**
1. As linhas novas do `Cargo.toml`, com versões exatas, por exemplo: `axum = { version = "0.7", features = ["ws"] }`, `tokio`, `tokio-util`, `futures-util`, `qrcode`, `drag` etc.
2. As **features novas da crate `windows` 0.58**, se houver.
3. Tudo que o `dispatch` responde (canal → argumentos → retorno).
4. Os eventos emitidos e seus payloads.
5. Qualquer suposição feita sobre o Hawk que o Claude precise confirmar.
6. Como gerar o APK de novo (comando Gradle).

**Não entregue:** `main.rs`, `Cargo.toml` inteiro, `tauri.conf.json`, `capabilities`, `tauri-bridge.js` inteiro, `theme.css` nem nada do menu do Hawk. Isso é feito pelo Claude.

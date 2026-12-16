# Hawk

Notch para Windows com Claude Code, Antigravity, música e WhatsApp. Feito em **Tauri**: as telas são HTML/CSS/JS e tudo por trás (janela do notch, Claude Code, música, WhatsApp, bandeja) é **Rust**. Ele roda no **WebView2** que já vem no Windows.
Repositório: https://github.com/Persith/hawk. A apresentação está no `README.md`; este arquivo é o guia completo de uso, compilação e publicação.

## Instalar (este PC, outro PC ou o PC de outra pessoa)
Dê dois cliques em **`Instalação Hawk.exe`**, na raiz do projeto. Ele instala só para o seu usuário, em `%LOCALAPPDATA%\Hawk`, e abre o Hawk no topo da tela. Ninguém precisa de Git, Node nem Rust para isso.
- O Windows pode mostrar "O Windows protegeu o computador": clique em **Mais informações > Executar assim mesmo**. O instalador não é assinado.
- Se o PC não tiver o WebView2 (o Windows 11 já tem), o instalador baixa sozinho.
- **Iniciar com o Windows** fica nos Ajustes (engrenagem). O atalho se chama `Hawk.lnk`, na pasta Inicializar.

Para tudo funcionar:
- **Card do Claude:** ter o Claude Code instalado e ligar **Conectar ao Claude Code** nos Ajustes. Feche e reabra as sessões do Claude Code que já estavam abertas.
- **Música:** funciona sozinha com Spotify, navegador e outros players. **Ctrl+Alt+J / K / L** voltam, pausam e passam a música sem abrir o Hawk, e **Ctrl+Alt+, / .** abaixam e aumentam o volume do app que está tocando (de 5 em 5%).
- **WhatsApp:** ter o WhatsApp Desktop da Microsoft Store, logado. Permita o acesso às notificações se o Windows pedir (Configurações > Privacidade e segurança > Notificações). Para enviar em segundo plano, o Hawk reinicia o WhatsApp uma vez com uma porta local (9555); se aparecer "Reiniciar o WhatsApp" na janela do WhatsApp do Hawk, clique nele.
- **Seus dados não vão junto:** contatos, cores e ajustes ficam no `%APPDATA%\hawk` de cada PC, fora do GitHub.

**Ctrl+Alt+H** abre e fecha o painel (Esc também fecha). Com ele aberto pelo teclado: **R** Início, **T** Claude, **Y** Antigravity, **U** Música, **I** WhatsApp, **O** Conversor MarkItDown e **P** Temporizador (as mesmas abas na barra de baixo). Na tela de atalhos (botão de teclado ao lado da engrenagem), cada categoria tem seu título e cada serviço seu card. Fechado, o Hawk volta para o Início; só os avisos (Claude, Antigravity, WhatsApp) abrem direto na tela deles.
**Modo compacto e modo completo do menu.** Por padrão o Início mostra os cards em destaque (modo compacto), com o **Buscar** no canto esquerdo do topo e a aba **Apps** (tecla **G**, a última, depois do Temporizador). Digitar no Buscar procura em todas as telas e funções, não só nos cards em destaque; apagando o texto, os cards em destaque voltam. A aba Apps mostra o modo completo só naquela abertura (de novo, ou R, volta aos cards em destaque); fechado e aberto de novo, o Hawk volta ao compacto. Digitando no Buscar, o G é só uma letra. **Abrir sempre no modo completo** (Ajustes > Sistema, a primeira opção, desligada por padrão) deixa o Hawk sempre no modo completo e tira a aba Apps. No modo completo, o Início troca os cards em destaque por um card para cada tela e função do Hawk (Claude, Antigravity, Música, WhatsApp, Coletor de Cor e lista, Coletor de texto e lista, MarkItDown, Temporizador, Dispositivos, Microfone, Atalhos, Ajustes, Personalizar, Tamanho), em 3 seções (Apps e contexto ativo, Captura e utilitários, Sistema e ajustes), 2 por linha, com o atalho de cada um como tecla à direita, o estado ao vivo dos apps e ícones com borda squircle; o painel já abre no tamanho certo para mostrar todos. Um clique abre a tela ou faz o mesmo que o atalho. Funções desligadas nos Ajustes não aparecem. O **Buscar** (clique ou **Ctrl+F**): digite o nome (ou uma palavra como "cor", "bateria", "pdf") e só os cards que combinam ficam, com o Hawk do tamanho deles; Enter abre o primeiro, Esc limpa. Nas outras telas (teclas R T Y U…), o canto volta a mostrar o nome da tela.
Todos os atalhos abaixo podem ser trocados no botão de teclado ao lado da engrenagem > **Editar atalhos** (clique no atalho e aperte a combinação nova; precisa ter Ctrl, Alt ou Win, e não pode repetir o de outra função).
- **Ctrl+Alt+M** muta e desmuta o microfone; enquanto estiver mudo, o notch mostra "mudo" em vermelho do lado dos olhos.
- **Ctrl+Alt+P** (ou **P** e a aba do Temporizador, com o painel aberto) abre o Temporizador dentro do painel: ajuste horas, minutos e segundos com a roda do mouse em cima do número, ou clique nele e use W / ↑ e S / ↓, e aperte Iniciar (Enter); o painel fecha e a contagem fica no notch, em azul; ao terminar, os olhos ficam amarelos com "Temporizador finalizado!" até você abrir o Hawk.
- **Lembrete de Água** (card no modo completo, ou Buscar "água" + Enter): escolha a cada 30 minutos, 1 hora ou 2 horas. Na hora, o notch cresce um pouco e enche de água azul com "Hora de beber água!": **Bebi água** recomeça a contagem dali, **Cancelar por hoje** para os avisos até amanhã. Com o painel aberto, o aviso espera ele fechar (uma gotinha na barra de cima avisa). Na tela dele há também **Pausar por hoje** e **Desativar lembretes**; a escolha fica salva em `%APPDATA%\hawk\water.json`.
- **Notas e A Fazer** (**Ctrl+Alt+N**, o card no modo completo, ou Buscar "notas" + Enter): uma janela no centro para criar um **Lembrete** (texto) ou um **A Fazer** (lista); ao salvar, a nota enrola e vai para a borda direita da tela (mini, com a seta ← para abrir). Aberta: os botões são ícones no cabeçalho (o nome aparece com o mouse parado em cima), duplo clique no texto edita, a borda de baixo arrasta a altura (só para o espaço livre da coluna daquele monitor; a altura fica salva), e a borda esquerda arrasta a largura (de 220 até 640 px ou 45% da tela; o canto de baixo à esquerda muda as duas; a largura fica salva). O Lembrete, ao criar e ao editar, tem uma barra de formatação (negrito, itálico, sublinhado, título, lista numerada, lista com marcadores e link; Ctrl+B/I/U/K) e fica salvo como markdown simples (`ui/notes/note-format.js`, barra em `note-editor.js`); colar cola só o texto. Na nota aberta, links `http(s)://` e `www.` são clicáveis e abrem no navegador (no A Fazer, sem marcar o item). Minimizar, Editar, Guardar no Hawk (vira uma tirinha presa por um alfinete vermelho deitado do lado esquerdo do notch; um clique devolve para a borda; com mais de uma, abre a escolha ou "Restaurar todas") e Excluir (sempre confirma; a nota se despedaça ali mesmo). Até 8 notas (somando as da borda e as guardadas), nas cores azul, amarelo, verde e lilás, que se repetem a partir da 5ª (a nova pega a cor menos usada e nunca a da nota logo acima). Num monitor com até 4 notas todas podem ficar abertas; com 5 ou mais, no máximo 3 abertas ali (abrir a 4ª minimiza a aberta há mais tempo, e uma nota aberta solta num monitor assim chega minimizada), e a altura delas desconta as minimizadas, para todas caberem entre o topo e a barra de tarefas; dá para arrastar para outra posição ou para a borda de outro monitor. Ficam salvas em `%APPDATA%\hawk
- **Estilo dos olhos** (Ajustes → Aparência → "Alterar estilo dos olhos do Hawk" → Alterar): 13 estilos (o padrão e os 12 do `kit-olhos`), em rádio, com o notch em tamanho real mostrando o escolhido na hora; só salva no Aplicar. Ficam em `ui/renderer/eyes/<id>/` (o núcleo é `eyes/eyes-core.js`, a lista `eyes/temas.js`). Os estilos com cores próprias apagam "Cor dos olhos" e "Brilho dos olhos" no Personalizar (só o padrão e o Banguela usam essas cores).
- **Kit Desenvolvedor** (card no menu completo, ou Buscar "cpf", "cnpj", "comparar", "qr"...): uma janela com gerador e validador de CPF (com UF), CNPJ (numérico e alfanumérico), placa (Mercosul e antiga), Cartão do SUS e cartão de crédito de teste (Luhn, 6 bandeiras), contador de caracteres, comparador de textos e leitor de QR Code (imagem escolhida, arrastada ou print colado com Ctrl+V; o texto lido aparece para copiar; sem câmera, `ui/devkit/devkit-qrcode.js`, também feito pelo Gemini). Botões Minimizar e Maximizar (ocupa a área de trabalho, sem tela cheia; maximizado deixa de ser "sempre no topo" para o Hawk ficar na frente). Tudo offline, nada salvo. Página em `ui/devkit/` (feita pelo Gemini a partir de `docs/kit-desenvolvedor-gemini.md`; no console, `devkitSelfTest()` confere os geradores), janela em `src-tauri/src/devkit.rs`.
otes.json`. A fonte de caneta é a Caveat (licença OFL, junto do Hawk).
- **Conversão de arquivos em tempo real** (Ajustes > Sistema; pede antes a pasta, "Criar pasta Arquivos convertidos" em Documentos ou outra): arraste um arquivo em qualquer lugar do Windows (ou, com essa opção desligada, só por cima do Hawk) e solte no Hawk; ele lê o começo do arquivo para saber o tipo de verdade (não confia na extensão) e mostra os formatos possíveis em cards (imagem, vídeo, áudio, documento, PDF, planilha, apresentação, dados, 3D, CAD). Com o MarkItDown ligado, antes aparecem dois cards: outros formatos ou .md. Tudo roda offline com programas baixados uma vez, na hora que você quiser, na lista "Extensões de conversão" dos Ajustes (FFmpeg, ImageMagick e VTracer, Pandoc e Poppler, LibreOffice, DuckDB/yq/SQLite, Assimp, FreeCAD, FluidSynth); ficam em `%LOCALAPPDATA%\Hawk-Conversor`. O texto de imagens (OCR) usa o do próprio Windows. Programas (.exe, .dll, .msi...) não são convertidos.
- **Mover o Hawk:** arrastando pelos olhos do notch fechado ou, com ele aberto, pelo relógio e a data no topo (a mãozinha aparece nos dois; em qualquer outra parte não acontece nada). Ele fica pendurado no mouse por uma corda, com olhos de medo, e ao soltar gruda no topo da tela ou logo acima da barra do Windows, o que estiver mais perto.
- **Ctrl+Alt+B** mostra os dispositivos Bluetooth conectados (fone, mouse, teclado) e a bateria de cada um. Ao conectar um, o notch mostra o nome e a bateria; quando a bateria de um chega a 20%, os olhos ficam vermelhos e o notch avisa. A bateria aparece quando o Windows informa (a mesma de Configurações > Bluetooth).
  Aparelhos sem fio por **dongle 2,4 GHz da Logitech** (mouse / teclado em receptor LIGHTSPEED, Unifying ou Bolt, e fones da série G) aparecem na mesma lista, com a bateria real lida do dongle.

- **Ctrl+Alt+C** liga o **Coletor de Cor**: a tela congela (uma foto dela só na memória, apagada ao terminar) e os olhos pegam a cor sob o mouse; o notch mostra HEX / RGB. Uma lupa acompanha o cursor desde o início: roda do mouse para frente aproxima, para trás afasta; o clique esquerdo pega a cor e ela já vai para a área de transferência (HEX sem o #: é só dar Ctrl+V); Esc ou um clique nos olhos do Hawk cancela.
- **Ctrl+Alt+V** abre a lista das últimas 8 cores (a mais nova em cima), cada uma com botão que copia o HEX sem o # (ex.: 1E90FF). Ao copiar, os olhos ficam na cor por 2,5 s e piscam; a lista fecha 2,5 s depois de copiar, com Ctrl+Alt+V de novo ou ao clicar em outra janela. A lista existe só enquanto o Hawk está aberto. O Coletor de Cor liga e desliga em **Ajustes > Sistema** (desligado, os dois atalhos ficam livres).
- **Ctrl+Alt+T** liga o **Coletor de texto** (o mesmo reconhecimento de texto do Windows que o Text Grab usa, offline): a tela congela e escurece, o mouse vira uma mira; clique e arraste um retângulo sobre o texto e solte. O texto já vai para a área de transferência (Ctrl+V cola), o notch mostra "Texto copiado" e os olhos ficam amarelos por 2,5 s e piscam. Com o esquerdo segurado, o botão direito desfaz a seleção para fazer outra; Esc sai. O Windows lê os idiomas instalados nele (português incluso).
- **Ctrl+Alt+Y** abre a lista dos últimos 6 textos (o mais novo em cima, só a primeira linha com "..."): um botão abre o texto completo numa janela do Hawk (com Copiar) e outro copia de novo. Fecha como a lista de cores; existe só enquanto o Hawk está aberto. Liga e desliga em **Ajustes > Sistema > Coletor de texto**.
- A aba **O** (ou o card MarkItDown) abre o **Conversor MarkItDown**: escolha um arquivo (PDF, Word, PowerPoint, Excel, imagens, áudio, HTML, CSV/JSON/XML, ZIP) ou cole um link do YouTube; o .md vai para a pasta escolhida. Para ligar: **Ajustes > Sistema > Conversor MarkItDown** e escolha **Criar pasta do Hawk** (Documentos\MDs do Hawk) ou **Selecionar pasta**. Na primeira vez o Hawk baixa o conversor (Python próprio + MarkItDown, ~1 min, em %LOCALAPPDATA%\Hawk-MarkItDown); nada mais precisa ser instalado. Durante a conversão uma bolinha gira até terminar. A fala dos áudios é transcrita em português e precisa de internet. Extras opcionais, na própria janela: **Instalar ffmpeg** (MP3/M4A; baixa ~110 MB do GitHub, poucos segundos, fica em Hawk-MarkItDown\ffmpeg) e **Adicionar chave** da sua IA (Claude `sk-ant-…`, ChatGPT `sk-…` ou Gemini `AIza…`) para descrever imagens; a chave é verificada, guardada criptografada (DPAPI, ia.key) e depois aparece com um check verde e **Alterar chave**. Com a chave, as imagens são enviadas a essa IA e o uso é cobrado na conta dela.
- Mouses **Attack Shark** no dongle 2,4 GHz (X6, X11 e outros com o receptor Beken 1D57) também aparecem na lista, com a bateria que o próprio mouse manda a cada ~2 s.

## Scan de dongles (Havit, Redragon, Attack Shark…)
Para o Hawk aprender a ler a bateria de aparelhos sem fio de outras marcas, rode **uma vez** no PC onde eles estão (o do serviço): dois cliques em **`scripts\scan-dongles.cmd`**, mexendo o mouse e apertando teclas enquanto ele roda. Ele **só lê**, não muda nada nos aparelhos, e grava `scripts\scan-dongles-resultado.txt` (sem dados pessoais). Depois faça `git push` e peça ao Claude para adicionar os aparelhos. Enquanto esse arquivo não existir, o `scripts\atualizar.cmd` lembra de rodar o scan no final.

## Atualizar este PC com o que foi feito no outro
Dois cliques em **`scripts\atualizar.cmd`**, ou no terminal, na pasta do projeto:
```bash
npm run atualizar
```
Ele faz tudo sozinho:
1. Puxa as últimas alterações do GitHub (`git pull`). O `Instalação Hawk.exe` vem junto, já com elas.
2. Roda `npm install` se as dependências mudaram.
3. Se o código for mais novo que o instalador, ou se houver alterações locais no código, gera um instalador novo a partir dele (precisa do Rust; sem ele, usa o do GitHub e avisa).
4. Instala por cima do Hawk que está rodando e o abre de novo.
5. Apaga as sobras do Hawk antigo (Electron), como a pasta `dist`.

### Dia de muitas alterações no outro PC
- **No PC onde se trabalha:** cada alteração aprovada é commitada e enviada (`git push`) na hora, já com o `Instalação Hawk.exe` gerado de novo. Assim o GitHub fica sempre com tudo, mesmo que o dia acabe no meio de uma tarefa. Antes de sair, confira se não sobrou nada sem enviar:
  ```bash
  git status -sb
  ```
  Se a primeira linha mostrar `[ahead N]` ou aparecerem arquivos listados, peça ao Claude para commitar e enviar.
- **No PC de casa:** basta rodar o `scripts\atualizar.cmd` **uma vez**, no fim do dia. Ele pega todos os commits do dia de uma vez e instala a última versão. Não precisa rodar após cada alteração.
- Não deixe alterações sem commit no PC de casa: o `git pull` para se houver conflito, e nada é instalado (o script avisa). A única exceção é o `Instalação Hawk.exe` gerado ali, que o script troca sozinho pelo do GitHub.

### graphify no PC de casa (uma vez)
O mapa do código (`graphify-out/`) e os hooks dele não vão pelo Git, porque apontam para o Python de cada PC. Para o Claude consultar o grafo em vez de ler arquivos inteiros (gasta bem menos tokens), rode uma vez na pasta do projeto:
```bash
pip install graphifyy
```
```bash
graphify hook install
```
```bash
graphify claude install
```
```bash
graphify update .
```
Depois disso, o grafo se atualiza sozinho a cada commit, `git pull` ou troca de branch.

## Alterar o Hawk e gerar uma versão nova

### O que precisa ter instalado (uma vez por PC)
```bash
winget install Git.Git OpenJS.NodeJS.LTS GitHub.cli Rustlang.Rustup BrechtSanders.WinLibs.POSIX.UCRT
```
```bash
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
```
```bash
rustup default stable-x86_64-pc-windows-gnu
```
O WinLibs é o MinGW (`dlltool`, `windres`). Ele substitui as ferramentas de build do Visual Studio, que ocupam vários GB.

### Caminho sem acento e pasta do build (automáticos)
- O `windres` do MinGW não aceita o "Á" de "Área de Trabalho". Se a pasta do projeto tiver acento, o `npm run build` / `npm run instalador` (`scripts/build.js`) compila por uma **junção** sem acento, `%USERPROFILE%\hawk`, que ele cria na primeira vez (ou reaproveita, se já apontar para o projeto).
- O build vai para `%LOCALAPPDATA%\hawk-build`, fora do OneDrive, porque ocupa alguns GB. Vale para qualquer PC e nome de usuário, sem configurar nada.

### Gerar o instalador e instalar
1. Antes de começar, pegue o que foi feito no outro PC:
   ```bash
   git pull
   ```
2. Faça a alteração. Pedindo ao Claude Code é mais fácil: ele lê o `CLAUDE.md`.
3. Gere o **`Instalação Hawk.exe`**:
   ```bash
   npm install
   ```
   ```bash
   npm run instalador
   ```
4. Instale neste PC: dois cliques em `scripts\reinstalar.cmd`. Ele fecha o Hawk, instala sem perguntas e abre de novo.
5. Mande para o GitHub. O instalador novo vai junto, e no outro PC basta o `scripts\atualizar.cmd`:
   ```bash
   git add -A
   ```
   ```bash
   git commit -m "o que mudou"
   ```
   ```bash
   git push
   ```

**`WebView2Loader.dll`:** com a toolchain GNU, o Hawk carrega o WebView2 por essa DLL, que precisa ficar ao lado do `hawk.exe`. Sem ela, o Windows mostra "WebView2Loader.dll não foi encontrado". A cópia fica em `src-tauri/WebView2Loader.dll`, e o `tauri.conf.json` (`bundle.resources`) manda o instalador colocá-la na pasta do Hawk. Não apague esse arquivo. Ela vem do pacote `webview2-com-sys` do Rust; numa atualização dele, copie a nova de `%USERPROFILE%\.cargo\registry\src\*\webview2-com-sys-*\x64\`.

### Publicar uma versão (atualização automática)
Desde a 2.0.1, o Hawk se atualiza sozinho pelo GitHub (`src-tauri/src/updater.rs`). Funciona assim:
- 20 s depois de abrir e a cada 4 h, ele lê `latest.json` no repositório **público** `Persith/hawk-releases`;
- quando a versão de lá é mais nova, mostra o aviso no notch (**Atualizar** / **Depois**) e a seção em Ajustes → Geral → Atualizações.

Para publicar (o Claude faz isso quando você pedir):
```powershell
powershell -ExecutionPolicy Bypass -File scripts\publicar.ps1 -Versao 2.1.0 -Notas "O que mudou"
```
O script:
- acerta a versão no `package.json`, no `tauri.conf.json` e no `Cargo.toml`;
- compila e assina o instalador;
- publica no `hawk-releases` o instalador, o `.sig`, o `latest.json` e o `Hawk-Setup.exe`. Este tem nome fixo, para o link de download do site: `https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Setup.exe`.

**A chave de assinatura** fica em `%USERPROFILE%\.hawk-chaves\hawk-updater.key`, **fora do Git**. 
- Para publicar de outro PC, copie a pasta `.hawk-chaves` para ele (pen drive ou gerenciador de senhas, nunca o GitHub).
- Sem a chave, o `npm run instalador` funciona, mas o instalador sai sem assinatura e não serve como atualização.
- **Se a chave se perder, os Hawks já instalados não aceitam mais atualizações.**

## Notas para o Claude
- **Estrutura.**
  - `ui/`: as telas (painel em `ui/renderer`, janela do WhatsApp em `ui/whatsapp`, janela de resposta em `ui/reply`). O `ui/shared/tauri-bridge.js` dá às páginas as APIs `window.hawk`, `window.wa` e `window.reply`; cada página o carrega primeiro.
  - `src-tauri/src/`: o Rust, com a lista de módulos no topo do `main.rs`. Toda chamada das páginas chega como `ipc(canal, argumentos)`.
  - **Clique que atravessa a janela:** a página informa onde o notch está, e o `window.rs` liga e desliga "ignorar o mouse" conforme o cursor.
- **Toolchain GNU:** o linker descarta o manifesto do Tauri. O `scripts/manifest.ps1` roda como `beforeBundleCommand` e coloca o manifesto completo no `hawk.exe`; sem ele, o notch ganha uma barra de título.
- **O Hawk instalado** fica em `%LOCALAPPDATA%\Hawk\hawk.exe`, usa a porta 47821 e os dados em `%APPDATA%\hawk`. O identificador do app é `local.hawk2` (mantido para atualizar a instalação existente em vez de criar outra).
- **Claude Code no desktop (app da Microsoft Store):** os arquivos que ele grava em `%APPDATA%`/`%LOCALAPPDATA%` e os programas que ele abre ficam numa cópia isolada (`%LOCALAPPDATA%\Packages\Claude_*\LocalCache`). Para instalar ou abrir o Hawk de verdade, abra pelo Explorer (`explorer.exe <arquivo>`), como o `scripts\reinstalar.cmd`.
- **App do Claude empacotado (MSIX):** dentro dele, o empacotador NSIS falha com `os error 4395`. Compile e publique por fora: um `.cmd` aberto com `explorer.exe`, que roda o `npm run instalador` ou o `scripts\publicar.ps1` e grava um log.
- **Release só de Windows:** os links `latest/download/Hawk-Linux.*` quebram se o release novo não tiver os pacotes de Linux. Gere os dois, ou copie os da versão anterior (`gh release download` + `gh release upload`).
- **App Android (`android/`):** o APK público fica no release `app-android` do `Persith/hawk-releases` (não marcado como "latest"). Para trocar: `gh release upload app-android android\HawkArquivos.apk -R Persith/hawk-releases --clobber`. Ele é assinado com a chave de depuração do PC onde foi gerado: compilar em outro PC muda a assinatura, e o celular recusa a atualização.
- **Sem conta e sem cobrança:** até a 2.1.16 o Hawk tinha login, licença e loja. Tudo isso saiu; não recrie travas nem telas de compra.
- **Privacidade nos testes:** nunca imprima nem mostre nomes ou mensagens reais do WhatsApp. Use só contagens e borre os prints. Envio real só com o OK do usuário. `HAWK_WA_DRYRUN=1` faz a ponte fazer tudo menos apertar Enter.
- **Prints:** os de antes e depois das mudanças vão em `prints/`, com número sequencial.
- **Git:** os commits usam o nome Persith e o e-mail noreply do GitHub, configurados só no repositório, sem `--global`:
  ```bash
  git config user.name "Persith"
  git config user.email "<id>+Persith@users.noreply.github.com"
  ```
  O `<id>` sai de `gh api user --jq .id`. Rode `git pull` antes de começar e `git push` quando terminar, porque o projeto é usado em dois PCs.

---

## Linux (Ubuntu 22.04/24.04, Debian 12, Fedora 40+, Linux Mint 21+)

O Hawk no Linux compila no mesmo repositório (`src-tauri/tauri.linux.conf.json`) gerando `.AppImage` e `.deb` para `x86_64`.

### 1. Dependências para compilar no Ubuntu 22.04 / WSL2
```bash
sudo apt update
sudo apt install -y \
  build-essential pkg-config curl git clang libclang-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev \
  libssl-dev libudev-dev libdbus-1-dev libpulse-dev libpipewire-0.3-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  libgtk-layer-shell-dev libxdo-dev \
  tesseract-ocr tesseract-ocr-por python3-venv patchelf fuse libfuse2
```
> **Ferramentas:** Rust (`rustup`, stable x86_64) e Node.js 22 (`node`, `npm`).

### 2. Como compilar e gerar os instaladores
Compile sempre num diretório nativo do Linux (no WSL, faça `rsync` para `~/hawk-linux/` sem `target/` nem `node_modules/` para evitar lentidão de I/O no `/mnt/c`):
```bash
npm install
npm run build        # usa ~/.cache/hawk-build e ~/.hawk-chaves/hawk-updater.key (se existir)
npm run instalador   # copia Hawk_<versão>_amd64.AppImage e Hawk_<versão>_amd64.deb para a raiz
```
- **Chave de atualização (`~/.hawk-chaves/hawk-updater.key`):** mesma chave usada no Windows (`%USERPROFILE%\.hawk-chaves\hawk-updater.key`). Sem ela, o `build.js` avisa e gera os pacotes sem assinatura (`createUpdaterArtifacts: false`), que servem para instalação local mas não como atualização automática. **Nunca coloque a chave no Git.**
- **WSLg / container sem FUSE:** o `build.js` ativa `APPIMAGE_EXTRACT_AND_RUN=1` automaticamente quando `/dev/fuse` não existe; ao executar um AppImage gerado sem FUSE, use:
  ```bash
  ./Hawk_<versão>_amd64.AppImage --appimage-extract-and-run
  ```
- **Instalar o `.deb` gerado:**
  ```bash
  sudo apt install -y ./Hawk_<versão>_amd64.deb
  ```

### 3. Como publicar (ordem obrigatória: Windows primeiro, Linux depois)
1. **No Windows (cria a release `v<versão>` e o `latest.json` base):**
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\publicar.ps1 -Versao <X.Y.Z> -Notas "O que mudou"
   ```
   *(Se o release `v<X.Y.Z>` já existir, o `publicar.ps1` preserva entradas não-Windows do `latest.json` e usa `gh release upload --clobber`.)*
2. **No Linux / WSL2 (com `gh` autenticado e `~/.hawk-chaves/hawk-updater.key` presente):**
   ```bash
   bash scripts/publicar-linux.sh --versao <X.Y.Z> --simular   # prévia local sem enviar nada
   bash scripts/publicar-linux.sh --versao <X.Y.Z>             # compila, mescla linux-x86_64 + linux-x86_64-deb e envia
   ```
   Use `--sem-build` se já tiver rodado `npm run build` para aquela versão. O script mantém intactas todas as chaves `windows-*` no `latest.json` e também atualiza os links fixos `Hawk-Linux.AppImage` e `Hawk-Linux.deb`.

### 4. Checklist para testar num Linux de verdade (fora do WSLg)
Testes pendentes de hardware/sessão física listados no plano:
- **Ubuntu 24.04 GNOME Wayland:** primeiro uso abre o guia "Deixar o Hawk sempre no topo"; modo XWayland mantém o notch no topo; extensão GNOME instala, ativa após re-login e "Verificar agora" marca ✓; clique atravessa fora da ilha; atalhos funcionam; área de transferência KVM exibe aviso de foco.
- **KDE Plasma 5.27 / 6 Wayland:** `libgtk-layer-shell0` deixa o notch no topo sem precisar de guia e Notas ancoram na borda direita.
- **Linux Mint (Cinnamon, X11):** tudo funciona sem abrir o guia de Wayland.
- **Sway / Hyprland:** testado opcionalmente via card **Modo de compatibilidade (pede senha)** (`evdev`/`uinput`) e remoção da regra `71-hawk-kvm.rules` ao desligar.
- **Mídia e dispositivos:** MPRIS com Spotify, Firefox e VLC; Sons Ambientes MP3 via GStreamer; fone Bluetooth + mouse Logitech 2.4 GHz via dongle (`70-hawk.rules`).
- **KVM LAN real Linux ↔ Windows:** nos dois sentidos em X11 e Wayland (borda, teclado ABNT2, "Ver tela" JPEG, `Ctrl+C`/`Ctrl+V` de arquivos e arrastar Windows → Linux).
- **AppImage + autoupdate em Fedora / Debian:** abrir o `.AppImage` fora do Ubuntu e conferir atualização automática ponta a ponta pela release de teste.

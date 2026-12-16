# Creates (or completes) the Gemini working folder: <root>\<module>\LEIA-ME.md for every Hawk module, plus the general
# rules (docs/fluxo-gemini/REGRAS-GEMINI.md) as <root>\LEIA-ME.md. Never overwrites a module's LEIA-ME.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\fluxo-gemini.ps1 -root "<pasta do Gemini>\Hawk"
param([Parameter(Mandatory)][string]$root)
$enc = New-Object Text.UTF8Encoding $false
$mods = [ordered]@{
  'Notch e Painel'            = @('A janela principal do Hawk: o notch no topo da tela, o painel que abre, as abas, o arrastar e a área clicável.', 'src-tauri/src/window.rs, tray.rs, core.rs, main.rs', 'ui/renderer/index.html, boot.js, core.js, home.js, drag.js, css/island.css, base.css, tabs.css, cards.css, detail.css')
  'Menu Completo e Ajustes'   = @('O menu completo (mosaico de cards), a tela de Ajustes e as configurações salvas.', 'src-tauri/src/settings.rs, core.rs (BOOL_SETTINGS)', 'ui/renderer/full-menu.js, settings-view.js, css/tiles.css, settings.css')
  'Atalhos'                   = @('Os atalhos globais (Ctrl+Alt+...) e a tela para trocá-los.', 'src-tauri/src/shortcuts.rs', 'ui/renderer/shortcuts-view.js')
  'Claude Code'               = @('O card do Claude Code: hooks, permissões e perguntas pelo painel, a janela de resposta.', 'src-tauri/src/claude.rs, reply.rs', 'ui/renderer/claude-card.js, claude-state.js, ui/reply/')
  'Antigravity'               = @('O card do Antigravity: acompanha os eventos e mostra as respostas pelo Hawk.', 'src-tauri/src/antigravity.rs, feeds.rs', 'ui/renderer/ag-card.js')
  'ChatGPT'                   = @('O card do ChatGPT: observa o app do ChatGPT (UI Automation) e avisa quando a resposta termina.', 'src-tauri/src/chatgpt.rs', 'ui/renderer/gpt-card.js, icons/chatgpt.svg')
  'WhatsApp'                  = @('Mensagens do WhatsApp no notch, a janela de contatos, sugestões e envio de respostas. Nunca use nomes ou mensagens reais em testes.', 'src-tauri/src/wa_window.rs, wa_inbox.rs, wa_bridge.rs, wa_assistant.rs, wa_suggest.rs, notify.rs', 'ui/whatsapp/, ui/renderer/wa-card.js')
  'Música'                    = @('O card de música: sessão de mídia do Windows, play/pause, volume, capa.', 'src-tauri/src/media.rs', 'ui/renderer/music.js')
  'Sons Ambientes'            = @('Chuva, trovão, ondas, cafeteria e lareira em loop, com temporizador, mini player e volume.', '(só front-end)', 'ui/renderer/ambient.js, css/ambient.css, sounds/')
  'Temporizador'              = @('A contagem regressiva (Ctrl+Alt+P) no painel e no notch.', 'src-tauri/src/timer.rs', 'ui/renderer/timer-view.js, countdown.js, css/timer.css')
  'Lembrete de Água'          = @('O lembrete de beber água: intervalo, pausa do dia, aviso.', 'src-tauri/src/water.rs', 'ui/renderer/water.js, css/water.css')
  'Notas e A Fazer'           = @('As notas de papel na borda da tela ou fixadas no notch, e as listas A Fazer.', 'src-tauri/src/notes.rs', 'ui/notes/, ui/renderer/notes-pins.js, css/notes.css')
  'Captura de Tela'           = @('Ctrl+Alt+S: seleção na tela congelada e o editor (lápis, seta, texto) para copiar ou salvar.', 'src-tauri/src/shot.rs, ocr.rs (a seleção)', 'ui/shot/')
  'Coletor de Cor'            = @('Ctrl+Alt+C: a cor de qualquer pixel, a lupa, as últimas cores.', 'src-tauri/src/picker.rs', 'ui/picker/, ui/renderer/picker.js')
  'Coletor de Texto'          = @('Ctrl+Alt+T: OCR do Windows num retângulo da tela, os últimos textos.', 'src-tauri/src/ocr.rs', 'ui/ocrtext/, ui/renderer/ocr.js')
  'Conversão de Arquivos'     = @('Solta um arquivo e converte para outro formato (FFmpeg, ImageMagick, Pandoc, LibreOffice baixados sob demanda).', 'src-tauri/src/conv.rs, conv_engines.rs', 'ui/renderer/convert.js, conv-settings.js, css/convert.css')
  'Conversor MarkItDown'      = @('Converte documentos para Markdown com o MarkItDown, na janela própria.', 'src-tauri/src/markitdown.rs', 'ui/markitdown/, ui/renderer/md-settings.js')
  'Kit Desenvolvedor'         = @('Geradores de dados de teste (CPF, CNPJ, placa, SUS, cartão), contador e comparador de textos, leitor de QR.', 'src-tauri/src/devkit.rs', 'ui/devkit/')
  'Bluetooth e Dispositivos'  = @('Microfone (Ctrl+Alt+M), dispositivos Bluetooth e dongles 2.4 GHz com bateria, janela do Galaxy Buds.', 'src-tauri/src/devices.rs, dongles.rs, buds.rs', 'ui/renderer/devices.js, ui/buds/')
  'Olhos'                     = @('Os olhos do notch que seguem o mouse e os temas de olhos.', 'src-tauri/src/feeds.rs (seguir o mouse)', 'ui/renderer/eyes/, eyes-view.js, css/eyes.css')
  'Compartilhamento de Mouse' = @('KVM pela rede: mouse e teclado passam para outro PC com o Hawk ao encostar na borda, cursor remoto com o nome do PC, arquivos entre os PCs.', 'src-tauri/src/kvm/*, kvm_window.rs', 'ui/kvm/')
  'Gerenciar Arquivos Celular'= @('Gerenciador de arquivos do Android pelo Wi-Fi: pareamento por QR, navegar, enviar e baixar, app Hawk Arquivos.', 'src-tauri/src/phone/*, phone_window.rs', 'ui/phone/, android/ (app Kotlin)')
  'Atualização Automática'    = @('O Hawk procura versão nova (GitHub Releases), avisa no notch e se atualiza com um clique (tauri-plugin-updater).', 'src-tauri/src/updater.rs, tauri.conf.json (plugins.updater)', 'ui/renderer/update.js, css/update.css')
  'linux'                     = @('A versão do Hawk para Linux (X11 e Wayland): cada serviço com o equivalente no Linux, o "sempre no topo" por ambiente, AppImage e .deb, atualização automática. A versão Windows não pode quebrar.', 'src-tauri/src/* (código Linux separado por cfg(target_os)), Cargo.toml, tauri.conf.json', 'ui/onboarding-linux/ (o guia do sempre no topo), ui/shared/tauri-bridge.js')
  'Site'                      = @('O site público do Hawk: landing page, download e catálogo de olhos.', '(sem Rust: site estático)', 'site/')
}
New-Item -ItemType Directory -Force $root | Out-Null
foreach ($name in $mods.Keys) {
  $d = Join-Path $root $name
  New-Item -ItemType Directory -Force $d | Out-Null
  $m = $mods[$name]
  $txt = @"
# $name

$($m[0])

## Onde fica no Hawk (só para contexto, não edite o projeto do Hawk)
- Rust: $($m[1])
- Interface: $($m[2])

## Como trabalhar nesta pasta
- O pedido atual está em ``prompt-gemini.md`` (o Claude escreve). Leia ``../LEIA-ME.md`` com as regras gerais do Hawk.
- Entregue aqui dentro só os arquivos que o prompt pede, inteiros, na estrutura de pastas indicada.
- Ao terminar, escreva ``RETORNO.md`` nesta pasta e mostre o mesmo texto para o usuário copiar e mandar ao Claude.
"@
  $f = Join-Path $d 'LEIA-ME.md'
  if (-not (Test-Path $f)) { [IO.File]::WriteAllText($f, $txt, $enc) }
}
Copy-Item (Join-Path $PSScriptRoot '..\docs\fluxo-gemini\REGRAS-GEMINI.md') (Join-Path $root 'LEIA-ME.md') -Force
"$($mods.Count) módulos em $root"

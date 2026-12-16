<p align="center">
  <img src="site/assets/hawk-icone.png" width="110" alt="Logo do Hawk">
</p>

<h1 align="center">Hawk</h1>

<p align="center">
  Um notch no topo da tela do Windows e do Linux, com dois olhos que seguem o seu mouse.<br>
  Música, timers, bateria dos fones e o que as suas IAs estão fazendo, sem trocar de janela.
</p>

<p align="center">
  <a href="https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Setup.exe"><b>Baixar para Windows</b></a> ·
  <a href="https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Linux.deb"><b>Linux (.deb)</b></a> ·
  <a href="https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Linux.AppImage"><b>Linux (AppImage)</b></a> ·
  <a href="https://assistentehawk.com.br">Site</a>
</p>

<p align="center">
  <img src="site/assets/musica.png" width="720" alt="Tela de música do Hawk, com a capa, a onda da música, os controles e o volume">
</p>

O Hawk é **grátis**, não pede conta e já vem com todos os recursos e todos os olhos liberados.

## O que ele faz

| No dia a dia | Para quem trabalha com IA e código | Entre aparelhos |
| --- | --- | --- |
| Música do Spotify, do navegador e de outros players | Cards do Claude Code, do Codex e do Antigravity no notch | O mesmo teclado e mouse em dois PCs da rede |
| Temporizador, notas, A Fazer e lembrete de água | Permitir, negar e responder sem abrir o terminal | Copiar e arrastar arquivos entre os PCs |
| Captura de tela, coletor de cor e de texto (OCR) | Kit Desenvolvedor: CPF, CNPJ, placa, QR Code, comparador | Arquivos do celular Android pelo Wi-Fi |
| Bateria dos fones, do mouse e do teclado | Documentos para Markdown com o MarkItDown | |
| Avisos e respostas do WhatsApp | Conversão de imagem, vídeo, áudio e documento | |
| Sons ambientes e Modo gamer | | |

### As IAs no notch

O Hawk avisa quando a IA termina ou precisa da sua permissão.

<img src="site/assets/pacotes/ia-claude.gif" width="720" alt="Card do Claude Code no notch mostrando as fases da tarefa e um pedido de permissão">

### Um teclado e mouse para dois PCs

Encoste o mouse na borda da tela e ele passa para o outro computador.

<img src="site/assets/pacotes/teclado-mouse.gif" width="720" alt="O mouse passando de um desktop para um notebook">

### Arquivos do celular no PC

<img src="site/assets/pacotes/celular.gif" width="720" alt="Arquivos do celular Android abertos no computador pelo Wi-Fi">

Veja todos em [assistentehawk.com.br/recursos.html](https://assistentehawk.com.br/recursos.html) e os 12 estilos de olhos em [assistentehawk.com.br/#olhos](https://assistentehawk.com.br/#olhos).

## Instalar

**Windows 10 (1809 ou mais novo) e 11, 64 bits.** Baixe o [Hawk-Setup.exe](https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Setup.exe) e abra. O instalador não tem assinatura digital, então o Windows pode avisar: clique em **Mais informações** e depois em **Executar assim mesmo**.

**Linux, 64 bits** (Ubuntu 22.04 ou mais novo, Debian 12, Fedora 40, Linux Mint 21 e parecidos). Use o [.deb](https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Linux.deb) ou o [AppImage](https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Linux.AppImage). Se o notch não ficar por cima das janelas, o Hawk mostra como ajustar na primeira abertura.

Depois de instalado, **Ctrl+Alt+H** abre e fecha o painel. Os outros atalhos estão no botão de teclado, ao lado da engrenagem. O Hawk avisa quando sai uma versão nova.

## Privacidade

O Hawk não tem servidor próprio e não coleta dados de uso. Ajustes, notas e lembretes ficam no seu computador. Ele usa a internet para buscar atualizações no GitHub, para baixar os programas de conversão quando você precisa deles e nos recursos em que você liga a sua própria conta de outro serviço.

## Compilar

O Hawk é feito em [Tauri 2](https://tauri.app): Rust em `src-tauri/` e telas em HTML, CSS e JavaScript puros em `ui/`, sem etapa de build para as telas.

Com [Node.js](https://nodejs.org) e [Rust](https://rustup.rs) instalados:

```bash
git clone https://github.com/Persith/hawk.git
cd hawk
npm install
npm run instalador
```

As ferramentas que cada sistema pede, o passo a passo do Linux e o guia completo de uso estão em [INSTALAR-EM-CASA.md](INSTALAR-EM-CASA.md).

Para mexer só nas telas, sirva a pasta `ui/` e abra `renderer/index.html` no navegador: o painel roda em modo de demonstração, com dados fictícios.

```bash
python -m http.server 5179 --directory ui
```

| Pasta | O que tem |
| --- | --- |
| `src-tauri/` | O app em Rust: janela do notch, atalhos, música, dispositivos, rede |
| `ui/` | As telas: painel, notas, captura, teclado e mouse, celular |
| `android/` | O app Hawk Arquivos, para o celular |
| `kit-olhos/` | Como criar um estilo de olhos novo |
| `site/` | O site [assistentehawk.com.br](https://assistentehawk.com.br) |
| `scripts/` | Compilar, instalar e publicar |

## Problemas e sugestões

Abra uma [issue](https://github.com/Persith/hawk/issues) dizendo a versão do Hawk, o sistema e o que aconteceu. Não coloque prints com conversas ou dados pessoais.

## Licença

[MIT](LICENSE): pode usar, copiar e modificar. A fonte Caveat usada nas notas tem a própria licença (OFL).

---

O Hawk não é afiliado à Anthropic, à OpenAI, ao Google, ao Spotify, ao WhatsApp nem à Microsoft. As marcas citadas pertencem aos seus donos.

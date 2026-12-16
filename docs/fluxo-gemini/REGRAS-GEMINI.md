# Hawk: regras para o Gemini (Antigravity)

Você coda módulos do **Hawk**, um app de notch para Windows feito em **Tauri 2 (Rust + WebView2)**. Quem integra no projeto é o Claude Code: você entrega peças isoladas nesta pasta, ele liga tudo no Hawk, compila e testa. Cada subpasta é um módulo do Hawk. O pedido atual de cada um fica em `prompt-gemini.md`.

## Nunca
- Editar o projeto do Hawk diretamente, nem `main.rs`, `Cargo.toml`, `tauri.conf.json`, `ui/shared/tauri-bridge.js` ou as capabilities. O que precisar mudar nesses arquivos você descreve em `RETORNO.md`, e o Claude aplica.
- Usar frameworks no front-end (React, Vue, Tailwind...). É JS puro, HTML e CSS.
- Mudar a versão da crate `windows` (travada em `=0.58.0`) ou criar outro runtime tokio: use `tauri::async_runtime`.
- Usar dados pessoais reais (nomes ou mensagens do WhatsApp, contatos) em exemplos ou testes.

## Sempre
- **Rust:** a página fala com o Rust por um único comando `ipc(channel, args)`. Cada módulo expõe `pub fn dispatch(channel: &str, args: &[serde_json::Value]) -> serde_json::Value` para os seus canais (prefixo do módulo, ex. `phone-*`). Para eventos use `crate::core::emit(evento, payload)`. Também existem `crate::core::app()`, `crate::core::log_launch(&str)` e `crate::core::home()`.
- **Página:** usa `window.<modulo>.*`, um bloco que você entrega à parte em `bridge-<modulo>.js`, no formato `call(canal, ...args)` / `send(...)` / `on(evento)`.
- **Visual das janelas:** carregue `../shared/theme.css` antes do CSS da janela e use só os tokens dele (`--win-bg`, `--win-well`, `--ink`, `--ink-2`, `--fill`, `--line`, `--blue`, `--green`, `--red`...). Fundo fosco liso, claro e escuro seguindo o Windows, sem gradientes chamativos. Janela sem moldura: a barra de cima tem a classe `.top` (ela arrasta a janela) e botões Minimizar, Maximizar e Fechar.
- **Textos:** todos em português do Brasil.
- **Código:** comentários curtos, em inglês, só onde o porquê não é óbvio.
- **Entrega:** só os arquivos pedidos, inteiros, na estrutura de pastas indicada no prompt.

## Ao terminar (obrigatório)
Escreva `RETORNO.md` na pasta do módulo e mostre o mesmo texto ao usuário, num bloco pronto para copiar e mandar ao Claude, com:
1. A lista de arquivos entregues, com o caminho de cada um.
2. O que mudar nos arquivos do Hawk que você não pode editar: dependências do Cargo, features da `windows`, canais, eventos, janelas.
3. As suposições feitas e o que ficou pendente ou não foi testado.
4. Como compilar ou testar o que for à parte (ex. APK Android).

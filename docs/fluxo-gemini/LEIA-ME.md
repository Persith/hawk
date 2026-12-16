# Fluxo Claude + Gemini (Antigravity)

Desde 20/11/2026 o Hawk é desenvolvido assim:
- o **Claude Code** é o gerente do projeto: analisa, decide como fazer, escreve os prompts, revisa, integra, compila, testa e envia ao GitHub;
- o **Gemini** (Antigravity) escreve o código bruto, numa pasta fora do projeto.

## O ciclo
1. O usuário pede algo ao Claude.
2. O Claude analisa o Hawk e grava `<pasta do Gemini>\Hawk\<módulo>\prompt-gemini.md`, um prompt completo e autossuficiente: o que codar, em qual linguagem, os arquivos exatos a devolver, o contrato com o Hawk (canais `ipc`, eventos, `window.<modulo>`), o visual (`theme.css`) e a estrutura de pastas. Ele sempre termina pedindo o `RETORNO.md` (regras gerais em `REGRAS-GEMINI.md`, copiado como `LEIA-ME.md` na raiz da pasta Hawk).
3. Na resposta ao usuário, o Claude dá um **mini prompt** num bloco de código, pronto para copiar e colar no Gemini. O usuário não precisa abrir o `.md`. O mini prompt diz:
   - o caminho completo do `prompt-gemini.md`, para o Gemini ler e seguir;
   - a pasta onde trabalhar.

   Exemplo:
   ```
   Leia e siga o prompt em "C:\...\Módulos pro Claude Implementar\Hawk\<módulo>\prompt-gemini.md".
   Trabalhe somente na pasta desse arquivo e, ao terminar, escreva o RETORNO.md e me mostre o texto para copiar.
   ```
4. O Gemini entrega os arquivos na pasta do módulo e escreve o `RETORNO.md`, que o usuário cola de volta ao Claude.
5. O Claude revisa o código (com foco no que encosta no Hawk), copia para o projeto e faz as ligações: `main.rs`, `Cargo.toml`, `tauri-bridge.js`, capabilities, menu.
6. Depois compila, instala, testa e faz `git push`.

Regras do ciclo:
- **Exceção:** ajustes pequenos (texto, cor, correção de poucas linhas) o Claude faz direto, sem prompt, e avisa o usuário.
- **Exemplos de ciclos completos:** `docs/gerenciador-android-antigravity.md` e `docs/kit-desenvolvedor-gemini.md`.
- **O Gemini nunca edita o projeto do Hawk.** As ligações são sempre do Claude.

## Configurar num PC novo (o Claude faz isto sozinho, pedindo as permissões)
Ao abrir o projeto num PC onde este fluxo ainda não foi configurado, o Claude:

1. **Pergunta onde fica a pasta do Gemini** neste PC. Se o OneDrive sincronizar `Documentos`, pode ser o mesmo caminho nos dois PCs.
2. **Pede acesso a essa pasta** (no app, a ferramenta de pedir diretório; no terminal, `/add-dir <pasta>`). Para não pedir em toda sessão, sugere ao usuário deixá-la fixa em `additionalDirectories` no `.claude/settings.local.json` do projeto; essa pasta não vai ao Git.
3. **Cria ou completa a estrutura de módulos** (não sobrescreve nada que já exista):
   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fluxo-gemini.ps1 -root "<pasta do Gemini>\Hawk"
   ```
4. **Salva na memória do Claude deste PC** que o fluxo está ativo, com o caminho da pasta, para valer nas próximas sessões.
5. **Confirma ao usuário,** em português, que está pronto.

## Módulo novo
Quando surgir um módulo novo no Hawk, o Claude:
- acrescenta uma linha ao `$mods` em `scripts/fluxo-gemini.ps1`;
- roda o script de novo, que cria só a pasta nova.

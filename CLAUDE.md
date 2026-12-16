## Hawk

Notch para Windows em Tauri (Rust + WebView2). Como instalar, compilar e as regras do projeto (privacidade do WhatsApp nos testes, Git com o nome Persith, `git pull` antes e `git push` depois): veja `INSTALAR-EM-CASA.md`, seção "Notas para o Claude".

**Lembrete do scan de dongles:** ao atualizar ou instalar o Hawk num PC (principalmente o do serviço, com o fone Havit, o teclado Redragon e o mouse Attack Shark), se `scripts\scan-dongles-resultado.txt` não existir, lembre o usuário de rodar `scripts\scan-dongles.cmd` (só leitura) e mandar o resultado pelo `git push`. Com o arquivo no repositório, adicione ao `src-tauri/src/dongles.rs` os aparelhos que responderam bateria. Fale com o usuário sempre em português.

**Visual das janelas:** toda janela do Hawk (as que já existem e as novas) usa o fundo padrão de `ui/shared/theme.css`: fosco liso (`#18181b` escuro / `#f4f4f5` claro), seguindo o modo claro/escuro do Windows. Carregue `../shared/theme.css` antes do CSS da janela e monte as cores só com os tokens dele (`--win-bg`, `--ink`, `--fill`, `--line`...), nunca com gradientes chamativos nem `rgba(255,255,255,…)` fixos. O painel do notch (`ui/renderer`) e as notas de papel têm visual próprio e ficam de fora.

**Fluxo com o Gemini (Antigravity):** desde 20/11/2026 o Claude é o gerente do projeto. Ele pensa e escreve os prompts em `<pasta do Gemini>\Hawk\<módulo>\prompt-gemini.md`, o Gemini coda, e o Claude revisa, integra, testa e envia ao Git. Leia `docs/fluxo-gemini/LEIA-ME.md` antes de qualquer pedido de funcionalidade nova. Ao gravar um prompt, sempre entregue na resposta um mini prompt para copiar e colar no Gemini, com o caminho completo do `prompt-gemini.md`. Se o fluxo ainda não estiver configurado neste PC (sem memória dele e sem acesso à pasta do Gemini), faça a seção "Configurar num PC novo" logo no início da sessão, pedindo as permissões necessárias.

**Grátis e público:** o Hawk não tem conta, licença, pacotes nem compras, e o código é público. Nunca coloque no repositório chaves, tokens, caminhos com nome de usuário nem prints com dados pessoais (a pasta `prints/` fica só no PC).

## graphify

When graphify-out/graph.json exists, this project has a knowledge graph there with god nodes, community structure, and cross-file relationships.

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).

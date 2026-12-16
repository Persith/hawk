# Site do Hawk (landing page)

Página de apresentação do Hawk, com os downloads, os recursos, o catálogo de olhos e a página de uso e privacidade. É HTML, CSS e JS puros, sem framework e sem build.

**Publicado em 25/11/2026** em **https://assistentehawk.com.br/**, pelo GitHub Pages do repositório público `Persith/hawk-site` (branch `main`, pasta raiz). Esse repositório contém só esta pasta.

**Para republicar depois de mudar algo aqui** (na pasta do projeto, depois de commitar):

```
git clone https://github.com/Persith/hawk-site.git ../hawk-site
cd ../hawk-site
git rm -rq .
git -C "../<pasta do Hawk>" archive main:site | tar x
git add -A
git commit -m "o que mudou"
git push
```

Em 1 ou 2 minutos, o Pages atualiza sozinho. A rede do PC do serviço bloqueia `api.github.com` (o `gh` não funciona lá), mas o `git push` funciona.

## Arquivos
- `index.html`: a landing page, com visual inspirado no site do Discord (fundo azul-marinho com estrelas, títulos grandes, seções alternadas). Ela tem:
  - o topo com uma área de trabalho de mentira e um notch que troca sozinho de estado (olhos, Claude Code, música, cronômetro, água);
  - os blocos de recursos (Música, IAs, Cronômetro e água, Dispositivos) e a grade "E tem muito mais";
  - a seção Olhos, o catálogo com os 12 estilos (todos grátis);
  - o link do código no GitHub, Dúvidas, a chamada final e o rodapé.
- `baixar.html`: um cartão por sistema, com os links do último release.
- `recursos.html`: os recursos em detalhe, em três grupos (`#dev`, `#lan` e `#ia`), com GIFs animados (gerados por `marca/gifs/`: as cenas em HTML e o `gerar.js`; os das IAs usam o painel real pela demo, modo `?gif`) e a tabela que compara as IAs. O `pacotes.html`, o endereço antigo, só redireciona para ela.
- `entrar-hawk.html` e `google-login.js`: só para as versões até a 2.1.16, que ainda pedem login. Nenhuma página aponta para elas.
- `termos.html`: uso e privacidade (`#privacidade`).
- `style.css`: os estilos das páginas. As cores ficam em `:root` (`--bg`, `--blue`, `--eye`...).
- `olhos/`: os estilos de olhos copiados do app, para os cartões da seção Olhos ficarem iguais ao Hawk.
  - Os temas são `cyber`, `hal`, `led`, `eink`, `gato`, `dragao` e `equalizer`. O `temas.css` tem o CSS deles com `body[data-eyes=` trocado por `.app-eye[data-eyes=`.
  - O `runner.js` monta cada tema no seu cartão.
  - Coruja, Esbugalhados, Etéreo e Galáxia são desenhados no `style.css` (`.eyes.coruja`...). Ao mudar um tema no app, copie de novo.
- `assets/`:
  - o logo: `hawk-icone.svg/png` e `hawk-logo-branco.svg`;
  - `musica.png`: a tela de Música no modo demonstração do painel, com uma música fictícia;
  - `pacotes/`: os prints e GIFs dos recursos, com dados fictícios.

## Ver no PC
Na pasta `site`, rode:

```
python -m http.server 8765 --bind 127.0.0.1
```

Depois abra `http://127.0.0.1:8765`. Abrir o `index.html` com dois cliques também funciona.

## Regras
- **Prints sem dados pessoais:** nada de WhatsApp, conversas, nomes de contatos, projetos do Claude ou capas de álbum reais. As músicas, os PCs, o celular e os arquivos dos prints são fictícios (por exemplo "Golden Hour Drive", "PC do Escritório" e "Galaxy A54").
- **Olhos com personagens:** Goku, Vegeta e Banguela saíram do projeto por causa de direito autoral, e HAL 9000 aparece só como "Lente de câmera". Não cite esses nomes no site.
- **Textos** em português do Brasil, curtos e claros.
- **Download:** o botão aponta para `https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Setup.exe`, que é o instalador da última versão publicada.

## Cache
Ao mudar `style.css`, troque o `?v=` nos links das páginas HTML, senão quem já visitou continua vendo a versão antiga.

# Deskflow x Compartilhamento de Mouse do Hawk (26/11/2026)

Li o código e a documentação do Deskflow (versão de 18/11/2026) e o código do Hawk (`src-tauri/src/kvm/`) como estava antes da rodada 6.

> **O que foi feito (rodada 6, 26/11):** as 6 melhorias, com a mudança pedida pelo dono no item 3: em vez de descoberta, cada PC mostra o próprio IP e o outro conecta pelo botão "Conectar PC" (IP + nome), com "Só desta vez" ou "Salvar conexão". Os PCs não se conectam sozinhos ao abrir o Hawk; só reconectam depois de uma queda. Também entraram a opção "Cursor no outro PC".

## Resposta curta: o Deskflow não tem túnel

Não existe túnel, relay, UPnP nem nenhum truque para atravessar o firewall no código do Deskflow. O boato deve vir de dois lugares:
- A documentação do protocolo diz que dá para **inverter quem recebe a conexão** (o PC com o teclado pode ser quem liga para o outro) e que isso ajuda "em redes com firewall restritivo". É só escolher qual dos dois PCs precisa aceitar conexões.
- Antes de existir criptografia nessas ferramentas (Synergy antigo), muitos tutoriais ensinavam a passar a conexão por um túnel SSH feito à mão. O programa nunca fez isso sozinho.

## 1. Como o Deskflow faz

| Ponto | Como funciona |
|---|---|
| **Achar o outro PC** | Não procura sozinho. A pessoa digita o IP ou o nome do PC "servidor". O cliente aceita mais de um endereço e alterna entre eles. A janela mostra os IPs do próprio PC (sem os adaptadores virtuais, como VPN e máquinas virtuais) para a pessoa copiar. |
| **Portas** | Uma só: TCP 24800 (dá para mudar). Não usa UDP. |
| **Criptografia** | TLS (OpenSSL) com certificado próprio de cada PC. Na primeira conexão aparece a "impressão digital" do outro PC para conferir, e ela fica guardada como confiável. |
| **Quem liga para quem** | Sempre o cliente liga para o servidor. Só o servidor precisa aceitar conexão de fora. Normalmente o servidor é o PC com teclado e mouse, mas dá para inverter. |
| **Firewall do Windows** | O instalador (MSI), que já roda como administrador, cria uma exceção para o programa `deskflow-core.exe` (todas as portas, qualquer rede). Não mexe no firewall depois de instalado. |
| **Queda e reconexão** | O servidor manda um "estou vivo" a cada 3 s, e a conexão só é dada como morta depois de 3 faltas (9 s). O cliente tenta de novo **a cada 1 segundo, para sempre**. Há uma opção que espaça as tentativas depois de 5 minutos (5 s, 10 s, 30 s, 60 s...). A janela também confere a cada 3 s se o IP do PC mudou. |

Resumo: o que evita problemas no Deskflow é ser simples e teimoso. É uma porta só, a regra do firewall vai junto na instalação e o cliente nunca desiste de reconectar.

## 2. Como o Hawk faz hoje

- **Descoberta automática:** cada PC avisa "estou aqui" por UDP 53340 a cada 2 s, para a rede toda. Um PC some da lista depois de 6 s sem aviso.
- **Conexão:** TCP numa das portas 53341 a 53345. Quem clica em "Conectar" é quem liga. A criptografia é própria, com chave combinada no pareamento, e é tão segura quanto o TLS do Deskflow. Aqui não precisa mudar nada.
- **Firewall:** ao ligar o serviço, o Hawk pede permissão de administrador (UAC) e cria duas regras de entrada, presas ao `hawk.exe`, válidas em qualquer tipo de rede. Neste PC as duas regras existem, estão ativas e a rede está marcada como "Pública", o que funciona porque a regra vale para qualquer rede.
- **Queda:** um "estou vivo" a cada 1 s. Com 3 s de silêncio a conexão cai.

### Onde falha ou pode falhar

1. **Não reconecta sozinho.** Se a conexão cai (Wi-Fi oscilou, o outro PC dormiu ou reiniciou), o Hawk volta para "parado" e fica assim até alguém clicar em "Conectar" de novo. Esta é a maior diferença para o Deskflow.
2. **Só um sentido.** Quem clica é sempre quem liga. Se o outro PC bloqueia conexões de entrada (antivírus com firewall próprio, rede de empresa, regra de bloqueio), a conexão falha, mesmo que ao contrário funcionasse. Não existe um plano B.
3. **A verificação do firewall pode mentir.** O Hawk só confere se existe uma regra com o nome da regra UDP. Ele não vê:
   - **Regras de bloqueio:** quando alguém clica em "Cancelar" no aviso do Windows Defender, o Windows cria uma regra que bloqueia o `hawk.exe`, e o bloqueio sempre vence a permissão;
   - uma regra desativada ou a regra TCP apagada;
   - um `hawk.exe` em outro lugar, como uma versão de teste compilada, que não é coberto pela regra.

   Nesses casos a janela diz que está tudo certo e mesmo assim não conecta.
4. **Depende de broadcast para parear.** O pareamento só funciona com um PC que apareceu na descoberta, e não há como digitar um IP. Em Wi-Fi de visitante, roteador com "isolamento de clientes", alguns sistemas mesh ou dupla NAT (o caso já visto com o celular), os avisos UDP não chegam, e não há o que fazer.
5. **Pode cair à toa.** 3 s de silêncio é pouco para Wi-Fi, e o Deskflow espera 9 s. O "estou vivo" também sai pela mesma fila que os quadros de tela e os arquivos grandes, então numa rede lenta ele pode atrasar e derrubar uma conexão que estava boa.
6. **Conectar pode travar uns segundos.** O Hawk tenta até 6 endereços, um depois do outro, com 1,2 s cada (até ~7 s), em vez de tentar todos ao mesmo tempo.

## 3. Melhorias sugeridas (da que mais ajuda para a que menos)

| # | Melhoria | O que muda para quem usa | Esforço | Risco |
|---|---|---|---|---|
| 1 | **Conexão automática pelos dois lados** | PCs pareados se conectam sozinhos quando os dois estão ligados e voltam sozinhos depois de uma queda (tentando a cada 1 a 2 s, e com menos frequência depois de alguns minutos). Os **dois** PCs tentam ligar um para o outro, e uma regra de desempate (o menor `pcId`) deixa só uma conexão. Isso faz automaticamente o "inverter a direção" do Deskflow: se um lado bloqueia a entrada, o outro consegue. | Médio | Médio: precisa de cuidado para não abrir duas conexões ao mesmo tempo nem derrubar uma sessão boa. Precisa de um botão "Desconectar" que pause a reconexão. |
| 2 | **Diagnóstico de firewall de verdade** | Conferir as duas regras: se estão ativas e se o caminho é o do `hawk.exe` atual. Detectar regras de **bloqueio** do `hawk.exe` e mostrar uma mensagem clara ("O Windows está bloqueando o Hawk..."), com o passo a passo. Recriar só as regras do próprio Hawk quando o caminho mudar. | Baixo | Baixo. Apagar a regra de bloqueio deve ficar com o dono, em vez de o Hawk fazer sozinho, para respeitar a regra de não mexer na segurança do Windows. |
| 3 | **Conectar e parear por IP digitado** | Um campo "Adicionar pelo IP" e o IP deste PC mostrado na janela, como no Deskflow (sem os adaptadores virtuais). Resolve as redes que bloqueiam a descoberta. | Médio | Baixo: o pareamento continua pedindo o código e a aceitação dos dois lados. |
| 4 | **Tolerar quedas curtas** | Esperar ~9 s em vez de 3 s, mandar o "estou vivo" na frente da fila e ligar o keepalive do próprio TCP. Menos quedas falsas no Wi-Fi. | Baixo | Baixo/médio: uma queda real demora mais para ser percebida, então o cursor precisa voltar para o PC local assim que a conexão falhar de verdade. |
| 5 | **Aviso direto para PCs conhecidos** | Além do broadcast, mandar o "estou aqui" direto para o último IP de cada PC pareado. Ajuda onde o broadcast é bloqueado e o envio direto funciona. | Baixo | Baixo |
| 6 | **Conectar mais rápido** | Tentar todos os endereços ao mesmo tempo e não travar a janela enquanto isso. | Baixo | Baixo |

**O que não vale a pena:** túnel, servidor de relay ou abrir portas no roteador (UPnP). Isso só serve para conexão pela internet, foge da proposta de rede local e aumenta o risco de segurança. O Deskflow também não faz nada disso.

Quando o dono aprovar, as melhorias escolhidas viram um `prompt-gemini.md` (pasta sugerida: `Códigos Gemini pro Hawk\Hawk\Compartilhamento de Mouse\`). As melhorias 1 e 4 mexem no mesmo arquivo (`link.rs`) e funcionam bem juntas num prompt só.

# Checklist de paridade Flutter → Rust

**Atualizado em 05/12/2026.** A [auditoria 2](auditoria-paridade/auditoria-2.md) traz a matriz, as referências aos dois códigos e as lacunas priorizadas no worktree `w-audit2`. Este checklist incorpora também as mudanças verificadas no código integrado. Os relatórios de 23/11 na mesma pasta registram o estado anterior.

`[x]` indica que o fluxo descrito foi encontrado no código. `[~]` indica que já existe um fluxo com diferença ou validação específica pendente. `[ ]` indica um caminho Flutter ainda ausente no Rust, ou uma etapa de aceite em aberto.

## Implementação identificada

- [x] **Shell e terminal local.** Workspaces, panes, splits, abas, menus de contexto, restauração, migração de layout Flutter, PTY, teclado e mouse VT, bracketed paste e links URL/arquivo. Ver W01–W17 e T01–T08 na [matriz](auditoria-paridade/auditoria-2.md#2-matriz).
- [x] **Configurações.** Áreas GSH Desktop e Claude, Recursos, Aparência, Terminal, Linguagem, Commits com IA, Atalhos, Notificações e Hosts remotos. Os ajustes de tema, saída do shell, foco da conversa, frequência de atualização, fontes, sons e cadastro de hosts já têm UI. Ver S01–S40.
- [x] **Árvore, busca e editor.** Menu de contexto/CRUD, Ctrl+P, busca de conteúdo, busca no arquivo Ctrl+F, números de linha, régua, rodapé, diagnósticos e formatação LSP ou por comando.
- [x] **Viewers e Galeria.** Markdown, raster/SVG, áudio, código/texto, kanban, notebook, galeria, aplicação de layout `.ckp`, `.http` e `.dbq`. CSV/JSON comuns seguem o fluxo de texto. PDF aparece como anexo de chat.
- [x] **Tasks.** Descoberta, painel, execução, saída, perfis, teclas e ações de iniciar/reiniciar/parar. A UI e a CLI têm pontos de entrada.
- [x] **HTTP workbench.** Consulta e execução de requests, variáveis e resposta, por tela e CLI.
- [x] **Banco.** SQLite, PostgreSQL, MySQL, MSSQL, Redis, Mongo, conexões por workspace e túneis de banco via SSH.
- [x] **Git local.** Status, stage/unstage, diff, histórico, branches, criação/fork de worktree e sugestão de mensagens de commit por harness.
- [x] **Chat e agentes.** Stream do Claude, seletor de modelo, histórico, anexos, slash menu, cartões de permissão/pergunta/plano, Harness, grafo e fazenda/escritório.
- [x] **Ilha de agentes.** Pílula, painel e caminho para overlay Linux, com mais recursos do que o relatório anterior indicava.
- [x] **Telemetria.** Wrapper de comando, ingestão, store, painel e verbos de consulta/triagem.
- [x] **CLI interna.** Entre os verbos reclassificados estão `send-key`, `list-workspaces`, `run-task`, `db`, `http` e `note`. Os aliases e subcomandos foram inventariados em C01–C24.
- [x] **Atualização Linux.** Consulta automática por frequência, verificação manual, card, dispensar e abrir link de download.
- [x] **Notificações e keep-awake Linux.** Caminho D-Bus, ações, sons configuráveis e inibidor com toggle no rail.

## Diferenças e validações abertas

- [~] **Terminal e navegação.** Links por texto existem. Falta OSC 8 explícito. Conferir foco e prioridade de atalhos por pane e precisão da UI de rail, diálogos e abas.
- [~] **LSP e motor do editor.** `crates/editor/src/lsp` e `crates/app/src/lsp_runtime.rs` integram o cliente JSON-RPC, servidores por linguagem e raiz, diagnósticos e formatação via LSP ou comando com `%FILE%` em arquivo temporário. Validar o uso diário com servidores reais. Ir para definição, tokens semânticos e sessão Neovim embutida estão pendentes. A opção de Neovim já existe nas configurações.
- [~] **Viewers.** `.panel` tem código, prévia estática e captura PNG da aba visível por CLI. Falta HTML/JS vivo com `gsh()`. Áudio tem player e vídeo usa abertura externa. A aba Obscura tem snapshot textual e prévia PNG. No notebook, conferir autosave, sincronização com o disco e navegação de wikilinks/backlinks (V15).
- [~] **Tasks.** O runner local usa pipes. Faltam os fluxos de watch/reload, progresso e preview da referência, além da paginação e dos parâmetros de perfil/restart na CLI.
- [~] **Git e worktrees.** Criação/fork e saída de processo existem. Integração/merge no pai, remoção e reconciliação de worktrees continuam pendentes.
- [~] **Hosts/SSH.** Cadastro e persistência do workspace, PTY remoto com reconexão e retomada por offset, árvore e edição de arquivos e operações básicas de Git já existem. Faltam seletor navegável no host, ações completas de arquivos e Git, worktrees, tasks, DB e status remoto de agentes. Corrigir a discrepância no socket padrão da CLI antes do teste com `sshd` real. Ver [workspaces remotos](remote-workspaces.md).
- [~] **Idioma.** EN, PT-BR, ES e Sistema são selecionáveis. A tradução Rust cobre principalmente Configurações.
- [~] **Time/LAN e notificações.** Aceite entre máquinas para agentes, porta e entrega. Aceite no desktop para exibição, som, supressão por foco e clique.
- [~] **Ilha e keep-awake.** Aceite observado no Linux para overlay, passthrough, drag, monitores e comportamento em bateria/tampa.
- [~] **Atualização.** O Rust tem o fluxo Linux de aviso. O workflow manual gera tarball e checksum. Self-update de macOS/Windows e publicação do manifesto seguem como lacunas separadas.
- [ ] **Perfis de terminal Windows e UI móvel.** CMD, PowerShell, WSL por aba e teclado adaptativo são capacidades condicionadas à plataforma no Flutter.
- [~] **CLI (`86e3ytwcb`).** Os verbos portados ainda precisam de confirmação no gate de build e com o app em execução.
- [ ] **Comparação executada entre os apps (`86e3ytwdg`).** Os testes Rust usam fixtures fixas de panes, abas e migração Flutter. Falta aplicar as mesmas entradas em Flutter e Rust e comparar as saídas, incluindo layout, terminal/chat e diferenças priorizadas.
- [~] **Agrupamento de workspaces (`1dfnhq1n9fc`).** O Flutter usa realms para agrupar os workspaces. Após a remoção dos canais por contexto, o Rust lista os workspaces sem esse agrupamento. Layouts antigos continuam carregando os workspaces e vínculos de sessão mesmo quando contêm campos de canais.

## Adições Rust

- [x] **GSH Link.** Pareamento, dispositivos autorizados, revogação e conexão por CLI em `crates/link`. A validação entre duas máquinas continua em aberto.
- [x] **LocalSend, perfis Claude, novos controles da ilha, Obscura/CDP, notas no diff, PR/checks e verbos extras.** Ver a [lista de adições da auditoria](auditoria-paridade/auditoria-2.md#4-adições-do-rust).
- [x] **Automações agendadas (`1dfnhq1n9f2`, Linux).** Dias e horário local, execução manual, Claude/Codex/agy/Pi, histórico de resultado e log e notificação de fim ou falha. Rotinas antigas continuam diárias. O GSH precisa ficar aberto.
- [~] **Varredura do Claude Desktop (`1dfnhq1n9fd`).** O scanner lê a configuração local, lista pacotes `.mcpb`/`.dxt` e mostra comandos e URLs de MCP antes da importação. Falta o inventário comparativo Claude Desktop/Code pedido pelo card.
- [~] **Modo tampa fechada/bolsa (`1dfnhq1n9g1`, Linux).** Durante a sessão temporizada, o NetworkManager monitora a conectividade e alterna entre o hotspot salvo e os Wi-Fi preferidos. A vigia encerra junto com a sessão, inclusive por temperatura ou bateria. Validar em um notebook com hotspot do celular e pelo app móvel.
- [~] **Times e bots em Markdown (`1dfnhq1n9fb`).** Importação local com revisão e exportação de time existem. Faltam fontes GitHub/pasta, exportação individual, atualização/versionamento, esquema estrito completo e revisão separada das conexões antes da ativação.
- [~] **WhatsApp.** O código integrado inclui daemon, CLI, MCP e aprovação de envio na ilha. Falta o teste físico de ponta a ponta. Ver [WhatsApp local](whatsapp.md).
- [~] **App móvel e controle remoto.** O Rust inclui protocolo e serviço desktop. O aceite com o cliente móvel segue pendente. Ver [protocolo móvel](mobile-protocol.md).
- [ ] **Catálogo OAuth.** O card ainda precisa de escopo e validação próprios.

## Condição para descontinuação do Flutter

- [ ] Validar os fluxos Linux pendentes e confirmar que o Rust cobre o uso diário do time.
- [ ] Após o aceite e conforme a decisão do dono, arquivar `GSH Desktop` preservando o repositório.
- [ ] Após a confirmação, avisar quem usa o release atual. O aviso segue pendente.

O aceite inclui verificação visual no Linux, teste entre máquinas e confirmação de uso diário pelo time.

## Layouts e capturas pela CLI

`gsh orchestrate dev.ckp` carrega e valida o YAML antes de alterar o
workspace ativo. No modo padrão, fecha todas as abas desse workspace sem
confirmação, inclusive as que têm rótulo manual. A aba emissora, quando
encontrada, fica aberta para receber a resposta da CLI. Os splits vazios
são recolhidos. Só depois são criadas as abas e divisões declaradas no
arquivo. Cada `cwd` é relativo ao diretório do `.ckp`. Um diretório ausente
interrompe a aplicação no pane correspondente. Comandos são digitados com
Enter após 700 ms de inicialização do shell.

`--append` conserva as abas existentes e pula nomes já em uso, ignorando
diferenças de maiúsculas e minúsculas. O split é relativo à última aba
criada. Uma entrada pulada interrompe essa sequência, então a próxima
entra como aba normal. A saída indica os nomes em `created` e `skipped` e
a contagem `closed`. Use `--json` para receber os três campos em um objeto.

`gsh panel screenshot [<rótulo|id|arquivo.panel>] [--out <arquivo.png>]`
captura a área de conteúdo de uma aba `.panel` visível. O `title` do
painel funciona como rótulo e o ID `f:<caminho>` aparece em
`gsh list-tabs --json`. Sem alvo, a CLI usa o ID da aba emissora.
Sem `--out`, grava um PNG temporário. Em ambos os casos imprime o caminho.

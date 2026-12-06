# Checklist de paridade Flutter → Rust

**Atualizado em 05/12/2026 a partir do worktree `w-audit2`.** A matriz vigente, com estados, referências aos dois códigos e lacunas priorizadas, é a [auditoria 2](auditoria-paridade/auditoria-2.md). Os relatórios de 23/11 na mesma pasta registram o estado anterior.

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
- [~] **LSP e motor do editor.** Diagnóstico, formatação e opção de Neovim existem. Ir para definição, tokens semânticos e sessão Neovim embutida estão pendentes.
- [~] **Viewers.** `.panel` tem código e prévia estática. Falta HTML/JS vivo com `gsh()` e o handler de `panel screenshot`. Áudio tem player, vídeo usa abertura externa. A aba Obscura recebe snapshot textual sem o PNG da página.
- [~] **Tasks.** O runner local usa pipes. Faltam os fluxos de watch/reload, progresso e preview da referência, além da paginação e dos parâmetros de perfil/restart na CLI.
- [~] **Git e worktrees.** Criação/fork e saída de processo existem. Integração/merge no pai, remoção e reconciliação de worktrees continuam pendentes.
- [~] **Hosts/SSH.** Aba, cadastro, shell remoto, persistência e reconexão já existem. Faltam picker navegável no host e operações remotas de arquivos, Git, worktrees, tasks e DB. Corrigir a discrepância no socket padrão da CLI antes do teste com `sshd` real.
- [~] **Idioma.** EN, PT-BR, ES e Sistema são selecionáveis. A tradução Rust cobre principalmente Configurações.
- [~] **Time/LAN e notificações.** Aceite entre máquinas para agentes, porta e entrega. Aceite no desktop para exibição, som, supressão por foco e clique.
- [~] **Ilha e keep-awake.** Aceite observado no Linux para overlay, passthrough, drag, monitores e comportamento em bateria/tampa.
- [~] **Atualização.** O Rust tem o fluxo Linux de aviso. O workflow manual gera tarball e checksum. Self-update de macOS/Windows e publicação do manifesto seguem como lacunas separadas.
- [ ] **Perfis de terminal Windows e UI móvel.** CMD, PowerShell, WSL por aba e teclado adaptativo são capacidades condicionadas à plataforma no Flutter.
- [ ] **Comparação executada entre os apps.** Aplicar as mesmas entradas em Flutter e Rust, incluindo fixtures de layout, fluxos de terminal/chat e diferenças priorizadas.

## Adições Rust

- [x] **GSH Link.** Pareamento, dispositivos autorizados, revogação e conexão por CLI em `crates/link`. A validação entre duas máquinas continua em aberto.
- [x] **LocalSend, rotinas agendadas, perfis Claude, scanner de extensões, times em Markdown e canais com contexto.** Implementações identificadas. Os critérios específicos de cada card exigem avaliação própria.
- [x] **Modo tampa fechada/bolsa, novos controles da ilha, Obscura/CDP, notas no diff, PR/checks e verbos extras.** Ver a [lista completa de adições](auditoria-paridade/auditoria-2.md#4-adições-do-rust).
- [ ] **WhatsApp.** Implementação não localizada no código comparado. A menção em handoff não comprova disponibilidade.

## Condição para descontinuação do Flutter

- [ ] Exercitar os fluxos Linux pendentes e confirmar cobertura do uso diário.
- [ ] Após o aceite, arquivar o repositório Flutter de acordo com a decisão do dono.
- [ ] Avisar quem usa o release atual após a confirmação.

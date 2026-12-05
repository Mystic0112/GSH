# Workspaces remotos

O GSH Rust persiste workspaces SSH junto do layout da janela: nome, nome do host,
alvo SSH, socket do `gsh-server` e caminho absoluto da pasta no host. Ao criar,
abre uma sessão PTY pelo protocolo existente `pty.open`, usando essa pasta como
diretório inicial. O rail identifica a entrada com o selo SSH.

O cadastro atual exige que o usuário informe o socket e o caminho remoto. O
`gsh-server` do Rust ainda não oferece RPC de navegação de arquivos, então o
diálogo não consegue reproduzir o seletor de pastas remoto do Flutter.

Árvore de arquivos remota e indicadores/ações Git remotos ficam pendentes até o
servidor expor operações compatíveis. Não foi criado protocolo RPC novo.

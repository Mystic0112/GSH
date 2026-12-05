# Workspaces remotos

O GSH Rust persiste workspaces SSH junto do layout da janela: nome, nome do host,
alvo SSH, socket do `gsh-server` e caminho absoluto da pasta no host. Ao criar,
abre uma sessão PTY pelo protocolo existente `pty.open`, usando essa pasta como
diretório inicial. O rail identifica a entrada com o selo SSH.

O cadastro atual exige que o usuário informe o socket e o caminho remoto.
O `gsh-server` Rust expõe RPC JSONL compatível com o envelope do Flutter
(`rpc` / `rpc.res`): `fs.list`, `fs.stat`, `fs.read`, `fs.write`, `fs.create`,
`fs.rename`, `fs.move`, `fs.delete` e `git.run`. `fs.read` e `fs.write` usam
base64 em `b64`; leitura e escrita são limitadas a 8 MiB. Listagens são
limitadas a 10.000 itens. Caminhos devem ser absolutos. `git.run` recebe
`repo` e `args[]`; retorna `code`, `stdout` e `stderr`, com cada saída limitada
a 1 MiB. `proc.run` aceita `cmd`, `cwd` e `args[]`, sujeito aos mesmos limites
de argumentos e saída.

As operações são executadas pelo usuário do processo `gsh-server`, no host
remoto. `fs.delete` remove uma árvore de diretórios recursivamente após a
confirmação da UI. `fs.rename` e `fs.move` recusam destino existente e usam a
semântica `rename` da plataforma. A conexão SSH permanece protegida pelo
`known_hosts` e pelo túnel streamlocal.

A árvore remota carrega diretórios por RPC; arquivos de texto abrem e salvam no
host; criar, renomear, mover e apagar itens usam as operações de filesystem do
servidor. O painel Git lê o status remoto e encaminha stage, unstage e commit
por `git.run`. O link do terminal mantém a reconexão automática existente e
fornece o estado Conectado, Reconectando ou Offline na faixa do host.

O visualizador remoto atualmente abre arquivos UTF-8 no editor de texto. Ações
de cópia, diff, histórico e troca de branch não foram ligadas ao provedor ainda.

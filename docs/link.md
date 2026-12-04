# GSH Link

`gsh link serve` mantém um endpoint iroh ativo para o socket local do
`gsh-server` e mostra um ticket temporário com QR. Em outro dispositivo, use
`gsh link connect <ticket>`; o comando imprime uma porta TCP em `127.0.0.1`
para o cliente GSH existente. `gsh link pair` emite outro ticket. Consulte e
revogue pares com `gsh link devices` e `gsh link revoke <node-id>`.

Neste checkout, `gsh-server` Rust só expõe o socket Unix no Linux. `gsh link serve`
usa esse caminho. O rendezvous TCP do servidor Windows mencionado na tarefa
ainda não existe neste crate, então não há suporte a hospedar um link no Windows.

O ticket contém o Node ID do host, um segredo aleatório de uso único e validade
de dez minutos. Ao parear, o segredo é consumido e o Node ID do dispositivo
entra na lista local de autorizados. Guarde o ticket como uma credencial até
parear; qualquer pessoa que o obtenha antes do uso pode tentar parear.

QUIC autentica os Node IDs e cifra o conteúdo ponta a ponta. Um relay n0 pode
ajudar na descoberta, no hole punching e encaminhar pacotes; ele observa os
endereços IP, os Node IDs envolvidos, horários, duração e volume aproximado do
tráfego, mas não o conteúdo do terminal. Dispositivos autorizados podem abrir
sessões de terminal no host. Revogar impede novas conexões autenticadas; não
encerra uma sessão que já esteja em andamento.

A chave privada persistida fica em `~/.gsh/link/identity.key` com modo `0600`
em Unix, dentro de diretório `0700`. Proteja a conta e faça backup seguro dessa
chave: quem a copiar assume a identidade desse dispositivo/host. Em sistemas
sem ACL restrita por padrão, ajuste a ACL para limitar o acesso ao usuário do
GSH.

Se a rede bloquear QUIC ou os relays, use o plano B existente: Tailscale para
conectividade entre redes e SSH para encaminhar o socket do `gsh-server`.

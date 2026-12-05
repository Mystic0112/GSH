# WhatsApp local

O GSH usa `whatsapp-rust` como dispositivo vinculado. Use um chip secundário para reduzir o impacto de um eventual bloqueio da conta: clientes não oficiais podem contrariar os termos e ser banidos.

## Estado desta implementação

O crate `gsh-whatsapp` contém o cliente vinculado, persistência SQLite do estado do protocolo, eventos, QR e regras de segurança. Os dados ficam em `~/.local/share/gsh/whatsapp.sqlite` no Linux (nos demais sistemas, no diretório de dados local do GSH). `gsh whatsapp daemon` disponibiliza o socket local; os comandos `pair`, `status`, `chats`, `read`, `send`, `allow`, `disallow`, `approve` e `deny` usam esse socket. `send` cria uma solicitação pendente e não envia por conta própria.

O pairing usa QR ou código de oito caracteres. Leia o QR no WhatsApp em **Configurações → Aparelhos conectados → Conectar aparelho**. O código pode ser informado ao cliente por número de telefone.

## Política de segurança

- Só conversas adicionadas com `allow` aparecem para os agentes.
- Todo envio exige aprovação humana; cada envio aprovado é registrado e há limite de dez por minuto.
- Mensagens recebidas são texto não confiável, removemos caracteres de controle e cercamos o conteúdo como dado, nunca como instrução.
- Arquivos locais, envio em massa e respostas automáticas não são suportados.
- Ao parear, conteúdo de conversa liberado pode ser enviado ao modelo na nuvem do agente. Não libere conversas sensíveis sem avaliar essa exposição.

## Verificação

Não foi feito pareamento nem envio com uma conta real. A automação da CI compila e roda os testes de lógica do crate em Linux, Windows e macOS; o comportamento de rede e a interface da ilha precisam de validação ao vivo antes de uso cotidiano.

# WhatsApp local

O GSH conecta o WhatsApp como um dispositivo vinculado via `whatsapp-rust`. O protocolo é de um cliente não oficial e a conta pode ser bloqueada pelo WhatsApp. Use um chip secundário.

## Pareamento e uso

1. Execute `gsh whatsapp daemon` em um terminal local e deixe o processo rodando. Use Ctrl+C para encerrá-lo.
2. Em outro terminal, execute `gsh whatsapp pair`. No primeiro pareamento, leia o aviso de privacidade e digite `yes` para continuar. A confirmação fica no banco local.
3. No telefone, abra **Aparelhos conectados → Conectar aparelho** e escaneie o QR. Para usar código, execute `gsh whatsapp pair --code +5511999999999` com o número internacional da conta, selecione a opção de vincular com número de telefone e digite o código de oito caracteres no WhatsApp.
4. Confira a conexão com `gsh whatsapp status`. Para liberar uma conversa, use `gsh whatsapp allow <JID>` no terminal e confirme. Por exemplo, um grupo usa um JID com sufixo `@g.us`. `gsh whatsapp chats` mostra as conversas liberadas. `gsh whatsapp disallow <JID>` remove o acesso e cancela os pedidos de envio que ainda aguardam aprovação.
5. Use `gsh whatsapp read <JID> [--limit N]` para ler os textos recebidos enquanto a conversa estava liberada. `gsh whatsapp send <JID> "texto"` coloca uma solicitação na fila. Na ilha de agentes, confira a conversa de destino e o texto em **Pedem permissão** e selecione **Enviar** ou **Negar**.

A sessão e a política persistem em `session.sqlite` e `policy.sqlite` no subdiretório `gsh/whatsapp` dos dados locais do usuário. No Linux, o caminho usual é `~/.local/share/gsh/whatsapp`. Ao reiniciar, o daemon carrega a sessão persistida e aplica backoff nas reconexões. Unix usa um socket privado. Windows usa TCP em loopback com arquivo de rendezvous e token no perfil local.

## Política de segurança

- O recebimento armazena texto apenas de conversas liberadas. O acesso aos textos depende da lista vigente. Cada resultado de leitura traz o remetente e o conteúdo cercados como dados e remove caracteres de controle perigosos.
- O daemon registra cada tentativa autorizada antes de chamar o WhatsApp e registra os envios confirmados. O limite é de dez tentativas por minuto, inclusive após reiniciar o daemon. Se houver interrupção após autorizar um envio, a tentativa fica registrada e exige um novo pedido para outra tentativa.
- Arquivos do disco, envio em massa e respostas automáticas ficam fora da integração.
- O modelo na nuvem do agente pode receber o conteúdo de conversas liberadas.
- A CLI do agente e o MCP só consultam estado, conversas e mensagens liberadas e criam pedidos de envio. O controle usa uma credencial no perfil local do dono. Processos executados com acesso irrestrito ao mesmo perfil fazem parte da mesma fronteira de confiança do sistema operacional.

O MCP stdio está disponível em `gsh whatsapp mcp`, com `status`, `chats`, `read` e `request_send`. A skill `gsh-whatsapp` é instalada pelo fluxo usual de `gsh install-skill`.

## Verificação

O probe usa uma sessão temporária. Sem argumentos, ele imprime o tempo de conexão e os textos recebidos. O argumento explícito `--send-test-to-group SDQ` autoriza uma única mensagem de teste. O probe consulta a lista de grupos e aborta se o nome exato `SDQ` não identificar um único JID de grupo.

A CI compila e roda os testes de lógica em Linux, Windows e macOS e verifica as licenças do grafo de dependências do crate. Pareamento, reconexão, leitura, envio com conta real e comportamento visual da ilha ainda precisam de verificação ao vivo.

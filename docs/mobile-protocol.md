# Protocolo móvel do GSH

O protocolo é JSON-lines versionado e fica no crate `gsh-mobile`. Cada linha é
um objeto UTF-8 terminado por `\n`; o campo `version` é obrigatório e a versão
atual é `1`. O protocolo não depende do transporte: um adaptador pode carregá-lo
por iroh, LAN autenticada ou outro canal de bytes. Linhas acima de 2 MiB são
rejeitadas. Imagens são bytes em array JSON; um transporte binário pode carregar
os mesmos bytes sem alterar os campos restantes.

## Envelope

```json
{"version":1,"direction":"event","message":{"kind":"snapshot","body":{"workspaces":[]}}}
```

`direction` vale `event` (PC para celular) ou `command` (celular para PC).
Versões desconhecidas encerram a sessão com erro de protocolo. Os dados são
tipados em `protocol.rs`; campos opcionais continuam presentes como `null`.

## Eventos PC → celular

| `kind` | `body` |
| --- | --- |
| `snapshot` | `workspaces`: id/nome e agentes com `working`, `needs_you` ou `stopped` |
| `permission` | pedido de permissão, input integral da ferramenta, descrição, regra “sempre” e opções |
| `question` | pergunta, detalhes e opções apresentadas pelo agente |
| `plan` | plano, detalhes e opções de decisão |
| `turn_finished` | id do agente e resultado do turno |
| `agent_message` | id do agente, papel e texto da mensagem |
| `browser_frame` | agente, sequência, MIME, bytes e dimensões do quadro |
| `request_cleared` | `request_id` deixa de estar pendente |
| `pong` | devolve o `nonce` do ping |

Exemplo de pedido de permissão:

```json
{"version":1,"direction":"event","message":{"kind":"permission","body":{"request":{"request_id":"r42","agent_id":"t3","tool":"Bash","input":{"command":"cargo test"},"description":"Executar os testes","always_rule":"Bash(cargo test*)","options":["approve","deny","always_allow"]}}}}
```

Os resumos e opções devem refletir a solicitação original do harness. O cliente
não deve inferir que uma opção está disponível quando ela não aparece na lista.

## Comandos celular → PC

| `kind` | Campos principais | Efeito esperado |
| --- | --- | --- |
| `permission_decision` | `request_id`, `decision`: `approve`, `deny`, `always_allow` | mesmo broker de permissões usado pela ilha |
| `answer_question` | `request_id`, `answer` | resposta estruturada ao pedido ativo |
| `plan_decision` | `request_id`, `decision`: `approve` ou `adjust` com texto | aprova ou devolve o ajuste ao agente |
| `chat_message` | `agent_id`, `text` | envia ao chat indicado |
| `terminal_input` | `agent_id`, `text`, `enter` | envia texto ao terminal do agente |
| `subscribe_frames` | `agent_id`, `max_fps` (1–30), `quality` (1–100) | inicia/atualiza a assinatura de quadros |
| `unsubscribe_frames` | `agent_id` | cancela a assinatura |
| `ping` | `nonce` | verificação de vida; resposta de transporte ecoa o nonce |

Exemplo de aprovação:

```json
{"version":1,"direction":"command","message":{"kind":"permission_decision","body":{"request_id":"r42","decision":"always_allow"}}}
```

Comandos são limitados a 64 KiB de texto. FPS e qualidade fora da faixa são
rejeitados. A conexão deve ser autorizada antes de aceitar qualquer comando.

## Pareamento e autorização

O pareamento reaproveita os tickets QR de uso único de `gsh link pair` e a lista
de dispositivos de `~/.gsh/link/devices.json`. O adaptador de transporte deve
derivar o ID do dispositivo de uma identidade autenticada do transporte (por
exemplo, o node ID remoto iroh), verificar esse ID com `LinkStore::is_authorized`
e só então chamar `MobileHub::connect_paired`. Um nome/ID enviado sem prova
criptográfica pelo cliente não autentica a conexão.

Fluxo previsto:

1. No PC, `gsh link pair` gera ticket e QR temporários.
2. O app móvel lê o QR e autentica-se no endpoint publicado pelo PC.
3. O PC consome o segredo de pareamento uma vez e grava o node ID como
   dispositivo autorizado.
4. Conexões futuras provam a identidade do node ID; `gsh link revoke <id>` corta
   o acesso.
5. Depois da autenticação, ambos trocam linhas do protocolo versão 1.

O QR atual é exibido no terminal. Expor um endpoint de pareamento móvel dedicado
e mostrar o QR dentro do app desktop requer a integração do adaptador iroh com a
janela principal.

## Ritmo e backpressure

O browser usa `Page.startScreencast`, JPEG, `everyNthFrame` baseado em uma fonte
nominal de 60 Hz, qualidade limitada a 1–100 e `Page.screencastFrameAck` para
cada quadro. A assinatura móvel limita FPS a 30. O `MobileHub` mantém uma fila
por cliente (32 eventos por padrão); quando cheia descarta o evento mais antigo
para preservar estado e quadros recentes sem bloquear o app. Consumidores lentos
podem pedir um novo snapshot após reconectar.

## Push fora da rede

Decisão em aberto: ntfy, UnifiedPush ou FCM. Nenhum provedor é implementado aqui.
Push deve levar apenas um aviso mínimo e identificador opaco; decisões e conteúdo
do agente continuam no canal autenticado.

## Estado de implementação

O crate fornece protocolo, codificação limitada, fila com backpressure,
replay do último snapshot e pedidos pendentes, e validação contra o registro
`gsh-link` após autenticação do transporte. O `gsh-app` publica snapshots e
pedidos do chat e roteia aprovações, respostas, ajustes de plano e mensagens
para os handlers existentes. Adaptadores autenticados de transporte podem usar
`MobileHub::serve_stream`. A fonte CDP está disponível no crate browser; um
adaptador do pane deve encaminhar quadros para `Event::BrowserFrame`.

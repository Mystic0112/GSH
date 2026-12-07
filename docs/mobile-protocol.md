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

Comandos são limitados a 64 KiB de texto e 128 bytes por identificador.
FPS e qualidade fora da faixa são rejeitados. A conexão deve ser autorizada antes de aceitar qualquer comando.

## Listener e CLI

`gsh mobile serve` usa o mesmo IPC local dos demais comandos do GSH. Ele
habilita o listener do app e imprime um novo ticket com QR no terminal.
`gsh mobile status` devolve JSON com `enabled`, `status` (`stopped`, `starting`,
`running`, `stopping` ou `failed`) e, enquanto ativo, `node_id`.

O listener começa desabilitado. O app lê a configuração no boot e observa
alterações em `~/.gsh/config.toml`. Para interromper o listener e encerrar as
conexões e capturas em andamento, altere a configuração para:

```toml
[mobile]
enabled = false
```

## Pareamento e autorização

O listener usa iroh com ALPN `gsh/mobile/1`. Ele tem uma identidade persistente
própria e compartilha com `gsh link` o formato dos tickets, o QR e o registro
`~/.gsh/link/devices.json`. Apenas uma instância do app pode hospedar essa
identidade por vez.

1. No PC, rode `gsh mobile serve`. O QR contém o ticket codificado em Base64 URL
   sem padding. O JSON do ticket tem `node_id`, `secret`, `expires_at` (Unix
   em segundos) e, quando disponíveis, `addresses` (endereços IP com porta).
2. No celular, conecte ao `node_id` via iroh com a identidade persistente do
   dispositivo. Use os endereços do ticket para conexão direta na LAN. O
   endpoint também usa a descoberta e os relays do preset N0 do iroh. Se a LAN
   estiver sem acesso à descoberta e o IP ou a porta mudarem, um novo QR
   fornece os endereços atuais.
3. No primeiro pareamento, abra um stream bidirecional QUIC e envie
   `PAIR <secret> <nome-em-base64url-sem-padding>\n`. A resposta é `OK\n`,
   seguida pelo encerramento desse stream. O PC consome o ticket, válido por
   dez minutos, e registra o node ID autenticado pelo iroh.
4. Na mesma conexão ou numa nova conexão de um dispositivo já autorizado,
   abra um stream bidirecional e envie `MOBILE\n`. Mantenha as duas direções
   abertas. O PC inicia os eventos com os dados já disponíveis no hub, e o
   celular pode enviar comandos JSON-lines nesse mesmo stream.
5. `gsh link devices` lista os dispositivos. `gsh link revoke <id>` revoga novas
   conexões imediatamente e fecha sessões já abertas na próxima verificação.
   O listener revalida o dispositivo antes de aceitar cada comando e revisa
   as autorizações de sessões ociosas uma vez por segundo.

A identidade vem da conexão criptográfica. O nome enviado no pareamento é
apenas um rótulo para a lista de dispositivos. Um ticket emitido para outra
identidade do host, como a de `gsh link serve`, é rejeitado pelo listener móvel.

## Captura e ritmo

`subscribe_frames` usa um agente presente no desktop. O browser procura uma
página existente com o nome exato do ID do agente (`--page <agent_id>`).
Sem uma página com esse nome, usa a página selecionada no painel Browser
quando o painel está aberto. O comando não cria páginas ou navega para URLs.

A captura usa uma sessão CDP separada e JPEG com `Page.startScreencast`.
`everyNthFrame` limita a fonte nominal de 60 Hz e cada quadro recebe
`Page.screencastFrameAck`. Se o CDP não oferece screencast, o browser consulta
`Page.captureScreenshot` no mesmo alvo. O limite de FPS também é aplicado
localmente e as dimensões correspondem à imagem codificada. Imagens acima de
500 KiB são descartadas para respeitar o limite JSON de 2 MiB.

Cada conexão pode assinar até quatro agentes. Uma assinatura nova para o
mesmo agente substitui a anterior. `unsubscribe_frames`, desconexão e
desativação do listener encerram a captura dessa conexão. O número de sequência
cresce durante a assinatura e reinicia numa nova assinatura.

O `MobileHub` mantém uma fila de até 32 eventos por conexão. Quadros pendentes
do mesmo agente são substituídos pelo mais recente. Quando a fila enche, o
evento mais antigo é descartado. Reconectar recebe o último snapshot e os
pedidos ainda pendentes que couberem na fila.

## Push fora da rede

Decisão em aberto: ntfy, UnifiedPush ou FCM. Nenhum provedor é implementado aqui.
Push deve levar apenas um aviso mínimo e identificador opaco; decisões e conteúdo
do agente continuam no canal autenticado.

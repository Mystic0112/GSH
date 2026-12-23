# Assistente de voz

Conversa por voz em português do Brasil. Por enquanto, só no Windows.

## Usar

1. Clique no robô na barra do topo, escolha um nome e clique em **Ligar microfone**. O microfone
   começa sempre desligado.
2. Diga "Ei" e o nome, ou clique em **Falar agora**.
3. Espere aparecer "Ouvindo você..." e peça:
   - "abre a calculadora": abre o que está no menu Iniciar; nome parecido ou programa de sistema
     pede um clique em **Permitir**;
   - "leia a tela": descreve a janela da frente;
   - "status dos agentes";
   - "pare";
   - qualquer pergunta, se a conversa livre estiver ligada.

A conversa livre exige a opção **Reconhecimento de fala online** do Windows. Sem ela, só funcionam
os comandos prontos.

## Privacidade e limites

| O quê | Para onde vai |
| --- | --- |
| Espera pelo nome | fica no PC |
| Fala depois do nome, na conversa livre | o áudio vai à Microsoft e o texto, ao Claude |
| "Leia a tela" | uma imagem da janela da frente vai ao Claude |

- O áudio não é gravado.
- O assistente não clica, não digita e não manda mensagens.
- A ação sai da frase da pessoa, por regra em código (`crates/assistant/src/intent.rs`). O modelo
  roda sem ferramentas e só devolve texto.
- A aprovação é por clique, nunca por voz: um vídeo perto do microfone não aprova nada. Sem
  resposta em 60 segundos, é negada.

## Detector "Hey Jarvis", opcional

O reconhecedor do Windows atende por qualquer nome. Para o nome "Jarvis", o detector do
openWakeWord pode ouvir junto. Baixe `melspectrogram.onnx`, `embedding_model.onnx` e
`hey_jarvis_v0.1.onnx` da release v0.5.1 do openWakeWord para `~/.gsh/assistant/models`.

Esses modelos são CC BY-NC-SA 4.0: não podem ir no pacote do GSH nem em uso comercial.

## Testar sem a interface

- `cargo run -p gsh-assistant --example wake_check -- <pasta dos modelos>`: frases sintéticas.
- `cargo run -p gsh-assistant --example phrase_check -- <nome> <segundos>`: reconhecedor do Windows.
- `cargo run -p gsh-assistant --example mic_check -- <pasta dos modelos>`: volume do microfone.

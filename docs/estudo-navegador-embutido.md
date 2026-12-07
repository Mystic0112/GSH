# Estudo: engine para a aba "Navegador embutido" (iced 0.14 / wgpu, Linux + Windows)

Data: 2026-12-07. Fontes web ao final; o que nao pude confirmar esta marcado como "(nao confirmado)".

## Estado atual (lido no repo)
- `crates/browser` fala CDP (`cdp.rs`: `Page.startScreencast`/`screencastFrameAck`) com um daemon (`daemon.rs`) que sobe o binario `obscura` (`obscura.rs`, `install.rs` baixa do GitHub h4ckf0r0day/obscura).
- A aba (`crates/app/src/browser_pane.rs`) so guarda um `image::Handle` de PNG (`FrameLoaded`) e tem botao "Atualizar": nao ha clique, tecla nem scroll.
- Obscura e um engine headless leve (V8 limitado, sem render real); nao serve como navegador "de verdade".
- Erro de hoje (`No such file or directory`): o binario nao esta no PATH nem em `~/.local/share/work.gorila.gshdesktop/obscura/0.2.7/`. A release existe no GitHub.

## Comparativo
| Criterio | Servo (`servo` 0.4.x) | CEF (cef-rs, CEF 151) | wry (WebView2/WebKitGTK) | Chrome/Chromium via CDP (evolucao) | Blitz |
|---|---|---|---|---|---|
| Sites modernos | Medio: melhorou, mas Google Maps/apps pesados com falhas; SpiderMonkey ainda trava em algumas paginas | Excelente (Chromium) | Bom (Edge/WebKit), mas WebKitGTK != WebView2 | Excelente (Chrome real) | Ruim: sem JS, pre-alpha |
| Interativo (mouse/teclado/scroll/IME) | Sim, via `iced_servo`; IME nao confirmado | Sim (OSR + eventos); IME exige trabalho | Nativo e perfeito (janela propria) | Mouse/teclado/scroll via `Input.dispatch*`; IME via `Input.insertText`/`imeSetComposition` | Parcial, sem JS |
| Embutir no iced | Textura (readback GPU->CPU->GPU por frame; 1 runtime por processo) | Textura OSR (buffer BGRA -> `image::Handle`/shader) | Janela filha: so X11; Wayland/COSMIC nao funciona (exemplo wgpu do wry da panic) | Textura (JPEG/PNG do screencast) em widget iced | Textura |
| Identico Linux/Windows | Sim em tese; build Windows pesado (VS+LLVM19+MozillaBuild) | Sim (mesmo Chromium) | NAO (dois engines) | Sim (mesmo Chrome) | Sim |
| Tamanho/distribuicao | +50-150 MB; compilar Servo e lento | +200-300 MB, subprocessos, download no build | ~0 (usa o do SO) | 0 no binario; Chrome for Testing ~150 MB baixado sob demanda (ou usa o Chrome instalado) | Pequeno |
| Licenca | MPL-2.0 | BSD (CEF) + Chromium BSD/LGPL mix | MIT/Apache | Chrome for Testing: termos Google (uso livre, nao redistribuir junto sem cuidado); Chromium BSD | MIT/Apache |
| Esforco | Medio (crate pronta `iced_servo` 0.1.0, abr/2026) | Alto (C++ subprocess no `main`, OSR, IME) | Alto e quebra em Wayland | BAIXO (CDP e screencast ja existem) | Baixo mas inutil |
| Agentes (CDP) | Sem CDP; Servo tem DevTools Firefox/WebDriver parcial: precisaria reescrever `gsh browser` | CDP nativo (`--remote-debugging-port`) | Nenhum fora do WebView2 | CDP nativo: `gsh browser` continua igual | Nao |

## RECOMENDACAO: Chrome/Chromium headless controlado por CDP (screencast + injecao de input), substituindo o Obscura
Justificativa:
1. E a unica opcao que e identica em Linux e Windows, renderiza qualquer site real e NAO depende de janela filha (que morre no Wayland/COSMIC).
2. Reaproveita ~90% do que existe: o `cdp.rs` ja faz screencast com ack e o daemon/CLI `gsh browser` (agentes) ja fala CDP. O usuario e o agente passam a compartilhar a MESMA pagina/aba.
3. Zero peso no binario do app; usa o Chrome/Edge instalado (Windows tem Edge, mesmo Chromium) e cai para Chrome for Testing baixado com SHA-256 (padrao do `install.rs`).
4. CEF daria o mesmo resultado com 200-300 MB e muito mais C++/build; Servo ainda tem lacunas de compatibilidade e nao tem CDP; wry e inviavel no Wayland. Reavaliar Servo em 2027 (`iced_servo`) como engine "leve" opcional.
Limite aceito: latencia de screencast (~15-30 fps, JPEG) e IME via CDP; suficiente para navegar. Se um dia precisar de 60 fps, trocar para CEF OSR mantendo o mesmo protocolo CDP.

## Plano em etapas (cada uma = 1 tarefa do codex)
0. DESTRAVAR HOJE (sem codigo): rodar `gsh browser install` (baixa obscura 0.2.7 com SHA-256) ou apontar `GSH_OBSCURA=/caminho/obscura`. Alternativa em 1 linha: `google-chrome` ja existe em /usr/bin (usado na etapa 1).
1. `crates/browser/src/chrome.rs`: `find_chrome()` (env `GSH_CHROME`, PATH: google-chrome/chromium/chrome/msedge, caminhos do Windows) e `start_chrome()`: `--headless=new --remote-debugging-port=0 --user-data-dir=<tmp/perfil gsh> --no-first-run --disable-gpu-sandbox-se-preciso`, le a porta de `DevToolsActivePort`. Mesmo struct `Obscura`-like (child + porta, kill no Drop). Daemon escolhe Chrome primeiro, Obscura como fallback. Teste: sobe, `goto https://example.com`, `text` contem "Example Domain".
2. Erro claro: mensagem traduzida/tipada quando nenhum engine existe, e `gsh browser install --chrome` que baixa Chrome for Testing (JSON `last-known-good-versions-with-downloads`, SHA-256/zip; Linux x64 e win64).
3. `crates/browser/src/input.rs`: `mouse(x,y,button,type)`, `wheel(dx,dy)`, `key(down/up,key,code,modifiers)`, `insert_text(text)` -> `Input.dispatchMouseEvent/MouseWheel/KeyEvent`, `Input.insertText`; `resize(w,h)` -> `Emulation.setDeviceMetricsOverride`. Expor no daemon como verbos novos (agentes ganham `click-xy`, `scroll`, `key`).
4. Aba iced: trocar `image::Handle` estatico por stream: thread usa `stream_frames` (JPEG, `everyNthFrame`), mensagem `Frame(Handle)` via `Subscription`/`Task::stream`; ack so depois de decodificar (descarta frames velhos).
5. Widget interativo: `canvas`/`mouse_area` sobre a imagem; converter posicao iced -> pixel CSS da pagina (escala DPI), enviar clique, move, wheel, teclado (foco na aba) e `Event::InputMethod` -> `insert_text`. Cursor do mouse conforme `Input` hover (opcional).
6. Barra: voltar/avancar (`Page.getNavigationHistory`/`navigateToHistoryEntry`), recarregar, URL com `validate_url`, titulo e loading via `Page.frameNavigated`/`Page.loadEventFired`; abas = `Target.createTarget/activateTarget/closeTarget` espelhadas no modelo de panes.
7. Agentes + usuario na mesma aba: `gsh browser` passa a operar o target ativo da aba; indicador "agente controlando". Aceite manual: abrir https://coachkit.com.br, rolar, clicar, digitar em formulario, 2 abas, voltar/avancar, em Linux (Wayland e X11) e Windows.
8. Empacotamento: nao embarcar o Chrome; documentar requisito/instalacao; CI roda teste do passo 1 com Chrome for Testing. macOS: so adicionar o caminho `/Applications/Google Chrome.app/...` em `find_chrome()`.

## Fontes
- Servo 0.1.0 no crates.io: https://servo.org/blog/2026/04/13/servo-0.1.0-release/ ; June in Servo (0.4.0): https://servo.org/blog/2026/07/31/june-in-servo/
- iced_servo 0.1.0 (readback CPU, 1 runtime/processo): https://docs.rs/crate/iced_servo/latest
- iced_webview_v2 (Blitz pre-alpha sem JS, Servo 50-150 MB, CEF 200-300 MB): https://docs.rs/crate/iced_webview_v2/latest/source/README.md
- cef-rs (Linux/macOS/Windows; cef 151.8.1 em 2026-09; OSR nao confirmado na doc do repo): https://github.com/tauri-apps/cef-rs , https://docs.rs/crate/cef/latest
- iced_wry / wry child webview (Linux so X11; exemplo wgpu nao suporta Wayland): https://docs.rs/iced_wry , https://docs.rs/crate/wry/latest/source/examples/wgpu.rs
- Blitz: https://github.com/DioxusLabs/blitz

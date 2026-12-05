# Redesign visual "Liquid Glass" do GSH: análise e arquitetura

Status: proposta para aprovação do dono. Nenhum código de `crates/` foi alterado.
Card de origem: ClickUp 1dfnhq1nfh3. Base analisada: `integ/final`, 25a9a4b (iced 0.14.0, iced_wgpu 0.14.0, wgpu 27.0.1, winit 0.30.13, cosmic-text 0.15.0).
Data: 2026-12-05. Autoria: `BULMA`.

Convenção: "verificado" = li no código do repo ou do registro do cargo; "estimativa" = cálculo meu, não medido; "a validar" = depende de teste em hardware/SO real.

---

## 0. Resumo e recomendação

1. **Visual é preferência do dono.** A prova de conceito (POC) cobre só rail + barra do topo, atrás de uma flag, sem tocar nas outras telas. Antes/depois sai de captura headless (tiny-skia) que o repo já sabe fazer.
2. **O iced não tem backdrop-filter, e o iced_wgpu 0.14 não deixa um shader ler o framebuffer.** O swapchain é criado só com `RENDER_ATTACHMENT` (`iced_wgpu-0.14.0/src/window/compositor.rs:329`) e `Primitive::render` recebe um `TextureView`, não a `Texture` (`primitive.rs`). Blur real do que está atrás exige fork/patch do iced_wgpu. Não recomendo começar por aí.
3. **Arquitetura recomendada: vidro em camadas com fallback automático.**
   - **T0 Sólido**: o visual de hoje. É o padrão e o que vale em "reduzir transparência", alto contraste e renderer por software.
   - **T1 Vidro leve**: só container styles (preenchimento translúcido, gradiente de brilho, borda de luz, sombra) sobre um fundo ambiente conhecido. Roda em wgpu e em tiny-skia. É o que a POC entrega.
   - **T2 Vidro completo**: um widget `shader` (wgpu) desenhado por cima do T1 que adiciona lente/refração, aberração cromática na borda e brilho especular, amostrando o fundo ambiente pré-borrado. Se o renderer não for wgpu, o shader some e o T1 continua lá.
   - **T3 Blur real do conteúdo** (fork do iced_wgpu): experimental, só depois de T2 aprovado.
4. **O vidro é um "material", separado da paleta.** Os 10 temas embutidos e os temas importados continuam funcionando; "Liquid" entra como tema novo (paleta nova + material vidro). Nada vira padrão sem aprovação.
5. **Fonte**: Inter (SIL OFL 1.1, licença conferida dentro do arquivo `.ttf` que está em `~/.fonts`). SF Pro não pode ser embutida.
6. **Antes do visual novo, uma Fase 0 de refatoração mecânica** (sem mudar nenhum pixel) porque hoje raios, sombras, bordas e fontes são consts soltas ou literais.

---

## 1. O que as referências ensinam

Clonadas em `/tmp/lg-ref/apple-hig-designer` e `/tmp/lg-ref/liquid-glass-react` (`--depth 1`). Licenças: ambas MIT (`LICENSE` de cada repo). Podemos copiar valores e técnica com atribuição; não vendoramos código JS.

### 1.1 apple-hig-designer

Arquivos lidos: `SKILL.md`, `resources/design-tokens.css`, `REFERENCE.md` (índice), `resources/ui-patterns.md` (busca por glass/sidebar/toolbar).

**Inconsistências do próprio repo (tratar como referência, não como lei):**

| Token | `design-tokens.css` | `SKILL.md` |
|---|---|---|
| radius sm/md/lg/xl/2xl | 4 / 8 / 12 / 16 / 20 (3xl 24) | 8 / 12 / 16 / 20 / 24 |
| duração instant/fast/normal/slow | 50 / 150 / 200 / 300 ms | 100 / 200 / 300 / 500 ms |

Adotamos a escala do `SKILL.md` para raios (é a que o texto chama de "concêntrica") e a de duração do `design-tokens.css` (mais completa).

**Tokens que usamos como referência:**

- Grade 8pt: 4, 8, 12, 16, 20, 24, 32, 40, 48 (o CSS tem também 2, 6, 10, 14, que não vamos usar).
- Raio concêntrico: `raio interno + padding = raio externo` (8 + 8 = 16). Botão e pílula = cápsula (`9999`).
- Tipografia iOS: caption2 11, caption1 12, footnote 13, subhead 15, body 17, title3 20, title2 22, title1 28; pesos 400/500/600/700; line-height 1.2 a 1.5; tracking -0.02em em títulos. Regra: família "Display" a partir de 20pt, "Text" abaixo.
- Cores sistema (claro / escuro): azul `#007AFF` / `#0A84FF`, verde `#34C759` / `#30D158`, vermelho `#FF3B30` / `#FF453A`, laranja `#FF9500` / `#FF9F0A`; cinzas `gray` a `gray6`; `label` (primário, secundário 60%, terciário 30%, quaternário 18%); `fill` 20/16/12/8%; `separator` 29% (claro) e 60% (escuro).
- Sombras (6 níveis `xs` a `2xl`), no escuro mais opacas (0.3 a 0.5). Anel de foco: `0 0 0 4px rgba(0,122,255,.30)`.
- Easing: default `cubic-bezier(.25,.1,.25,1)`, in `(.42,0,1,1)`, out `(0,0,.58,1)`, in-out `(.42,0,.58,1)`, spring `(.175,.885,.32,1.275)`, bounce `(.68,-.55,.265,1.55)`.
- Vidro (`.glass`): claro `rgba(255,255,255,.7)`, escuro `rgba(28,28,30,.7)`; `backdrop-filter: blur(20px) saturate(180%)`; borda 1px branca a 30% (claro) ou 10% (escuro).
- Acessibilidade: AA (4.5:1 texto normal, 3:1 grande), `prefers-reduced-motion` zera durações, `prefers-contrast: high` sobe os labels. Alvo de toque 44pt (iOS); em desktop vale como alvo mínimo de ponteiro WCAG 2.2 (24px).
- **Regra do próprio SKILL.md que adotamos**: "vidro só quando pedido, sólido por padrão, sempre com fallback sem vidro". É exatamente o nosso T0/T1/T2.

### 1.2 liquid-glass-react (rdev)

Arquivos lidos: `src/index.tsx` (613 linhas), `src/shader-utils.ts`. Como o efeito é feito:

1. **Camada de "backdrop torto"**: um `<span>` com `backdrop-filter: blur(4 + blurAmount*32 px) saturate(140%)` (default `blurAmount = 0.0625`, ou seja ~6px; com `overLight`, 12 + ...) e `filter: url(#svg)`.
2. **Filtro SVG** (`GlassFilter`): `feImage` carrega o mapa de deslocamento; `feDisplacementMap` aplicado **três vezes** (R, G, B) com escalas ligeiramente diferentes (`scale`, `scale*(1 - ab*0.05)`, `scale*(1 - ab*0.1)`, `ab` = aberração, default 2) e recombinadas com `feBlend screen` = aberração cromática; a aberração só vale na borda (máscara de borda a partir do próprio mapa); `feGaussianBlur` mínimo (`max(.1, .5 - ab*.1)`). Default `displacementScale = 70`.
3. **Mapa de deslocamento "shader"** (`shader-utils.ts`, adaptado de shuding/liquid-glass): SDF de retângulo arredondado; `deslocamento = smoothstep(0.8, 0, dist - 0.15)`; `uv' = (uv - .5) * smoothstep(0, 1, deslocamento) + .5`. Ou seja, uma **lente que comprime/amplia perto da borda** e deixa o centro intacto. O mapa é gerado em canvas 2D e normalizado (R = dx, G e B = dy).
4. **Brilho/borda especular**: duas `<span>` com borda de 1.5px feita por máscara `xor`, gradiente linear de ângulo `135 + mouseOffset.x * 1.2` graus com paradas em 0%, ~33% (alpha .12 a .32), ~66% (alpha .4 a .6) e 100% (0); uma em `mix-blend-mode: screen` (opacity .2), outra em `overlay`; `box-shadow` interno (`0 0 0 .5px rgba(255,255,255,.5) inset`, `0 1px 3px rgba(255,255,255,.25) inset`).
5. **Sombra**: `0 12px 40px rgba(0,0,0,.25)`; `overLight`: `0 16px 70px` e camadas pretas `overlay`/20% para dar contraste.
6. **Hover/press**: 3 camadas `radial-gradient(circle at 50% 0%, branco .5/1 -> 0)` em `overlay`, opacidade .4 a .8; press = `scale(.96)`; transições 0.2s ease-out.
7. **Elasticidade ao mouse**: zona de ativação 200px a partir da borda; translação = `(mouse - centro) * elasticity * 0.1 * fade`; escala X/Y esticando até +30% do fator na direção do mouse e comprimindo 15% no eixo oposto, com piso 0.8; `elasticity = 0.15`.
8. **Limitação declarada no README** (linha 27): Safari e Firefox mostram só parcialmente (sem deslocamento). O efeito depende de `backdrop-filter` + `filter: url()` combinados, comportamento de Chromium.

**Tradução para iced/wgpu** (cada técnica CSS vira algo que existe no nosso stack):

| Técnica na referência | Equivalente no GSH |
|---|---|
| `backdrop-filter: blur+saturate` | Fundo ambiente pré-borrado (textura) + preenchimento translúcido (T1); blur real só no T3 |
| Mapa de deslocamento + `feDisplacementMap` | WGSL: SDF do retângulo arredondado calculado no fragment shader (sem mapa), lente `uv'` idêntica à de `shader-utils.ts` (T2) |
| Aberração cromática R/G/B | 3 amostras da textura ambiente com escalas diferentes, só na faixa de borda (T2) |
| Borda de luz em gradiente com máscara xor | T1: `canvas` com stroke e gradiente linear (o canvas do iced 0.14 só tem gradiente linear), ou 2 quads; T2: calculado no shader a partir do gradiente do SDF |
| Camadas `overlay`/`screen` | Não há blend modes no iced: compensar com alphas em branco/preto calibrados nos tokens |
| `radial-gradient` de hover | Não há gradiente radial em `Background` (só `Linear`, até 8 paradas). T1 usa linear vertical; T2 faz radial no shader |
| Elasticidade (scale/translate no mouse) | `Renderer::with_transformation` existe em `iced_core` (`renderer.rs:39`), mas hit-test não acompanha. Limitar a ±2,5% (valor que a ilha já usa) e só em T2 |
| `box-shadow` | `iced::Shadow` (verificado: o quad shader mistura a sombra com `(1 - cobertura)`, então a sombra não aparece por dentro do vidro translúcido; `quad/solid.wgsl:96-100`) |

---

## 2. Estado atual do GSH

Medições em `crates/app/src/*.rs` + subpastas: 151 arquivos `.rs`, ~95,7 mil linhas (`main.rs` 18,7 mil; `theme.rs` 2.028; `island.rs` 5.288; `chat_pane.rs` 2.659; `topbar.rs` 1.497; `rail.rs` 763).

### 2.1 Onde mora cada coisa

| Aspecto | Onde | Estado |
|---|---|---|
| Cores de UI | `theme.rs`: `GshPalette` (25 campos: `bg, panel, panel2, panel3, border, border2, text..text4, accent, accent_soft, accent_text, online, ok, error, warn, edited, edited_bg, git_*, scrim, shadow`), `DARK` e `LIGHT` const; `theme::palette()` lê a paleta ativa (RwLock + `Option<GshPalette>`) | **Bem centralizado.** 939 chamadas a `palette()`, ~1.243 acessos a campo, 1.901 referências a `theme::CONST`. Só 14 `Color::from_rgb*` fora do `theme.rs`, e são dados (cor de avatar, RGB do terminal, argb da fazenda), não design |
| Alpha sobre token | `Color { a: 0.14, ..palette.accent }`, `.scale_alpha(0.35)` | Ad hoc: 12 `..palette.x`, 23 `scale_alpha`, ~15 `Color { a: lit }` (valores 0.12, 0.14, 0.25, 0.35, 0.45 sem nome) |
| Temas | `builtin_theme_palettes.json` (10 temas: gsh, classic, classic.2, violet, violet.2, midnight, rose, sun, flexoki, pantera; chaves = as 25 da paleta, claro e escuro); importados do Claude Code via `settings/claude/themes` (`selected_theme_json`); aplicação em `settings/mod.rs:497` e `:530` e `island_overlay.rs:436` por `theme::set_theme_palette(id, spec, variant)` | Funciona; tokens ausentes herdam o GSH (`set_palette_tokens`) |
| Config | `gsh_config::Config`: `theme_mode` (System/Light/Dark; **System segue o escuro**, não detecta o SO), `theme_id`, `interface_font`, `interface_size`, `code_font`, `island.reduced_motion` | Não há nenhum campo de material/transparência. Único "reduced motion" é o da ilha |
| Raios | ~36 consts `*_RADIUS` no `theme.rs` (3,5 a 14) + `RADIUS_BUTTON=5`, `RADIUS_CARD=7`, `RADIUS_BADGE=4`, `DIALOG_RADIUS=12` | 117 usos de const de raio (`RADIUS_BUTTON` 42x, `RADIUS_CARD` 9x), **mas ainda ~78 literais numéricos** (`radius: 6.0` 27x, `7.0` 9x, `5.0` 9x, `8.0` 7x, `4.0` 7x, `10.0` 5x...). Sem escala: 3, 3.5, 4, 5, 6, 7, 8, 9, 10, 12, 14, 24 |
| Sombras | 6 literais `Shadow {` (`app_menu.rs` 12px/4y, `pane_tab.rs` 12/4, `file_finder_palette.rs` 24/10, `channel_footer.rs`, `agent_island_panel.rs` x2, `agent_file_marks.rs`) + ilha animada (`ISLAND_*_SHADOW_*`) | Cor vem de `palette().shadow`, mas blur/offset são literais; sem escala de elevação |
| Bordas | `Border { color, width, radius }` literal em ~218 lugares; `width: 1.0` em ~111 | Sempre `border` ou `border2`; sem "borda de luz" |
| Estilos | 310 ocorrências de `container::Style`/`button::Style`/`text_input::Style`/...; 389 `.style(` | **Nenhuma biblioteca de componentes.** Cada tela reescreve o mesmo `button::Style` (hover = `panel3`, selecionado = `accent_soft`). Hairlines duplicadas em `rail.rs`, `panel_widgets.rs`, `main.rs`. Parcial: `panel_widgets.rs` (`ghost`, `hairline_h`, `frame`, `section_header`, `input_style`), `pane_chrome::tip_bubble`, `app_menu.rs` |
| Fontes | `theme.rs`: corpo Hanken Grotesk (`FONT_BODY` 202 usos, MEDIUM 25, SEMIBOLD 10), títulos Montserrat (`FONT_TITLE` 37, TAB 5, DISPLAY 4), mono JetBrains Mono (139), ícones Material Symbols Outlined (115). Todas `const Font` com nome `&'static str` | OFL + licenças embarcadas em `assets/fonts/`. **Por serem `const`, a família não troca por tema** (precisa virar `fn`, ver Fase 0a) |
| Tamanhos | 532 usos de `theme::SIZE_*`/`*_SIZE`; 233 literais `.size(N)` (`agent_island_panel.rs` 47, `db_redis_view.rs` 31, `tasks_panel.rs` 23, `db_mongo_view.rs` 20, `document_viewer_view.rs` 18, `http_request_view.rs` 13, `git_diff_view.rs` 11) | Escala com meios-pixels (9.5, 10.5, 11.5, 12.5, 13.5, 14.5), sem relação com a escala iOS |
| Espaçamento | 455 chamadas `padding(`; ~523 literais de padding/spacing | Sem grade 8pt (6, 7, 9, 10, 14...). **Não** converter em massa (ver Fase 0) |
| Movimento | `island.rs`: `ease_out_cubic`, `spring_overshoot`, `ShapeTween`, `ScalarTween`, `MicroInteraction`, `ContentChoreography`, `IslandMotion`; consts `SHAPE_ANIM_DURATION_MS=450`, `WIDTH_SPRING_OVERSHOOT=0.25`, `HEIGHT_SPRING_OVERSHOOT=0.20`, `PILL_CONTENT_FADE_MS=200`, `HOVER_ANIM_DURATION_MS=140`, `PRESS_ANIM_DURATION_MS=120`, `HOVER_SCALE_DELTA=+0.025`, `PRESS_SCALE_DELTA=-0.035`, `EXPANDED_CONTENT_DELAY_MS=100/FADE=250` | Motor existe **só dentro da ilha**. Rail, topbar, abas e menus mudam de hover **sem transição** (estilo instantâneo por `button::Status`) |
| Janela | `main.rs:15378`: `decorations: false`, **opaca**; `island_overlay.rs:448-463`: janela separada `transparent: true`, `AlwaysOnTop`, fundo `TRANSPARENT` | A ilha já prova transparência de janela no nosso stack (Windows e Linux; macOS "sujeito ao compositor", comentário do arquivo) |
| Renderer | `iced = 0.14` com features `advanced, canvas, tokio, svg, image, markdown` + default (`wgpu`, `tiny-skia`); `iced_test 0.14` | `iced::widget::shader` disponível (feature `wgpu` do `iced_widget`). Em tiny-skia o widget `shader` não desenha (`iced_renderer/fallback.rs:454` só loga "not supported") |

### 2.2 Arquivos mais problemáticos para o redesign

Ordenados por (literais de estilo + estilos inline). Todos são candidatos a "componente base" antes da tela ser repintada.

| Arquivo | `.style(` | Border{} | Literais `.size()` | Observação |
|---|---|---|---|---|
| `chat_view.rs` | 34 | 19 | - | 93 `palette()`; maior consumidor de cores |
| `agent_island_panel.rs` | 27 | 27 | 47 | 29 raios, 2 sombras literais; painel da ilha dentro da janela |
| `db_redis_view.rs` | 26 | 15 | 31 | 6 `Color{..}` com alpha literal |
| `db_mongo_view.rs` | 18 | 10 | 20 | idem |
| `telemetry_case_view.rs` | 16 | 16 | - | |
| `db_query_view.rs` | 16 | 10 | - | |
| `island.rs` | - | - | - | 33 raios, 18 `Color{}`; motor de movimento + render canvas |
| `rail.rs` | 13 | 9 | - | hairlines duplicadas; POC |
| `topbar.rs` | ~11 | - | - | POC; `Color{a: alpha}` na pílula da fazenda (`:846-853`) |
| `pane_tab.rs` | 12 | - | - | sombra literal, tab strip |

### 2.3 Como os temas configuráveis entram

- Pipeline atual: `Config.theme_id` + `theme_mode` -> `set_theme_palette` -> `ACTIVE_PALETTE` -> `palette()` em cada `view`.
- Qualquer coisa nova que dependa do tema deve seguir o mesmo caminho global (`ACTIVE_*`), não threading por argumento.
- **Proposta: separar "paleta" de "material".** `GshPalette` continua descrevendo cor. Um novo `Material` (`Solid | Frosted | Glass`) descreve como superfícies são pintadas, e deriva seus tokens da paleta ativa (tint = `panel` com alpha; borda de luz = branco/preto conforme `ThemeVariant`). Resultado: **todo tema existente e todo tema importado funciona em vidro sem editar JSON**, e o dono pode usar "Liquid" (paleta nova) ou "gsh" com vidro.
- Tokens de vidro específicos (opcionais) entram no JSON de tema como bloco novo `glass: { tintAlpha, ... }`; ausente = derivado (mesma regra "tokens ausentes herdam" que já existe).

---

## 3. Viabilidade técnica

### 3.1 O que existe de verdade (verificado no registro)

- `iced_wgpu::primitive::Primitive` (`prepare`, `draw`, `render`) e `Pipeline` (`new(device, queue, format)`, `trim`). O `render` recebe `encoder`, `target: &TextureView`, `clip_bounds` (`iced_wgpu-0.14.0/src/primitive.rs`).
- Ordem de desenho por camada (`lib.rs:~460-640`): **quads -> triangles (mesh/canvas) -> primitives (shader) -> imagens -> texto**. Ou seja, um `shader` fica **acima** dos quads da mesma camada e **abaixo** do texto dela. Para o texto do botão ficar nítido sobre o vidro, o conteúdo precisa estar na mesma camada (texto vem depois) ou em camada acima (`stack!`/overlay abre camada).
- Quad: `border`, `shadow` (offset + blur, SDF), fundo sólido ou `Gradient::Linear` com até 8 paradas (`iced_core/gradient.rs`: `stops: [Option<ColorStop>; 8]`). **Sem gradiente radial, sem blend mode, sem blur de backdrop.**
- Swapchain: `usage: RENDER_ATTACHMENT` (`compositor.rs:329`). Para amostrar/copiar o frame precisa de `COPY_SRC` (+ acesso à `Texture`, que a API de primitive não expõe).
- Capacidades do wgpu-hal 27 para a surface (`wgpu-hal-27.0.4`): **DX12** expõe `COLOR_TARGET | COPY_SRC | COPY_DST` (sem sampling), então copiar o frame para outra textura é possível, ler direto não; para `WndHandle` (o caso do iced) o único `composite_alpha` é `Opaque` (`dx12/adapter.rs:1006-1007`). **Vulkan** depende do driver (`caps.supported_usage_flags`, `supported_composite_alpha`). O iced prefere `PostMultiplied`/`PreMultiplied` quando a surface oferece (`compositor.rs:127-136`).
- `Renderer::screenshot` existe no wgpu (`lib.rs:183`), mas o fluxo de teste do repo usa tiny-skia (ver 5.1).
- `iced_core::Image` em 0.14 tem `filter_method`, `rotation`, `opacity`; **não tem `crop`**. Upscale com `FilterMethod::Linear` borra de graça.
- `iced::system::information()` expõe `graphics_backend` e adaptador (feature `sysinfo`, hoje não ligada).

### 3.2 Comparativo

Custos de GPU abaixo são **estimativas** (não medi). Hardware-alvo: Intel Iris Xe (TigerLake-LP GT2, esta máquina; iGPU Linux) e RTX 3050 (Windows).

| | (a) Vidro "falso" (container styles) | (b) Widget `shader` (pipeline wgpu próprio) | (c) Fundo ambiente conhecido em textura pré-borrada | (d) Impossível/limitado |
|---|---|---|---|---|
| O que é | `container::Style` com fill translúcido + `Gradient::Linear` de brilho + borda 1px de luz + `Shadow`; sheen como quad extra | Primitive que desenha o painel com SDF: lente, aberração cromática, rim especular, ruído, sobre uma textura de fundo | Gerar na CPU uma imagem pequena (ex. 256x160: blobs de cor + dithering), exibir com `Image` em `Cover` + `FilterMethod::Linear` atrás de tudo; o vidro (a) fica sobre ela | Ver 3.3 |
| Parece vidro? | Convincente **se houver algo colorido atrás** (por isso o (c)); sem refração | Sim: lente, borda cromática, brilho dirigido | É a base que faz (a) e (b) parecerem vidro: sem ela o vidro sobre `bg` chapado é só um cinza translúcido | |
| Custo GPU | ~+3 quads por painel (estimativa: desprezível, nenhum passe extra) | 1 draw por painel + 3 amostras de textura no fragment; estimativa <0,2 ms em Iris Xe a 1080p para rail + topbar + 1 menu | 1 draw de imagem de tela cheia + upload de ~160 KB por troca de tema/tamanho (estimativa) | |
| Risco | Baixo. Funciona em wgpu e tiny-skia (shadow, gradiente e borda existem nos dois: `iced_tiny_skia/engine.rs`) | Médio: WGSL + `Pipeline` próprio; em tiny-skia não desenha; sincronizar rect do painel com a textura; testes visuais só com wgpu | Baixo. Regenerar ao mudar paleta ou tamanho de janela (debounce) | |
| Testável headless | Sim (tiny-skia, fluxo atual) | Só com `ICED_TEST_BACKEND=wgpu` (há `lvp_icd.json` = lavapipe nesta máquina; a validar) | Sim | |
| Verdict | **Base de tudo (T1)** | **T2, upgrade opcional** | **Obrigatório para T1/T2** | |

**Opção extra (T3): blur real do conteúdo.** Para menus, diálogos e a barra sobre painéis rolando (terminal, chat), o fundo é conteúdo vivo e (c) não cobre. Requer fork de `iced_wgpu` via `[patch.crates-io]` com: (1) `COPY_SRC` no swapchain quando a surface permitir; (2) expor a `Texture` do frame ao `Primitive::render`; (3) no `render`, `copy_texture_to_texture` da região do painel para uma textura própria, blur dual-Kawase (1/2 -> 1/4 de resolução, 2 a 3 passes) e composição. Custo estimado: copiar a região (rail 252px x ~900px a 2x = ~3,6 MB) + passes em 1/4 de resolução, <1 ms em iGPU por painel (estimativa). Risco: manutenção do fork a cada bump do iced, comportamento por driver/`usages`. **Não entra no plano base.** Em menus/diálogos o T1 com alpha alto (0,78 a 0,85) é o substituto honesto.

### 3.3 O que é impossível ou limitado (d)

- **Blur do que está atrás da janela do SO** (desktop, outros apps): o app não tem acesso a esse conteúdo. Só o compositor pode. Opções:
  - **Windows 10/11**: acrylic/mica via crate `window_vibrancy` (não está no registro local, a validar versão e compatibilidade com `raw-window-handle 0.6`, que o app já usa). Mas com HWND o wgpu-hal DX12 só oferece `Opaque` (acima): a transparência precisa vir do backend Vulkan ou de estilos nativos de janela em camadas, como o overlay da ilha faz. **A validar em Windows real.** Acrylic tem histórico de lag ao arrastar/redimensionar em algumas builds (a validar).
  - **macOS**: `window_vibrancy::apply_vibrancy` (NSVisualEffectView). Não é alvo atual.
  - **Linux**: transparência da janela depende do compositor (Wayland/X11 com compositing) e do `alpha_mode` aceito pela surface; **não existe crate equivalente** que peça blur ao compositor de forma universal (KDE e o protocolo `ext-background-effect` do Wayland são caminhos separados, fora do escopo).
- **Janela principal com transparência real** hoje exigiria `transparent: true` + pintar regiões com alpha + `alpha_mode` aceito. Possível, mas **fora da POC**: eleva risco de artefato por plataforma e não é necessário para o look (o ambiente é desenhado por nós).
- **Refração do conteúdo vivo sem fork** (iced_wgpu): impossível pela API de `Primitive`.
- **Blend modes `screen`/`overlay`** e gradiente radial no `Background`: não existem; compensar com alphas ou no shader.
- **Features OpenType** (tabular figures, `cv`) em texto iced 0.14: não expostas. Números alinhados continuam em JetBrains Mono (como já é nos contadores da topbar).

### 3.4 Arquitetura recomendada (camadas com fallback)

```
Material (setting)      Renderer         Resultado
-------------------------------------------------------------------------
Solid                   qualquer         T0: como hoje (padrão)
Glass + reduzir transp. qualquer         T0 (a preferência de acessibilidade vence)
Glass, renderer sw      tiny-skia/llvmp. T1 (ou T0 se llvmpipe)
Glass, wgpu normal      wgpu             T1 + camada T2 (shader) por cima
Glass, experimental     wgpu + fork      T3 (feature de compilação `glass-live`)
```

Camadas de código (todas novas, em arquivos novos, sem inflar `theme.rs`):

| Arquivo (novo) | Responsabilidade |
|---|---|
| `crates/app/src/tokens.rs` | `Space`, `Radius`, `Elevation`, `Motion`, `TypeRole` (valores GSH atuais e Liquid) |
| `crates/app/src/material.rs` | `Material` global (como `ACTIVE_PALETTE`), `GlassTokens` derivados da paleta, `fn effective_tier()` |
| `crates/app/src/ambient.rs` | Gera `iced::widget::image::Handle` (RGBA pequeno com blobs + dithering) a partir da paleta; cache por (paleta, variante) |
| `crates/app/src/glass.rs` | Componentes: `glass_panel`, `glass_button`, `glass_field`, `segmented`, `sheet`, `menu_surface`, `tooltip_surface` (ver 4.3). Toda a decisão de tier fica **aqui**; telas só chamam o componente |
| `crates/app/src/glass_shader.rs` (Fase 2) | `Program`/`Primitive`/`Pipeline` do T2 + WGSL |
| `crates/app/src/motion.rs` | `ease_out_cubic`, `spring_overshoot`, `ScalarTween`, `bezier()` extraídos de `island.rs` (re-export, sem mudar comportamento) |

**Settings** (novos campos em `gsh_config::Config`, seguindo o padrão `named::or_default` + `toml_edit` de `settings/appearance.rs`):

| Chave TOML | Valores | Padrão | Observação |
|---|---|---|---|
| `appearance.material` | `solid`, `glass` | `solid` | Mudar para `glass` por padrão é decisão do dono (6.4) |
| `appearance.reduceTransparency` | `auto`, `on`, `off` | `auto` | `on` força T0. `auto` = futuro: lê o SO (Windows `UISettings`, GNOME `a11y`); enquanto isso `auto` = `off` |
| `appearance.reduceMotion` | `auto`, `on`, `off` | `auto` | Hoje só existe `island.reducedMotion`; o novo vale para o app todo e a flag da ilha continua valendo (OR) para não quebrar configs |
| `appearance.glassBlurQuality` | `low`, `normal` | `normal` | Só afeta T2/T3; `low` desliga aberração cromática e reduz amostras |

Auto-fallback por desempenho: se `iced::system::information().graphics_adapter` contiver `llvmpipe` ou `softpipe` (exige ligar a feature `sysinfo` do iced; a validar), forçar T0. Sem telemetria de frame: complexidade que não se paga.

---

## 4. Sistema de design

### 4.1 Tokens

Os números "GSH" são os de hoje (Fase 0 não muda pixel); os "Liquid" são a proposta.

**Cor (tema "Liquid")** — acento azul Apple, neutros derivados dos já existentes, para não desalinhar com terminal/syntax:

| Token | Escuro | Claro | Nota |
|---|---|---|---|
| `bg` (base do ambiente) | `#0B0D12` | `#E8ECF4` | piso de luminância do ambiente |
| `ambient_a/b/c` (blobs) | `#2A3550`, `#3A4A70`, `#1E3A5F` | `#9FB4E0`, `#B9C8EE`, `#A6D0E8` | teto de luminância no escuro / piso no claro (ver 4.4) |
| `glass_tint` | `#1E2122` | `#F8FAFA` | = `panel` do tema atual |
| `glass_alpha` (rail, topbar) | 0.72 | 0.72 | superfícies com texto |
| `glass_alpha` (menu, sheet) | 0.82 | 0.84 | sobre conteúdo vivo |
| `rim_light` (borda) | branco 18% (visível) -> 30% (alto contraste) | preto 28% | 1px |
| `sheen` (gradiente superior) | branco 10% -> 0 nos 40% superiores | branco 55% -> 0 | quad extra |
| `accent` | `#0A84FF` (texto/ícone: `#4DA3FF`) | `#007AFF` (texto: `#0062CC`) | **preenchimento com texto branco usa `#0071E3`/`#0066CC` (ver 4.4)** |
| `text` | `#F1F5F9` | `#1A1A1A` | já do tema atual |
| `text2` | `#A3ACAE` | `#3C4648` | claro escurecido (era `#4A5456`) |
| `text3` | `#A0AAAD` | `#566063` | **subidos** (ver 4.4); `text4` fica só decorativo |
| `ok/warn/error` | `#30D158 / #FF9F0A / #FF453A` | `#34C759 / #FF9500 / #FF3B30` | sistema Apple |
| `scrim` | `rgba(0,0,0,.40)` | `rgba(0,0,0,.30)` | sheet/diálogo |
| `focus_ring` | `0 0 0 3px rgba(10,132,255,.45)` | `0 0 0 3px rgba(0,122,255,.35)` | |

**Raios (escala concêntrica, base SKILL.md):** `xs 4` (badge, chip), `sm 8` (item de lista, campo), `md 12` (botão quadrado, tooltip), `lg 16` (painel, card), `xl 20` (menu, sheet), `2xl 24` (diálogo), `full 9999` (cápsula: botões da topbar, segmented, pílulas). Regra de código: `radius_inner = radius_outer - padding` (função `Radius::inner(outer, padding)`), com piso em `xs`.

**Sombras (elevação):**

| Nível | Uso | Escuro | Claro |
|---|---|---|---|
| `e1` | botão, chip | `0 1px 2px #0000004D` | `0 1px 2px #0000000A` |
| `e2` | painel, rail, topbar | `0 8px 24px #0000004D` | `0 8px 24px #00000026` |
| `e3` | menu, tooltip, popover | `0 12px 32px #00000066` | `0 12px 32px #0000002E` |
| `e4` | sheet, diálogo, ilha expandida | `0 20px 48px #00000080` | `0 20px 48px #00000038` |

(`iced::Shadow` não tem `spread`; os blur e offset acima são os do CSS reduzidos ~30% porque o SDF do iced degrada mais rápido que o gaussiano; **calibrar no olho na POC**.)

**Espaçamento:** `s1=4, s2=8, s3=12, s4=16, s5=20, s6=24, s8=32, s10=40, s12=48`. Altura mínima de controle: 28px (desktop, igual ao `TOPBAR_ICON_BUTTON_SIZE` atual) e alvo de ponteiro >= 24px (WCAG 2.2, SC 2.5.8).

**Tipografia (Inter + JetBrains Mono + Material Symbols):**

| Papel | Tamanho/peso | Hoje | Uso |
|---|---|---|---|
| `caption2` | 11 / 400 | `SIZE_SECTION_HEADER 11` | badges, cabeçalhos de seção |
| `caption` | 12 / 500 | `SIZE_LABEL 12`, `SIZE_TAB 12.5` | abas, tooltips, rótulos |
| `footnote` | 13 / 400 | `SIZE_TITLE 13`, `SIZE_RAIL_ITEM 13.5` | rail, árvore de arquivos |
| `subhead` | 14 / 500 | `SIZE_BODY 14.5`, `SIZE_TOPBAR_TITLE 14` | corpo, título da topbar |
| `body` | 15 / 400 | - | chat, formulários (opcional; hoje 14.5) |
| `title3` | 17 / 600 | - | título de diálogo (hoje 15) |
| `title2` | 22 / 600, tracking -0.02em | `SIZE_DISPLAY 22` | cabeçalho de página |
| `mono` | 13 / 400 | `SIZE_MONO 13` | JetBrains Mono, sem mudança |

Sem fração de pixel nos papéis novos (9.5/10.5/11.5/12.5/13.5/14.5 viram 11/12/13/14/15 na tela repintada, não na Fase 0).

**Movimento:** durações `instant 50, fast 100, base 150, medium 200, slow 300, shape 450` ms. Mapeamento com o que já existe: hover = 140 ms (`HOVER_ANIM_DURATION_MS`) ~ `base`; press = 120 ms ~ `fast`; escala de hover +2,5% e de press -3,5% (`HOVER_SCALE_DELTA`, `PRESS_SCALE_DELTA`) ~ HIG `scale(.97)` e liquid-glass-react `scale(.96)`; forma da ilha = mola 450 ms com overshoot .25/.20 (`spring_overshoot`); fade de conteúdo 200 ms; coreografia expandida 100 ms de atraso + 250 ms de fade. Curvas novas (função `bezier(x1,y1,x2,y2,t)` em `motion.rs`): `ease_out (0,0,.58,1)` para UI, `ease_default (.25,.1,.25,1)`, `ease_spring (.175,.885,.32,1.275)` só para entrada de sheet/menu (substituível por `spring_overshoot`). `reduce_motion` zera todas as durações (instant) e remove overshoot e elasticidade, igual ao que a ilha já faz no modo reduzido (`~0,12 s` sem overshoot).

Hover/press no rail, topbar e abas **passa a usar tween**, e isso exige tick de frame: iced só redesenha com evento; usar `window::frames()` **apenas enquanto houver tween ativo** (`MicroInteraction::is_animating()` já modela isso), como `TabAnimTick` faz hoje.

### 4.2 Fonte

| Opção | Licença | Veredito |
|---|---|---|
| SF Pro | Apple Font License: uso em mockups/apps Apple, **sem redistribuição ou embutir fora do ecossistema Apple** | **Não usar** |
| **Inter** (Rasmus Andersson) | **SIL OFL 1.1**. Conferido nos metadados do arquivo `Inter-VariableFont_slnt,wght.ttf` em `~/.fonts`: nameID 0 "Copyright 2020 The Inter Project Authors (https://github.com/rsms/inter)", nameID 13 "licensed under the SIL Open Font License, Version 1.1" | **Recomendada.** Neutra, x-height alta, a mais próxima de SF Pro entre as livres |
| Hanken Grotesk (já embarcada, OFL) | OFL 1.1 | Plano B sem custo de asset; menos "SF" |
| Geist, Figtree | OFL | Possíveis, sem vantagem sobre Inter |

Passos de empacotamento (a aprovar por ser asset novo; pelo `CLAUDE.md` do projeto, dependência/asset novo se registra):
1. Gerar 4 instâncias estáticas (400, 500, 600, 700) do Inter variável e subsetar com `/home/heliodev/projetos/GSH-wt/font_union.py` (mesmo método usado no Hanken: união dos codepoints). Tamanho estimado: ~70 a 110 KB cada (o Hanken subsetado tem 68 KB).
2. Pôr em `crates/app/assets/fonts/` com `OFL-Inter.txt` ao lado (como `OFL-HankenGrotesk.txt`) e conferir se o OFL do pacote declara "Reserved Font Name" (Inter 4 não declara; conferir ao baixar, pois subset/instanciar um RFN exigiria renomear).
3. Escolhi **instâncias estáticas** e não a variável porque o repo já guarda o `HankenGrotesk-VF.ttf` mas **embute só as estáticas**, e não validei como o cosmic-text 0.15 seleciona peso em fonte variável (a validar).
4. Incluir no `EMBEDDED_FONTS` (hoje `[&[u8]; 13]`).

macOS poderia usar a fonte do sistema sem embutir; fora de escopo (macOS não é alvo atual).

### 4.3 Componentes base

Todos em `glass.rs`, uma função cada, retornam `Element` ou style fn; **tela nenhuma decide tier**. Em T0 cada um devolve exatamente o estilo de hoje.

| Componente | Anatomia (T1) | Substitui hoje |
|---|---|---|
| `GlassPanel(level, radius)` | sombra `eN` + fill `glass_tint@alpha` + borda `rim_light` 1px + quad de sheen (gradiente linear vertical) | container do rail, topbar, painel de arquivos/git |
| `GlassButton(kind: Plain/Selected/Prominent/Danger)` | cápsula; hover = branco 6%; pressed = preto 8% + escala -3,5% (T2) ; selecionado = `accent_soft`; prominent = `accent` cheio com `on_color` | `icon_toggle_button*` (`topbar.rs:659,713`), `footer_icon_button*` e `new_workspace_button` (`rail.rs:520-600`), `ghost` (`panel_widgets.rs:6`) |
| `GlassField` | raio `sm`, fill `fill_tertiary` (cinza 12%), foco = `focus_ring` | `panel_widgets::input_style` (`:116`), campos de busca/DB/HTTP |
| `Segmented(options, selected)` | trilho cápsula `fill_tertiary`, "polegar" de vidro que **desliza** (tween 200 ms `ease_out`) | segmentos de Settings (`SETTINGS_SEGMENT_RADIUS`) e do tema (System/Light/Dark) |
| `SidebarItem(selected)` | raio concêntrico (`sm`, com padding 8 dentro de painel `lg`), seleção `accent_soft` | `workspace_row` (`rail.rs:329`), `file_tree` rows |
| `Toolbar` | `GlassPanel` de altura 46 com 3 zonas (leading, center, trailing) e hairline inferior especular | `topbar::view` |
| `Sheet` | `GlassPanel(e4, xl)` + scrim + grabber opcional | `pane_close_dialog`, `workspace_settings_dialog`, `remote_connect_dialog`, `db_dialog` |
| `MenuSurface` | `GlassPanel(e3, xl)` alpha .82/.84, itens `SidebarItem` | `app_menu.rs:150-175`, menus de aba e do modelo |
| `TooltipSurface` | `GlassPanel(e3, md)`, alpha .88, texto `caption` | `pane_chrome::tip_bubble` (`:336`) |

### 4.4 Contraste WCAG AA sobre vidro (calculado)

Fórmula: a mesma de `theme::contrast_ratio` (`theme.rs:426`). Cálculo meu em Python sobre composição `tint*alpha + fundo*(1-alpha)`.

**Linha de base já existente (sólido):** texto `text3` sobre `panel`: escuro 4,27:1 e claro 4,13:1 (**abaixo de 4,5**), `text4`: 2,2:1 / 2,0:1 (decorativo). Ou seja, o app atual já tem `text3` fora do AA; o redesign aproveita para corrigir.

**Vidro, tint a 0.72, texto sobre composição:**

| Fundo atrás | text | text2 | text3 atual | text3 proposto |
|---|---|---|---|---|
| escuro `#0B0D12` | 15,7 | 7,4 | 4,5 | 7,3 (`#A0AAAD`) |
| escuro `#2A3550` | 13,8 | 6,5 | 4,0 | 6,4 |
| escuro teto `#3A4A70` | 12,7 | 6,0 | 3,7 | 5,9 |
| claro `#E8ECF4` | 16,1 | 9,0 | 4,4 | 6,0 (`#566063`) |
| claro `#9FB4E0` | 13,9 | 7,8 | 3,8 | 5,2 |
| claro piso `#8FA3CC` | 13,3 | 7,4 | 3,6 | 4,9 |

Conclusões que viram regra:
- **O ambiente precisa ser limitado**: teto de luminância `#3A4A70` no escuro, piso `#8FA3CC` no claro. Dentro disso `text`, `text2` e o novo `text3` passam AA (>= 4,5) em qualquer ponto do painel, **por construção** (o fundo é conhecido). Isso só é garantível porque o fundo é nosso (opção c); sobre conteúdo vivo (menus, T3) usar alpha >= .82 e aceitar que texto fino não tem garantia.
- Alpha .65 (o `.7` da referência) **falha**: sobre branco puro o `text` cai para 4,6 e o `text2` para 2,2. Por isso .72 para superfícies com texto.
- `#007AFF` com texto branco dá 4,0:1 e `#0A84FF` dá 3,65:1: **falham AA para texto normal**. Preenchimento de botão primário: `#0071E3` (4,7:1) no escuro e `#0066CC` (5,6:1) no claro, texto branco. Azul **como texto/ícone** sobre vidro: `#4DA3FF` (5,75:1) no escuro e `#0062CC` (4,64:1) no claro (o `#007AFF` sobre vidro claro dá 3,2:1, só serve para ícone grande).
- Borda de luz (1px): branco 18% sobre vidro escuro = 1,8:1, 30% = 2,7:1; preto 28% sobre vidro claro = 2,0:1. **Nenhuma atinge 3:1 (WCAG 1.4.11 componente de UI)**. Regra: bordas de luz são decorativas; o limite de controle interativo (campo, botão sem fill) usa `fill_tertiary` + `focus_ring` (anel azul >= 3:1: 4,06:1 no escuro e 3,07:1 no claro) e, em alto contraste, sobe a borda para 60%/55% e `glass_alpha` para 0.95.
- Teste automatizado: um `#[test]` percorre os 3 a 4 fundos extremos do ambiente por variante e afirma `contrast_ratio >= 4.5` para `text/text2/text3` e `>= 3.0` para ícones e `focus_ring`. Falhar o teste = falhar a build (critério da Fase 1).

**Reduced-transparency:** `Material::Solid` com `panel/panel2` opacos (visual de hoje). Em T1 sem `reduceTransparency`, **nada** de alpha < 0.95 em texto fino quando alto contraste estiver ativo.
**Reduced-motion:** sem tween de hover/press (muda instantaneamente), sem elasticidade, sem overshoot, sem tick contínuo (nada de `window::frames()` ocioso), segmented sem deslize (troca direta), shader T2 estático (sem reação ao mouse, sem pulso).

### 4.5 Mapa de telas

Princípio (HIG "deference"): **cromo é vidro, conteúdo é sólido.** Terminal, editor, diff, tabelas de DB e markdown continuam em superfície opaca para legibilidade e para não pagar custo sobre texto denso.

| Tela / componente GSH | Arquivos | Material | Componentes |
|---|---|---|---|
| Fundo da janela | `main.rs` (`view`, root `container` em ~`:14610`) | Ambiente (imagem), só em T1/T2 | `ambient.rs` |
| Rail de workspaces | `rail.rs`, `channel_footer.rs`, `channel_editor.rs` | Vidro `e2` | `GlassPanel`, `SidebarItem`, `GlassButton` |
| Barra do topo | `topbar.rs`, `app_menu.rs` | Vidro `e2`, hairline especular | `Toolbar`, `GlassButton`, `MenuSurface` |
| Panes/abas | `pane_strip.rs`, `pane_tab.rs`, `pane_chrome.rs` | Faixa de abas vidro leve; corpo do pane sólido | `Segmented`/aba cápsula, `TooltipSurface` |
| Chat | `chat_view.rs`, `chat_composer.rs`, `chat_prompt_cards.rs`, `chat_pane.rs` | Composer = cápsula de vidro flutuante; cards de permissão/plano = vidro `e2`; bolhas e transcript sólidos | `GlassPanel`, `GlassField`, `GlassButton` |
| Árvore de arquivos / busca | `file_tree.rs`, `content_search_panel.rs`, `file_viewer_view.rs` | Painel lateral vidro; viewer sólido | `GlassPanel`, `SidebarItem` |
| Painel git | `git_changes_view.rs`, `git_diff_view.rs` | Lista vidro; diff sólido (cores `GIT_ADDED_BG` etc. intactas) | `SidebarItem` |
| Diálogos e menus | `pane_close_dialog.rs`, `workspace_settings_dialog.rs`, `remote_connect_dialog.rs`, `db_dialog.rs`, `file_finder_palette.rs`, `localsend_popup.rs`, `app_menu.rs` | Vidro `e3/e4`, alpha alto | `Sheet`, `MenuSurface` |
| Configurações | `settings/view.rs` | Navegação lateral vidro; conteúdo em grupos sólidos (HIG "grouped") | `SidebarItem`, `Segmented`, `GlassField` |
| Ilha | `island.rs`, `island_overlay.rs`, `agent_island_panel.rs` | Overlay já é janela transparente: melhor candidata a vidro T2 cheio; geometria/mola existentes **inalteradas** | `GlassPanel(e4)` + motor `motion.rs` |
| Fazenda | `farm/`, `gorilla.rs`, tira de contadores em `topbar.rs` | Mundo (canvas) intocado; só o cromo (barra, pílula `FARM_STRIP_*`) | `GlassButton` |
| Tarefas, DB, telemetria, HTTP | `tasks_panel.rs`, `db_*`, `telemetry_*`, `http_*` | Sólido; só botões/campos/segmentos trocam | componentes base |

---

## 5. Plano de execução

Executor sugerido por fase: `agy` (UI) com a persona `BULMA`, e `RUST` para `tokens.rs`/`motion.rs`/shader, conforme o fluxo do dono: delegar, **sem build no meio**, compilar/testar no fim de cada fase, push em `main`. Tamanhos: P (até meio dia), M (1 a 2 dias), G (3+ dias).

### 5.1 Ferramentas de captura que já existem

- `iced_test::Simulator::with_size(settings, Size, view)` + `snapshot(&Theme)` + `matches_image(path)`; backend por `ICED_TEST_BACKEND=tiny-skia` (`iced_test-0.14.0/src/simulator.rs:77`). Cada teste de captura é `#[ignore]` e roda com `cargo test -p gsh-app -- --ignored <nome>`.
- Rail/topbar: `capture_empty_rail_and_topbar_snapshots` (`workspace_snapshots.rs:266`, gera `gsh-rail-vazio.png` e `gsh-topbar.png`); rail completo: `capture_channel_footer_snapshots` (`channel_footer.rs:173`); topbar em 4 larguras (`topbar.rs:~1062` e `:1320`, 700/1025/1400/1920); shell inteiro 1280x720: `capture_agent_graph_shell_snapshots` (`main.rs:~17210`, usa `test_shell()` e `shell.view()`).
- Saída: `workspace_snapshots.rs` grava em `std::env::temp_dir()/gsh-shots/`; o do grafo grava em `/home/heliodev/projetos/GSH-wt/shots` (caminho absoluto no código). PNGs de referência já em `/home/heliodev/projetos/GSH-wt/shots` (`gsh-rail-*.png`, `gsh-topbar-*.png`...). Golden Dart em `/home/heliodev/projetos/GSH-wt/golden` é só do Flutter (grafo, harness, telemetria); não serve para rail/topbar.
- `convert` (ImageMagick) está instalado: `convert antes.png depois.png +append par.png` para o lado a lado.
- Limite: tiny-skia **não** desenha `shader`; as capturas de T2 exigem `ICED_TEST_BACKEND=wgpu` (adaptador Vulkan: há `intel_icd.json` e `lvp_icd.json`; a validar).
- Risco do snapshot byte a byte: só é determinístico na mesma máquina/fontes. Comparar `cmp` entre execuções locais, nunca entre CI e máquina de dev.

### 5.2 Fase 0 — Refatoração mecânica, **sem mudar o visual** (G, em 6 partes)

Meta: tokens com **os valores de hoje** (`Metrics::GSH`), prontos para a troca. Nenhuma tela muda.

**Critério de pronto verificável (vale para cada parte):**
1. `cargo test -p gsh-app` e `cargo clippy -p gsh-app -- -D warnings` verdes.
2. Capturas tiny-skia antes/depois da parte, **`cmp` idêntico** (script `scripts/capture-shots.sh`, ver 0a) para os testes listados em 5.1 + `chat_view_snapshots`, `tab_*_shell_tests`, `terminal_pane` (light/dark).
3. `rg` do padrão da parte retorna 0 fora de `tokens.rs`/`theme.rs`/testes.

| Parte | O que faz | Arquivos (ordem) | Critério `rg` | Tam. |
|---|---|---|---|---|
| 0a | Script de captura + `GSH_SHOTS_DIR` (tira o caminho absoluto de `main.rs`); gera o baseline "antes" e arquiva em `docs/redesign-liquid-glass/baseline/` | `main.rs` (1 teste), novo `scripts/capture-shots.sh` | - | P |
| 0b | Fontes: `const FONT_*` -> `fn font_body()/font_title()/...` (284 usos mecânicos de `theme::FONT_BODY*`, `FONT_TITLE*`, `FONT_TAB`, `FONT_DISPLAY`); família ativa vive junto da paleta | `theme.rs`, depois todos os usos (rail, topbar, chat_view, ... via `rg`) | `theme::FONT_(BODY|TITLE|TAB|DISPLAY)` = 0 | M |
| 0c | Raios: criar `tokens.rs::Radius`; trocar os ~78 literais e as ~36 consts `*_RADIUS` por papéis nomeados com **os mesmos valores** (onde dois valores diferem, manter dois nomes; **não unificar agora**) | `theme.rs`, `rail.rs`, `topbar.rs`, `pane_tab.rs`, `app_menu.rs`, `pane_chrome.rs`, `panel_widgets.rs`, depois `chat_view.rs`, `agent_island_panel.rs`, `island.rs`, `telemetry_*`, `db_*` | `radius: [0-9]` = 0 | M |
| 0d | Sombras e bordas: `Elevation` (6 literais `Shadow {` e os da ilha viram `e1..e4` com os valores atuais) + helper `border(color, width, radius)`; `hairline_h/v` únicas (hoje 3 cópias) | `app_menu.rs`, `pane_tab.rs`, `file_finder_palette.rs`, `channel_footer.rs`, `agent_island_panel.rs`, `agent_file_marks.rs`, `rail.rs`, `panel_widgets.rs`, `main.rs` | `Shadow {` = 0 fora de `tokens.rs` | M |
| 0e | Alpha com nome: `..palette.x`/`scale_alpha(lit)`/`Color{a: lit}` -> `Alpha::{Hover, Selected, Disabled, Scrim...}` (valores iguais: 0.12, 0.14, 0.25, 0.35, 0.45...) | `topbar.rs`, `db_redis_view.rs`, `db_mongo_view.rs`, `db_query_view.rs`, `gorilla.rs`, `island.rs`, `content_search_panel.rs`, `document_viewers.rs` | `Color \{\s*a:` = 0 | P |
| 0f | Tipografia por papel: 233 `.size(N)` literais -> `TypeRole`/`SIZE_*` existentes (**mesmos números**, incluindo 9.5/12.5...) | `agent_island_panel.rs` (47), `db_redis_view.rs` (31), `tasks_panel.rs` (23), `db_mongo_view.rs` (20), `document_viewer_view.rs` (18), `http_request_view.rs` (13), `git_diff_view.rs` (11), `remote_connect_dialog.rs` | `\.size\([0-9]` = 0 | M |
| 0g | Motor de movimento compartilhado: mover `ease_out_cubic`, `spring_overshoot`, `ScalarTween` e `lerp` de `island.rs` para `motion.rs` e **re-exportar** de `island.rs`; adicionar `bezier()` e o accessor global `reduce_motion()` (lê `appearance.reduceMotion` OU `island.reducedMotion`) | `island.rs`, novo `motion.rs`, `gsh-config/schema.rs` | testes de `island` verdes e inalterados | P |

**Fora da Fase 0 de propósito:** espaçamento (523 literais de padding/spacing). Converter para a grade 8pt muda pixels, então entra tela a tela nas Fases 3+.

Riscos: conflito de merge com os ~38 worktrees ativos em `/home/heliodev/projetos/GSH-wt` (todo `rail.rs`/`topbar.rs`/`chat_view.rs` é tocado); mitigar fazendo cada parte em PR curto na `integ/final` e avisando as branches. `main.rs` tem 18,7 mil linhas: tocar o mínimo.
Aprovação do dono: **nenhuma** (invisível). Mas é pré-requisito do resto.

### 5.3 Fase 1 — POC em rail + topbar, antes/depois (M)

Escopo: **apenas** `rail.rs` e `topbar.rs` (+ o fundo ambiente em `main.rs::view`, ~10 linhas). Atrás de flag **não persistida**: variável de ambiente `GSH_POC_GLASS=1`. Zero campo novo em `Config`, zero mudança de paleta: o comparativo é do **mesmo tema** só mudando o material. O resto do app não lê a flag.

Arquivos: novos `tokens.rs` (parcial: Radius/Elevation), `material.rs` (parte mínima: `Material`, `GlassTokens`), `ambient.rs`, `glass.rs` (`GlassPanel`, `GlassButton`, `SidebarItem`, `Toolbar`); editados `rail.rs`, `topbar.rs`, `main.rs`, `theme.rs` (pouco), asset de fonte Inter **só se o dono aprovar a fonte** (a POC pode sair com Hanken e ser repetida com Inter).

Layout da POC: rail como painel flutuante inset de 8px, raio `lg 16`, itens raio `sm 8` com padding 8 (concêntrico); topbar como `Toolbar` de 46px, botões cápsula 28px, hairline especular inferior; fundo ambiente com 3 blobs (limites de 4.4); corpo dos panes continua sólido.

Entregáveis (verificáveis):
1. PNGs "antes" (já na baseline da 0a) e "depois" em `docs/redesign-liquid-glass/poc/`: shell 1280x720 e 1920x1080, **escuro e claro**, + par rail e par topbar, lado a lado via `convert +append`.
2. `#[test]` de contraste (4.4) verde para escuro e claro.
3. Quads adicionados por frame e camadas: documentar (esperado ~+3 quads por painel, nenhuma camada nova além das que `stack!` já cria).
4. Com `GSH_POC_GLASS` ausente o `cmp` com o baseline da 0a é **idêntico** (prova de que nada mudou por padrão).
5. Em tiny-skia a POC funciona (é o que gera as capturas); em wgpu, abrir o app e conferir à mão que a sombra não aparece por dentro do vidro.

Riscos: a sombra do iced difere do CSS (calibrar na POC); gradiente `Linear` tem 8 paradas (suficiente); sem blend modes, o brilho depende de alphas calibrados; a janela opaca esconde o desktop (esperado e aceito).
Aprovação do dono: **o visual da POC** (antes/depois) e a **fonte** (Inter vs. manter Hanken).

### 5.4 Fase 2 — T2 "vidro completo" por shader (G; **só se o dono aprovar a POC e quiser refração**)

`glass_shader.rs`: `Program` + `Primitive` + `Pipeline` do `iced::widget::shader`; WGSL com SDF de retângulo arredondado, lente (fórmula do `shader-utils.ts`), aberração cromática só na borda, rim especular dirigido por luz fixa no canto superior esquerdo, ruído sutil anti-banding; textura ambiente única compartilhada via `Pipeline`. Elasticidade (±2,5%) em `GlassButton` por `with_transformation` com tick só durante o hover. T1 sempre desenhado embaixo (fallback gratuito em tiny-skia/qualquer falha).
Testes: capturas com `ICED_TEST_BACKEND=wgpu` (lavapipe/Iris Xe, a validar), `Pipeline::new` sem panics, e medição de frame time em Iris Xe (Linux) e RTX 3050 (Windows) com e sem T2, **numa tabela no PR**.
Riscos: shader só testável com adaptador; mapeamento retângulo-textura com `scale_factor` != 1 (o app aplica `.scale_factor(settings.scale)`); `Pipeline` guarda estado por tipo (um só).
Aprovação: **sim** (decisão de custo/benefício: ver as três ressalvas de custo em 6.5).

### 5.5 Fases 3 a 9 — por tela (cada uma só depois de aprovação explícita)

| Fase | Escopo | Arquivos principais | Tam. | Riscos / observações |
|---|---|---|---|---|
| 3 | Menus, tooltips, diálogos, sheets | `app_menu.rs`, `pane_chrome.rs` (`tip_bubble`), `pane_close_dialog.rs`, `workspace_settings_dialog.rs`, `remote_connect_dialog.rs`, `file_finder_palette.rs`, `localsend_popup.rs`, `db_dialog.rs` | M | Sem T3 o fundo é conteúdo vivo: alpha alto; `Anchored` e overlays abrem camada nova (verificar z-order texto vs. shader) |
| 4 | Panes e abas | `pane_strip.rs`, `pane_tab.rs`, `pane_chrome.rs`, `pane_tree.rs` | M | Tab strip tem drag/hit-test customizados: não escalar via transformation |
| 5 | Chat | `chat_view.rs`, `chat_composer.rs`, `chat_prompt_cards.rs`, `chat_pane.rs` | G | 93 `palette()` e 34 `.style(` em um arquivo; bolhas e transcript continuam sólidos; cuidado com `markdown` e seleção de texto |
| 6 | Arquivos e git | `file_tree.rs`, `content_search_panel.rs`, `file_viewer_view.rs`, `git_changes_view.rs`, `git_diff_view.rs` | M | Diff e editor sólidos; árvore com 26px de linha (alvo >= 24 ok) |
| 7 | Configurações | `settings/view.rs`, `settings/appearance.rs` (+ novos `appearance.material/reduceTransparency/reduceMotion` e opção "Liquid" na lista de temas) | M | Mexe em `Config`/`schema.rs`: manter retrocompatível (`#[serde(default)]`); testes de `schema.rs` e `settings/mod.rs` |
| 8 | Ilha e fazenda (cromo) | `island.rs`, `island_overlay.rs`, `agent_island_panel.rs`, `topbar.rs` (tira da fazenda) | G | Motor de movimento e geometria **não mudam**; só material/raios/sombras; janela transparente já existe (Windows e Linux; macOS a validar) |
| 9 | Telas secundárias (DB, telemetria, tarefas, HTTP, documentos) | `db_*`, `telemetry_*`, `tasks_panel.rs`, `http_request_view.rs`, `document_viewer_view.rs` | G | Mecânico via componentes; mantém superfícies de dados sólidas |

Opcional, fora da sequência: **T3** (fork do `iced_wgpu`, G, alto risco de manutenção), transparência real de janela + acrylic/mica via `window_vibrancy` (M por plataforma, a validar em Windows real), detecção de "reduzir transparência/movimento" do SO (P a M por SO).

### 5.6 Interação com a paridade com o Flutter

A regra do dono é que o GSH em Rust seja **igual ao atual**. Este redesign é a exceção declarada pelo card e, por isso, entra **como material opt-in** (`solid` continua sendo o padrão e idêntico, comprovado por `cmp` na Fase 1). `docs/parity-checklist.md` e `docs/auditoria-paridade/` não devem ser alterados até o dono decidir tornar o vidro padrão.

---

## 6. Decisões em aberto para o dono (com recomendação)

| # | Decisão | Opções | Recomendação |
|---|---|---|---|
| 1 | **Fonte** | Inter (OFL, +~400 KB de assets) / manter Hanken+Montserrat / Geist | **Inter** para UI, JetBrains Mono no código. Montserrat sai dos títulos no tema Liquid (usa Inter 600). SF Pro descartada por licença |
| 2 | **Claro ou escuro como padrão do Liquid** | claro / escuro / seguir o SO | Hoje `System` já resolve para escuro (o app não detecta o SO). Recomendo **escuro como vitrine** (vidro lê melhor com ambiente escuro e terminal é escuro) e claro mantido e testado em paridade; detecção do SO como item separado |
| 3 | **Quanto de translucidez** | .55 / .65 / .72 / .85 | **.72** em rail e topbar, **.82 a .84** em menus e sheets. Abaixo de .70 o AA falha sobre fundos claros (4.4). Expor só `reduceTransparency`, **sem slider** (um slider convida a quebrar o contraste) |
| 4 | **Vira o tema padrão?** | tema novo "Liquid" / novo padrão de todos / material opcional de qualquer tema | **Tema novo "Liquid" + material opcional**, `gsh` continua padrão. Reavaliar o padrão depois da Fase 5 com dados de desempenho em Iris Xe e RTX 3050 |
| 5 | **Refração real (T2)** | só T1 / T1+T2 / T3 | **T1 primeiro (POC)**. T2 só se o antes/depois do T1 mostrar que falta "líquido". Custos a pesar (estes são os do vidro em landing, valem aqui): suporte irregular por GPU/driver (shader não roda em tiny-skia), bateria/desempenho em iGPU de notebook, e o ganho de produtividade de uma ferramenta de código **não vem de shader** (legibilidade, rapidez e estados claros movem mais) |
| 6 | **Janela translúcida (ver o desktop)** | não / só Windows+macOS / todos | **Não agora.** Linux sem API universal; DX12 só `Opaque` para HWND; ganho visual pequeno perto do ambiente próprio |
| 7 | **Escala de raio e tipografia** | manter meios-pixels / grade inteira | Grade inteira (4.1) **só nas telas repintadas**; Fase 0 preserva os valores atuais |
| 8 | **Azul Apple como acento** | azul `#0A84FF/#007AFF` / manter acento cinza-azulado do gsh | Azul no tema Liquid; botão primário com `#0071E3`/`#0066CC` para passar AA (4.4) |
| 9 | **Reduced-motion global** | só ilha (como hoje) / app todo | App todo (`appearance.reduceMotion`), com a flag da ilha mantida |

---

## 7. Riscos transversais

- **Merge**: dezenas de worktrees tocam `rail.rs`/`topbar.rs`/`chat_view.rs`/`main.rs`; fazer a Fase 0 em PRs pequenos e anunciar.
- **`main.rs` com 18,7 mil linhas**: qualquer toque grande é arriscado; todo código novo vai em arquivos novos.
- **`palette()` custo**: cada chamada trava um `RwLock` e copia 25 `Color` (400 bytes); 939 chamadas por `view`. Não é problema hoje; se o `GlassTokens` derivado for calculado por chamada, **cachear junto de `ACTIVE_PALETTE`** (recalcular em `set_theme_palette`), não por widget.
- **Renderers**: T2 em tiny-skia vira só T1 (aceito). Garantir que o app inicia sem GPU (fallback automático do iced).
- **Acessibilidade**: nenhuma escolha de vidro vale se o teste de contraste (4.4) falhar; ele é gate de build.

## 8. Referências

- `/tmp/lg-ref/apple-hig-designer/{SKILL.md,REFERENCE.md,resources/design-tokens.css,resources/ui-patterns.md}` (MIT)
- `/tmp/lg-ref/liquid-glass-react/{README.md,src/index.tsx,src/shader-utils.ts}` (MIT, (c) 2025 Max Rovensky)
- iced 0.14: `~/.cargo/registry/src/*/iced_wgpu-0.14.0/src/{lib.rs,primitive.rs,window/compositor.rs,shader/quad/solid.wgsl}`, `iced_widget-0.14.2/src/shader.rs`, `iced_renderer-0.14.0/src/fallback.rs`, `iced_core-0.14.0/src/{gradient.rs,image.rs,renderer.rs}`, `iced_test-0.14.0/src/simulator.rs`
- wgpu-hal 27.0.4: `src/dx12/adapter.rs:1001-1012` (usos e alpha da surface)
- GSH: `crates/app/src/{theme.rs,rail.rs,topbar.rs,island.rs,island_overlay.rs,panel_widgets.rs,pane_chrome.rs,app_menu.rs,workspace_snapshots.rs,main.rs}`, `crates/app/src/builtin_theme_palettes.json`, `crates/config/src/schema.rs`, `crates/app/src/settings/{mod.rs,appearance.rs}`

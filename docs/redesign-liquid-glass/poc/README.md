# POC Liquid Glass — Fase 1

Esta POC liga o material de vidro somente no rail de workspaces e na topbar.
O padrão continua sólido. Para iniciar a aplicação em vidro, defina
`GSH_POC_GLASS=1` no ambiente do processo. A variável é lida uma vez e não é
gravada na configuração.

O fundo ambiente usa uma imagem RGBA de 256×160, com três blobs e dithering,
redimensionada com `Cover` e filtro linear. Os panes permanecem sólidos. Os
tokens do vidro são derivados da paleta e da variante ativa, com cache por
paleta/variante.

## Capturas

O teste ignorado `capture_liquid_glass_snapshots` gera capturas tiny-skia em
`GSH_SHOTS_DIR`; sem essa variável, grava em `temp_dir()/gsh-shots`. Para
executá-lo no gate visual:

```sh
cargo test -p gsh-app capture_liquid_glass_snapshots -- --ignored
```

Ele grava `gsh-glass-shell-{dark,light}-{1280,1920}.png`, além de
`gsh-glass-rail-{dark,light}.png` e `gsh-glass-topbar-{dark,light}.png`.
Os arquivos são gerados pelo teste e não fazem parte deste commit.

## Custo de desenho

- Fundo ambiente: 1 imagem/quadrilátero em tela cheia.
- Rail: +2 quads para cada painel `GlassPanel`: um quad com fill, sombra e
  borda; um quad de sheen. Os botões reaproveitam seus quads de estilo.
- Topbar: +3 quads: fill/sombra/borda, sheen e hairline especular inferior.
- Não há camada nova de overlay nem shader.

## Aprovação visual do dono

- [ ] Comparar o shell escuro em 1280×720 e 1920×1080 com o baseline sólido.
- [ ] Comparar o shell claro nas mesmas resoluções.
- [ ] Conferir o inset de 8 px e o raio 16 px do rail; itens com raio 8 px.
- [ ] Conferir topbar de 46 px, botões cápsula de 28 px e hairline inferior.
- [ ] Confirmar que os panes continuam opacos e legíveis.
- [ ] Abrir a aplicação com a flag ausente e confirmar o visual sólido atual.
- [ ] Conferir em wgpu que a sombra não aparece por dentro do painel.
- [ ] Aprovar ou pedir ajustes no visual da POC antes de ampliar o escopo.

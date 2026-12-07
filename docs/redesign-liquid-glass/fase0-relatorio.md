# Relatório da Fase 0

| Parte | Resultado | `rg` antes → depois |
|---|---|---|
| 0a | Script e `GSH_SHOTS_DIR` adicionados. Baseline não gerado: a regra operacional atual proíbe executar `cargo`. | Caminho absoluto em `main.rs`: 2 → 0; terminal: 2 → 0 |
| 0b | Fontes convertidas de consts para funções; a família da interface segue `interfaceFont`, com os defaults atuais. | `theme::FONT_(BODY\|TITLE\|TAB\|DISPLAY)`: 424 → 0 |
| 0c | Raios movidos para `tokens::Radius`, preservando cada valor existente. | `radius: [0-9]`: 95 → 0 |
| 0d | Sombras movidas para `Elevation`/helper, helper de borda adicionado e hairlines comuns centralizadas. | `Shadow {` fora de `tokens.rs`: 6 → 0 |
| 0e | Alphas literais movidos para `Alpha`, sem alterar os valores. | `Color { a:` fora de `theme.rs`/`tokens.rs`/testes: 8 → 0 |
| 0f | Tamanhos numéricos convertidos para `TypeRole`, inclusive valores fracionários. | `.size([0-9]`: 274 → 0 |
| 0g | Curvas e `ScalarTween` extraídos para `motion.rs`; accessor combinado de movimento reduzido e testes adicionados. | — |

`bash -n scripts/capture-shots.sh` e `git diff --check` passaram. Nenhum comando `cargo` foi executado. Sem baseline não foi possível rodar capturas nem comparar PNGs; portanto, a identidade visual ainda precisa ser confirmada no gate final. Os testes novos também não foram executados.

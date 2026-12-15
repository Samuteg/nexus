# G16 — Julgamento QA da fatia 12 da F4 (Propriedades editáveis + criar link quebrado, §2.9 / §4 item 13)

- **Data:** 2026-12-15
- **Commit julgado:** `1fca1857564b8a853c0cd911d99433959dad5af6` (branch `gpui/f4-properties`)
- **Base:** `97c16e8` (grafo integrado no G15)
- **Worktree isolada:** `/home/void/qa-g16-properties` (detached, `git status --short` vazio)
- **Diff `97c16e8..1fca185`:** 6 arquivos, 1436 inserções / 68 remoções, **todos em `app/crates/nexus-gpui/src/`**
- **Commits:** `37c5c9a` modelo puro, `2116bb4` conexões, `fb31ff9` diálogo Link, `1fca185` Propriedades na casca

## 1. Ambiente e fronteira

- Worktree `git worktree` em `1fca185`, árvore limpa. Nenhum arquivo fora de `nexus-gpui` no diff.
- Arquivos: `properties.rs` (novo, 471), `shell.rs` (+668/−47), `panels.rs` (+175/−16), `dialog.rs` (+86/−5), `editor/mod.rs` (+34, só `working_text` + `apply_property_text`), `main.rs` (+2, `mod properties` e o valor `link` do `--dialog`).
- `nexus-core`, `nexus-service`, `nexus-storage` e `nexus-ui` intocados nesta fatia. A edição de propriedade não ganhou `edit_property` no serviço: o dono é o frontend, decisão §3.4, via `apply_replacement` + `save_now`.

## 2. Gates (fmt / build / test / clippy)

Rodados na worktree em 2026-12-14T22:44:58Z (a transmissão do veredito caiu depois; a árvore segue limpa no mesmo commit). Recontagem do log em 2026-12-15.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | 0 (saída vazia) |
| build | `cargo build --workspace` | 0 (2m13s, target compartilhado) |
| test | `cargo test --workspace` | 0 — **524 passed / 1 ignored** |
| clippy | `cargo clippy --workspace --all-targets -- -D warnings` | 0 (12,93s, zero avisos) |

- `nexus-gpui`: **212 passed / 0 ignored** (196 do G15 + 16 novos). Os 16 aparecem `ok` no log: 12 em `properties::tests`, 1 `link_dialog_suggests_target_editable_and_plans_create`, 1 `connections_carry_create_link_backlink_and_orphan_actions`, 2 `dialog_link_*` no shell.
- Soma conferida no log, por binário: 113 + 0 + 55 + **212** + 63 + 81 = **524**; o único ignored continua em `nexus-storage`.
- Logs: `g16-gate-fmt.out`, `g16-gate-build.out`, `g16-gate-test.out`, `g16-gate-clippy.out`, `g16-gates-summary.txt`.

## 3. Propriedades (§2.9 / §3.4)

- Lista relida do texto vivo a cada render: `properties_section` chama `properties_of` sobre `active_tab_text` → `EditorView::working_text` (`shell.rs` ~5836, `editor/mod.rs` ~1405). Não há leitura de arquivo no gpui para montar a lista.
- Um gesto = um `UndoRecord` do documento inteiro. `whole_document_edit` monta `range: 0..text.len()`; `apply_property_text` entrega esse registro pronto a `apply_replacement_inner(..., record_undo=true, Some(record))`, que dá `push` uma vez e não fabrica um segundo (`editor/mod.rs` ~770-778). Em seguida `save_now` pelo serviço. Texto idêntico é no-op, sem undo e sem save. Teste nomeado: `whole_document_edit_is_one_undoable_operation` (o inverso via `spliced` restaura o original de uma vez) e `edit_property_persists_through_service_save_and_undo_restores` (grava `status: pausa` no disco e o inverso volta o arquivo ao original).
- Validação só pelos helpers do core (`is_valid_key`, `is_valid_value`, `set_frontmatter_property`, `remove_frontmatter_property`). O gpui não reimplementa a regra.
  - Chave vazia, só espaços, `a:b`, `a\nb`, `a\rb` → `PropError::InvalidKey`, frase do egui. Teste `invalid_key_empty_colon_or_newline_is_rejected`.
  - Valor com `\n` ou `\r\n` → `InvalidValue` no adicionar e no editar. Dois-pontos no valor (`às 10:30`) passa. Teste `invalid_multiline_value_is_rejected_on_add_and_edit`.
  - Duplicata caixa-insensível (`Status` / `status`) → `DuplicateKey`, `properties_of` segue o texto original. Teste `add_property_rejects_duplicate_case_insensitively_without_editing`.
- No erro, `commit_prop_edit` / `add_prop` só gravam `props.error` e **não** chamam o funil (`shell.rs` ~4578-4608). O draft fica no campo. A frase “draft revertido” no cabeçalho de `properties.rs` não bate com o código; a casca e o critério dizem draft preservado. Não é defeito de comportamento.
- Sem frontmatter, adicionar cria o bloco no topo e o corpo original é o sufixo exato, inclusive `🐴`. Teste `add_property_creates_block_when_note_has_none_and_preserves_body`.
- Valor vazio (depois do trim) remove a chave. Remover a última tira o bloco (`corpo\n`, sem `---`). Chave ausente devolve o texto igual. Teste `edit_property_empty_value_and_remove_take_the_key_out`.
- Resto byte a byte, com comentário de frontmatter preservado e a grafia da chave mantida quando a edição chega em outra caixa (`STATUS` escreve `status: pausa`). Emoji e CJK no valor e no corpo: `property_edits_preserve_emoji_and_cjk_byte_for_byte` (`dono: 🐴`, `タグ: café ☕`, sufixo `# 日本語ノート`).
- Troca de aba zera drafts (`PropertiesState::reset_for`); a mesma nota não reseta. Teste `properties_state_reset_on_tab_change_and_edit_lifecycle`.

## 4. Conexões (§3.1 / §3.2)

- `PanelsState::refresh` lê `note_meta`, `connections` e `orphans` do serviço. Sem `fs::read` no caminho de produção do painel.
- Selo = backlinks + saídas (como o egui). Teste `connections_carry_…`: 1 backlink + 2 saídas = selo 3; tags `#cozinha` e contagens `words`/`chars` > 0.
- Backlink carrega `ConnAction::OpenBacklink { rel, target }`. O clique e o Enter chamam `open_backlink_at`: abre a nota e, se `find_link_line` achar o `[[link]]` no texto vivo, salta com `jump_to_line`. `None` abre no topo, sem salto fingido (`shell.rs` ~4631-4644).
- `find_link_line` aceita rel, rel sem `.md`, nome de arquivo, alias (`|`) e fragmento (`#`), caixa-insensível. Linha depois de emoji/CJK: `find_link_line_locates_target_after_unicode_lines` (`# 🐴` + linha `日本語` → linha 4 para `receitas` e `viagem`; `[[alvo#seção]]` na linha 1; alvo ausente e texto vazio → `None`).
- Contexto do backlink: aspas do índice saem, quebra vira espaço, corte por caracteres com `…` (`one_line_truncate`), emoji de 4 bytes e CJK de 3 bytes inteiros. Teste `backlink_context_truncation_never_splits_codepoints` (12 chars, sem `"`).
- Saída resolvida abre o destino. Saída quebrada: `open_rel = None`, subtítulo `link quebrado`, ação `CreateLink`. Clique na linha, no `+` e Enter abrem `DialogState::link` com o alvo sugerido. Nada é criado antes de confirmar (`shell.rs` ~4786-4789 e ~5722-5746).
- Relacionadas por tags em comum e órfãs globais na última seção (`orphan_rows`), com `Open`. Teste nomeado cobre a órfã `trilha.md`.
- “Abrir no Graph”: `open_graph_at` marca `selected` + `filters.local_focus` e abre (ou, se já aberto, só recentra). Não há teste nomeado desse flag; a função tem 15 linhas e não alterna o grafo fechando.

## 5. Diálogo Link (§3.3)

- Campo nasce com o alvo sugerido, editável. Título `Link para nota inexistente`, botão `Criar nota`, dica nomeia a nota de origem. Plano `CreateLink { target, from }` com trim. Nome vazio: `Dê um nome à nota`, `plan() = None`. Teste `link_dialog_suggests_target_editable_and_plans_create` (editar para `destino final` muda o plano).
- `execute_plan` chama `service.create_link_note` (pasta da origem, `create_note` do serviço). `confirm_dialog` em sucesso fecha e devolve o rel; `submit_dialog` abre a nota criada.
- **No disco**, teste do shell `dialog_link_creates_beside_source_and_returns_rel_to_open`: antes do confirmar, `pasta/destino.md` não existe; depois, `is_file()`, rel `pasta/destino.md`, diálogo fechado, árvore e `note_meta` enxergam a nota. O serviço já tinha `create_link_note_creates_beside_source_and_resolve_link_finds_it` (`pasta/viagem.md` + alvo `receitas` → `pasta/receitas.md`); esta fatia não alterou o serviço, e o teste do shell é o que amarra o diálogo ao arquivo.
- Erro tipado fica no diálogo, sem efeito: origem em pasta inexistente (`fantasma/nota.md`) mantém o diálogo aberto, `dialog.error` igual à mensagem, e nem `destino.md` nem a pasta `fantasma` aparecem. Teste `dialog_link_service_error_stays_open_without_side_effects`. Validação de nome vazio também não chega ao serviço (`plan()` é `None`).

## 6. Baseline do corte à direita

- Alegação do autor: o corte do painel direito já existe no master `97c16e8`, mesma geometria (sidebar 260, painel 300, rail 46, janela 1120).
- Conferido no git, não só no relato: `px(260.0)`, `px(300.0)`, `px(46.0)` e `px(1120.0)` estão nas mesmas quantidades nos dois commits, e **nenhuma dessas linhas entra no diff** `97c16e8..1fca185`. A fileira da casca (sidebar, coluna central `flex_1`, painel direito, rail) não foi reescrita; o diff do `shell.rs` nessa região é o miolo do painel (Propriedades, ações de conexão, diálogo).
- A captura do autor `conn-dark.png` mostra o corte de fato nesta fatia (tag `#projeto/Casa` e o rodapé de dicas cortados na borda direita, fundo do compositor à mostra). Não tratei como regressão: a caixa do painel não mudou de tamanho nem de lugar no código. Não tirei uma captura nova do master nesta rodada (gesto de janela fica no ambiente, abaixo).

## 7. Veredito e riscos residuais

**Status: `APROVADO`** — fatia 12 (Propriedades editáveis + criar link quebrado, §2.9 / §4 item 13) em `1fca185`.

**Cenários testados**
- Passou: 4 gates, **524 passed / 1 ignored**, gpui **212**, clippy `--all-targets` limpo.
- Passou: um undo por gesto (`whole_document_edit` + `apply_replacement_inner` com registro pronto + `save_now`); persistência e desfazer conferidos no disco pelo teste nomeado.
- Passou: chave vazia / `:` / multilinha, valor multilinha e duplicata caixa-insensível = erro no campo, funil não chamado, draft preservado.
- Passou: nota sem frontmatter ganha o bloco no topo; remover a última tira o bloco; o resto do texto, emoji e CJK ficam byte a byte.
- Passou: conexões com selo, tags e contagens de `note_meta`, backlink com contexto char-safe, salto de linha via `find_link_line` (sem match abre no topo), saída quebrada abre o diálogo e não cria sozinha, relacionadas e órfãs, Abrir no Graph com foco local no código.
- Passou: diálogo Link com alvo editável; arquivo `pasta/destino.md` criado ao lado da origem e conferido com `is_file()`; erro do serviço permanece no diálogo sem arquivo novo.
- Passou: fronteira só `nexus-gpui`, 6 arquivos.
- Passou como baseline, não como regressão: corte à direita. Larguras idênticas ao master; captura do master não repetida por mim.

**Bugs encontrados:** nenhum que reprove a fatia.

**Riscos residuais**
- `PENDENTE-AMBIENTE` — gestos físicos não executados nesta rodada. Passos para a sessão manual:
  1. Abrir o vault demo com `--panels` nesta fatia e no master `97c16e8`, mesma janela 1120×760. Conferir que a borda direita do painel e o rodapé de dicas cortam igual nos dois (não é regressão desta fatia).
  2. Numa nota sem frontmatter, adicionar `status` / `ativa`. O bloco nasce no topo, o corpo (com emoji, se houver) não muda, e um Ctrl+Z desfaz o gesto inteiro e o arquivo no disco.
  3. Tentar chave vazia, chave com `:`, valor com quebra de linha e chave duplicada mudando só a caixa. O erro aparece no campo, o draft continua, o arquivo não muda.
  4. Clicar um backlink cuja nota tem linhas CJK/emoji antes do `[[link]]`: abre na linha do link. Numa nota sem esse link, abre no topo.
  5. No link quebrado, clicar a linha, o `+` e o Enter: os três abrem o diálogo com o nome sugerido, sem criar arquivo. Confirmar cria a nota na mesma pasta da origem e abre nela. Nome vazio, ou origem numa pasta que não existe, deixa o diálogo aberto com o erro e não cria arquivo.
  6. “Abrir no Graph” abre o grafo já em foco local na nota ativa; se o grafo já estiver aberto, não fecha.
- **R1 (baixa, não bloqueia):** o cursor depois da edição de propriedade fica no byte antigo, aparado para fronteira de caractere (`apply_property_text`). Se o frontmatter cresce ou encolhe, o caret não acompanha o corpo. O undo guarda a seleção anterior. O corpo em si permanece byte a byte.
- **R2 (baixa, não bloqueia):** `find_link_line` desiste da busca inteira se achar um `[[` sem `]]` antes de um link válido (`find("]]")?`). A tela abre no topo, sem salto fingido, e pode deixar de achar um link mais abaixo. O caso com link bem formado, alias, fragmento e Unicode está testado.
- **R3 (baixa, não bloqueia):** se o `save_now` falhar depois que o funil já trocou o texto (conflito ou IO), a aba fica com o texto novo, o undo existe e o toast diz que não salvou. O draft de edição não é limpo. Mesmo desenho do painel de tarefas. A validação inválida não entra nesse caminho: ela não chama o funil.
- Worktree `/home/void/qa-g16-properties` mantida, limpa, em `1fca185`. Nenhuma linha da branch `gpui/f4-properties` foi alterada. Só arquivos de evidência em `docs/`.

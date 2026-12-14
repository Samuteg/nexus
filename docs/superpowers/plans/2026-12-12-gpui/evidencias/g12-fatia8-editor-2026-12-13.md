# G12 — Fatia 8: Editor Completo (§2.5) — 084fad9

**Data:** 2026-12-13 (esqueleto) / 2026-12-14 (julgamento retomado e concluído)
**Commit:** `084fad9a66e96bcbf3ef2bf8a721b1f25fa5757e` (branch `gpui/f4-editor` sobre `abc7311`)
**Worktree:** `/home/void/qa-g12-editor` (isolada, HEAD = `084fad9`, `status` limpo)
**Base anterior:** G11 (DnD) aprovado em `261f825`, integrado em `abc7311`

---

## 1. Gates (fmt / build / test / clippy)

Rodados na worktree isolada, target limpo, log `/tmp/qa-g12/gates.log`:

| Gate | Comando | Resultado |
| --- | --- | --- |
| fmt | `cargo fmt --all -- --check` | `FMT_EXIT:0` |
| build | `cargo build --workspace` | `BUILD_EXIT:0` (`Finished dev profile ... in 7m 50s`) |
| test | `cargo test --workspace -- --test-threads=8` | `TEST_EXIT:0` — **451 passed / 1 ignored**, 0 failed |
| clippy | `cargo clippy --workspace --all-targets -- -D warnings` | `CLIPPY_EXIT:0` (`Finished dev profile ... in 7m 03s`, `-D warnings`, zero avisos) |

Fim da rodada: `=== DONE 2026-12-14T11:24:06-03:00 ===`. **4 gates exit 0, sem avisos.**

Contagem por alvo (soma confere 451): 113 + 55 + 139 + 63 + 81 passed; 1 ignored; demais alvos 0 passed (doctests/benches). O gpui sozinho = 139 passed, exatamente o que o autor reportou e o que o CTO conferiu na própria rodada. **Sem divergência de contagem.**

---

## 2. Find/Replace — Fidelidade ao `find_bar` do egui

**Passou.** Testes nomeados em `editor/find.rs` (14 testes) e fiação em `editor/mod.rs`:

- `find_matches_reports_byte_ranges_with_accents` e `find_matches_is_non_overlapping_and_handles_empty_query`: offsets em **bytes**, não chars (adaptação documentada do egui, que usa chars).
- `find_state_steps_wrap_and_labels_count`: contador `1 / 3`, anterior/próximo com **wrap nas duas pontas**; `refresh` recomputa só quando a chave muda (`find_state_refreshes_only_when_key_changes`), igual ao egui.
- `replace_all_is_one_undoable_edit` (teste nomeado do autor): `replace_all_edit` devolve **um único `UndoRecord`** cobrando `0..text.len()`; aplicar o inverso restaura o documento inteiro de uma vez. `find_replace_all` (mod.rs:1502) passa esse record pré-construído a `apply_replacement_inner`. **Um Ctrl+Z desfaz tudo.**
- `find_replace_one` (mod.rs:1476) chama `apply_replacement(..., record_undo=true)` — **um undo por substituição**.
- `replace_all_where_replacement_contains_the_query`: uma passada só, texto inserido não é reprocessado.
- Esc/botão ×: `close_find` (mod.rs:1448) fecha, devolve foco ao `focus_handle` do editor e chama `notify_text_selection_changed` — **seleção do match preservada**, como no egui.
- Campo focado não vaza tecla: `on_find_key` (mod.rs:1604) chama `cx.stop_propagation()` antes de qualquer ação, e `on_find_bar_mouse_down` (1650) impede que clique na barra vire cursor na nota.
- Barra só no modo Edição: `open_find` retorna cedo em `read_mode` (mod.rs:1435) e o render é `if self.find.open && !self.read_mode` (mod.rs:2772).

---

## 3. Ctrl+B/I/K — `wrap_selection` e ponto de divergência

**Passou. Divergência do despacho é de redação, não defeito.**

- `on_bold`/`on_italic`/`on_link` (mod.rs:1583-1595) chamam `apply_format` com `("**","**")`, `("_","_")`, `("[","]()")`, que usam o mesmo `wrap_selection` testado em `find.rs`.
- Comparei a fonte autoritativa do egui (`nexus-ui/src/ui/editor.rs:2318`, `wrap_selection_with_empty_cursor_selects_the_inserted_slot`) com a adaptação gpui (`find.rs:319`):
  - egui: `wrap_selection("Olá mundo", 4..4 chars, "**","**")` → `"Olá ****mundo"`, range `6..6` (chars), seleção vazia no vão.
  - gpui: byte `5..5` → `"Olá ****mundo"`, range `7..7` (bytes), seleção vazia no vão.
  - **Mesma semântica.** O despacho do CTO dizia "cursor depois do fechamento, como no egui", mas o teste real do egui coloca o cursor **no vão entre os dois marcadores** com o slot vazio selecionado. O autor seguiu o teste, não a frase solta. Julgamento: autor **correto**; registrar a frase do despacho como imprecisa, não como bug da entrega.
- `wrap_selection_preserves_a_multiline_selection` e `wrap_selection_counts_accented_bytes_not_chars` cobrem seleção multilinha e acentos (bytes).

---

## 4. Gutter — Numeração, Offsets, Bench Prepaint

**Passou.** `editor/layout.rs` + fiação em `editor/mod.rs`:

- `gutter_labels_skip_wrapped_continuations_and_number_trailing_empty_row`: **um número por linha lógica**; continuação do wrap (fila visual 44 da linha 2) **sem número**; linha vazia final após `\n` **numerada** (4).
- `gutter_width_grows_with_digit_count`: mínimo 36.0 (faixa do egui), cresce com dígitos; `gutter_width(999_999) = 6*8+14` cobre a nota de 13,6 MB.
- Largura descontada do wrap: `wrap_w = bounds.width - px(2*PAD_X + gutter_w)` (mod.rs:2288).
- `gutter_w` somado a **todo offset-x**: mouse (1988), cursor/IME (2154, 2481, 2497, 2504), desenho do gutter (2388, 2557, 2564) e hit de clique (3032). Nenhum caminho de posição x ficou sem o desconto.
- **Bench prepaint:** o autor reportou ~1,7–2,0 ms com gutter contra ~1,7–2,4 ms sem gutter na nota de 13,6 MB (estável, sem regressão de escala). Não reproduzi a medição nesta rodada: o harness `scale_bench` mede indexador, não prepaint de UI, e não há log de bench anexado ao transfer. **Marcado como relatado pelo autor, não verificado por mim** — não é critério de aceite e não bloqueia.

---

## 5. Code Highlight — Tokenizer Portado, Fidelidade, Cache

**Passou.**

- `editor/code_highlight.rs` (1128 linhas) documenta no cabeçalho a **decisão §3.8.2 do CTO**: `tokenize`/`LangSpec` moram dentro do gpui; a implementação em `nexus-ui` fica para a F5. Arquivo novo, sem tocar em `nexus-core`.
- 14 testes cobrem os casos do egui por linguagem: Rust, Kotlin, Python, SQL case-insensitive; `comment_marker_inside_string_stays_string`, `quote_inside_comment_stays_comment`, `multiline_block_comment_is_one_comment` (comentário multi-linha não quebra), `aliases_map_to_canonical_languages`, `unknown_or_empty_language_is_all_plain`, `tokens_cover_the_whole_text_contiguously`, `fence_block_detects_lang_and_content_from_core_spans`, `fence_block_ignores_inline_code_and_plain_lines`, `unclosed_fence_content_runs_to_span_end`, `color_for_maps_kinds_onto_theme_fields`. Inline code e linguagem desconhecida continuam como antes.
- Port difere do original em tamanho (1010 → 1128 linhas) pelos testes e adaptações esperadas; `tokenize` mantém a mesma assinatura e semântica.

---

## 6. TabHistory + Botão "+"

**Passou.**

- `tab_history_back_forward_truncates_future_and_skips_repeats`: sem repetição seguida; abrir algo novo no meio trunca o futuro; guarda de no-op ao reabrir aba do topo pelo voltar preserva o futuro.
- `tab_history_caps_at_80_like_the_egui`: teto **80**, descarta os mais antigos.
- `tab_history_retarget_and_remove_under_follow_vault_changes`: `retarget` reaponta entradas no rename/move; `remove_under` remove descendentes e assenta o cursor no vizinho válido — **nenhuma entrada com rel morto**.
- Registro na **abertura**, não no clique: `open_rel`/`open_rel_record` (shell.rs:1174-1192, 1230) chamam `history.push(rel)`; os handlers de clique apenas abrem a aba já registrada.
- Botão "+": `on_new_note_action` (shell.rs:1493) ligado em 3 pontos (4224/4343/4488) abre o diálogo `DialogKind::NewNote` da fatia 6 (shell.rs:2030) — reuso, sem fork.

---

## 7. Ressalvas Declaradas

- **Clique nos campos do find leva o cursor ao fim do texto** do campo (sem hit-test fino), mesmo padrão da busca da sidebar. **Limitação aceita**: afeta só o cursor dentro do input do find, não o cursor/seleção da nota; `on_find_bar_mouse_down` garante que clique na barra não vira cursor no documento. Não bloqueia.
- **Divergência `wrap_selection`:** vide §3 — autor seguiu o teste do egui; frase do despacho imprecisa. Limitação de redação, não bug.

---

## 8. Regressão e Fronteira

- `git diff --stat abc7311..084fad9`: **8 arquivos, todos em `nexus-gpui`** — `code_highlight.rs` (+1128), `find.rs` (+390), `highlight.rs` (+78/-?), `layout.rs` (+75), `mod.rs` (+828), `icons.rs` (+4), `main.rs` (+17), `shell.rs` (+292). Total 2786 inserções / 26 remoções.
- `BOUNDARY_CLEAN`: nenhuma mudança em `nexus-core`, `nexus-storage`, `nexus-ui` ou `nexus-service`.
- Sem escrita direta em filesystem no diff (`std::fs::`, `File::create`, `fs::write`, `OpenOptions`): edições seguem o serviço/fluxo de save existente.
- Gestos físicos (digitação, clique direto, Esc real) e IME CJK: **PENDENTE-AMBIENTE**, com passo exato para sessão manual, conforme declarado pelo autor — não bloqueiam o julgamento lógico/automatizado.

---

## 9. Veredito

**APROVADO** para a fatia 8 (editor completo §2.5) em `084fad9`.

Todos os pontos do despacho G12 passaram: find/replace fiel ao egui com undo único no substituir-tudo; Ctrl+B/I/K conforme o teste autoritativo do egui; gutter com numeração lógica e offsets consistentes; code highlight portado conforme §3.8.2 com 14 testes; TabHistory com teto 80/no-op/retarget e botão "+" reusando o diálogo da fatia 6; fronteira limpa; gates 4/4. RESSALVAS classificadas: cursor do campo find = limitação aceita; divergência de redação do despacho = não bug. Risco residual: gestos físicos/IME CJK `PENDENTE-AMBIENTE`; bench de prepaint relatado pelo autor, não reproduzido aqui (não bloqueia).

Pronto para integrar ao master e desbloquear a fatia 9 (palette de comandos, §4 item 10).

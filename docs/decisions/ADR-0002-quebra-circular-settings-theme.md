# ADR-0002 — Quebra da circularidade settings ↔ theme via theme_types

**Data:** 2026-11-18
**Status:** Aceito
**Etapa:** SPEC-REFAC-001 ETAPA 3 — MODULARIZAÇÃO

## Contexto

No crate único, `settings.rs` importava `crate::theme::ACCENTS.len()` para
clampar o índice de accent, e `theme.rs` importava
`crate::settings::{Settings, ThemeMode}`. Após a extração, isso seria uma
dependência circular entre crates (`nexus-storage` ↔ `nexus-ui`), impossível
no Cargo.

## Problema

`ThemeMode` (tipo de domínio) e a paleta de accents (constantes de domínio)
estavam misturados com renderização (`egui::Color32`, fontes, estilos).

## Alternativas consideradas

1. **Mover todo `theme.rs` para `nexus-core`** — viola SPEC-REFAC-001 §4.2
   (core não depende de egui), pois `theme.rs` usa `egui::Color32`,
   `FontData`, estilos.
2. **Duplicar `ThemeMode` em core e storage** — cria duas fontes de verdade;
   proibido pelo princípio de não duplicar.
3. **Extrair tipos puros para `nexus-core/src/theme_types.rs`** — `ThemeMode`,
   `ACCENTS` (como tuplas `u32`) e `accent_count()`; `theme.rs` (ui) mantém
   o mapeamento `Color32` e consome os tipos puros.

## Decisão

Opção 3. `nexus-core` expõe `theme_types` (puro, std-only); `nexus-storage`
consome `ThemeMode` + `accent_count()`; `nexus-ui` consome ambos e mantém a
paleta visual egui.

## Consequências

- `settings.rs` deixou de importar `theme` (era a única referência circular).
- `theme.rs` (ui) importa `nexus_storage::settings` — dependência unidirecional
  ui → storage, conforme §4.2.
- Os 2 testes de contraste WCAG AA de `theme.rs` continuam passando.

## Riscos

- Divergência futura entre `ACCENTS` u32 (core) e `Color32` (ui): mitigada
  por `theme.rs` construir `Color32::from_rgb` a partir das tuplas do core.

## Referências

- SPEC-REFAC-001 §§4.1, 4.2

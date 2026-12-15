# ADR-0004 — Fechamento da migração GPUI: remoção do egui (F5)

**Data:** 2026-12-15
**Status:** Executado — F5 integrada ao `master` (merge `ab7c4db`), evidência G20 commitada (`5b0c7f2`)
**Etapa:** Encerramento da troca de frontend decidida no ADR-0003

## Contexto

O ADR-0003 decidiu a troca do frontend egui/eframe pelo GPUI, condicionada
ao spike do editor. O spike passou (F2), a paridade completa foi entregue em
fatias julgadas pela QA (F4, gates G7–G19, contrato de conflito/recovery no
`nexus-service` aprovado no G18) e restava o corte: remover a interface
antiga para o GPUI virar o único app entregue (F5). O condicionante de RAM
levantado no portão G1 foi tratado ao longo da F4 (medições nos smokes).

## Decisão

Remover o crate `nexus-ui` e toda a stack egui/eframe do workspace:

- Workspace em `app/` fica com 4 crates: `nexus-core`, `nexus-storage`,
  `nexus-service` e `nexus-gpui`; o binário de produto é o `nexus-gpui`.
- `app/tools/package-linux.sh` compila e empacota `nexus-gpui`, instalado
  com o nome `nexus` (`/usr/bin/nexus` ou `~/.local/bin/nexus`).
- O CI perde `libegl1-mesa-dev`/`libgl1-mesa-dev` (exclusivas do
  eframe/glow); headers X11/Wayland do winit permanecem.

## Consequências

- **-18.885 linhas** de interface antiga e 101 pacotes a menos no
  `Cargo.lock` (stack egui/eframe/glow/glutin/wgpu/naga).
- Testes: 440 aprovados / 1 ignorado no workspace. A queda de 113 testes é
  exatamente a suíte do `nexus-ui` removido; core, storage, service e gpui
  não perderam testes (G20, loop 1).
- O pacote de release passa a ser gerado a partir do GPUI: tarball de
  ~14,7 MB, smoke de instalação limpa e abertura do binário empacotado
  aprovados no G20 loop 1 (BUG-G20-01 corrigido: o script ainda chamava o
  crate removido `nexus`).

## Riscos residuais aceitos

- Warnings de workspace deps não usadas (`image`, `winit`) no manifesto;
  limpeza recomendada, sem efeito no binário.
- Comentários históricos citando egui/`nexus-ui` em ~20 arquivos do GPUI:
  texto morto de paridade, sem efeito de compilação.
- Runner real do GitHub Actions e gestos físicos (cliques nos banners,
  fechar a janela, autosave em tempo real) seguem PENDENTE-AMBIENTE, com
  passos registrados nas evidências G19/G20.

## Referências

- ADR-0003 (decisão da troca), ADR-0001/0002 (fronteiras do workspace)
- Evidência G20: `docs/superpowers/plans/2026-12-12-gpui/evidencias/g20-f5-corte-egui-2026-12-15.md`
- Plano mestre: `docs/superpowers/plans/2026-12-12-gpui/00-plano-mestre-gpui.md`

# Spec F4 — Paridade GPUI (checklist do portão G2) + leitura limpa

**Data:** 2026-12-12
**Status:** RASCUNHO PARA JULGAMENTO DA QA NO PORTÃO G2 (parcial desta onda: esta
spec + a leitura limpa do §2.6). Não aprova a F4 inteira.
**Base:** master `28159a9` (aceite F3, `f47854d`) · veredito G3 em
`evidencias/g3-aceite-2026-12-12.md` · plano mestre `00-plano-mestre-gpui.md` §F4
**Decisões-mãe:** ADR-0003 (GPUI), spec-frontend GPUI (§3 contrato, §4 decisões),
spec-backend `nexus-service`, ressalva do G3 aceita pelo CTO nesta onda.

> Como usar: a QA julga o G2 item a item a partir do §2. Cada item registra
> **egui (arquivo/função) → GPUI hoje → gap → fatia proposta**. O §3 separa o que
> depende de contrato novo no Backend (só lista; **nada de backend nesta onda**).
> O §4 propõe ordem de implementação. Pendências de ambiente (gestos físicos,
> X11, IME CJK) continuam PENDENTE-AMBIENTE e não entram neste checklist como
> falha de paridade visual/programática.

## 1. Resumo executivo

| Área | egui tem | GPUI hoje (F3 + esta onda) | Estado |
|---|---|---|---|
| Welcome / abrir vault | Completo (`welcome.rs` + `browser.rs`) | Mínimo: campo de caminho, Abrir, Demonstração, erro | **Parcial** |
| Casca (top bar, rail, breadcrumb, status, toasts) | Completo (`ui/mod.rs`) | Sidebar fixa 260px + barra de abas + status mínima (`shell.rs`) | **Parcial** |
| Sidebar arquivos (busca, árvore, menu, DnD) | Completo (`sidebar.rs`) | Árvore estática expansível, sem busca/menu/DnD | **Parcial** |
| Painéis Search/Favoritos/Tags/Hoje/Tarefas/Outline | Completos (`sidebar.rs`, `search.rs`) | Ausentes | **Ausente** |
| Editor (editar) | Completo (`editor.rs`: find, gutter, code hl, wrap sel.) | F-01..F-07 do spike (wrap, IME, sel., undo, completion `[[`, tarefa) | **Parcial alto** |
| Leitura (Read) | Blocos limpos clicáveis (`reader_view`/`render_block`) | Blocos estilizados c/ sintaxe visível → **leitura limpa nesta onda** | **Parcial** |
| Grafo | Completo (`graph.rs`) | Ausente | **Ausente** |
| Palette de comandos | Completo (`palette.rs`) | Ausente (só completion `[[` no editor) | **Ausente** |
| Painel direito (props/backlinks) | Completo (`right.rs`) | Ausente | **Ausente** |
| Settings + temas | Completo (`settings_ui.rs`, `theme.rs`) | Tokens dark/light fixos por CLI/env; sem tela | **Parcial** |
| Diálogos (nova nota/pasta, renomear, lixeira…) | Completo (`dialogs.rs`) | Ausentes (fechar aba suja = “descartar?”) | **Ausente** |
| Conflito / recovery na UI | Banners completos (`editor.rs::banners`) | Erro tipado no save; sem banner/recuperação | **Parcial** |
| Arquivos (criar/mover/renomear/lixeira/daily) | Completo (`app.rs`) | Só abrir/fechar abas | **Ausente** |

Leitura da tabela: o **motor** (abrir/editar/salvar/desfazer/IME/highlight/
completion) está provado (F2/G1 + aceite F3). O gap da F4 é **casca e
superfície**: painéis, grafo, palette, settings, diálogos e operações de arquivo
— parte frontend-pura, parte dependente de contrato novo no `nexus-service` (§3).

## 2. Checklist tela a tela

Convenção de estado: `[x]` feito e provado · `[~]` parcial · `[ ]` ausente.
Cada item traz o critério mínimo para a QA marcar aprovado no G2.

### 2.1 Welcome, browser de pastas e entrada no vault

- **Egui:** `ui/welcome.rs::show` (Criar novo vault, Abrir pasta, Importar do
  Obsidian, vault de exemplo, recentes com esquecer, rodapé explicativo) +
  `ui/browser.rs::show`/`breadcrumb` (picker Open/Import/Create, caminho
  digitado, erro de leitura) + `app.rs::{open_vault,create_vault,open_browser,
  browser_confirm,remember_workspace}` e `settings.recent_vaults`.
- **GPUI hoje:** `[~]` `shell.rs::{RootView,make_workspace_for_path}` +
  `main.rs::parse_cli`: campo de caminho + “Abrir vault”, “Abrir demonstração”,
  erro “caminho não encontrado”, argumento `nexus-gpui <vault|nota.md>`
  (paridade com o egui). Sem picker, sem recentes, sem criar/importar.
- **Gap:** picker visual de pastas; criar vault (seed); importar Obsidian;
  recentes persistidos (nome, caminho, esquecer); abrir vault restaurando
  workspace salvo (ver §2.2); estados vazios/erro além de caminho inexistente.
- **Fatia proposta (F4.1):** Welcome completo reaproveitando `Vault::open`/
  `seed_new_vault` via contrato §3.7; picker simples primeiro (digitar caminho +
  recentes), picker gráfico depois se o GPUI expuser diálogo nativo.
- **Aceite G2:** capturas `--shot` Welcome (vazio, com recentes, erro) dark/light;
  abrir/criar/importar por clique e por caminho digitado; recente some ao esquecer.

### 2.2 Casca do workspace (top bar, rail, breadcrumb, status, toasts)

- **Egui:** `ui/mod.rs::{root,workspace,top_bar,search_launcher,breadcrumb_bar,
  far_rail,status_bar,toast}` — marca + busca central (abre palette/search),
  perfil “Pessoal” → Settings, indicador de save; trilhas vault→pasta→nota e
  toggle segmentado Edição|Leitura; rail direito de utilidades (Arquivos,
  Buscar, Nota de hoje, Assistente [toast “não disponível”], Config. da nota,
  Palette, Settings); status com contagens/horário/autosave; toast
  sucesso/erro/info com fade (respeita reduced-motion).
- **GPUI hoje:** `[~]` `shell.rs::WorkspaceView::render`: sidebar fixa, barra de
  abas (título, ● sujo, “descartar?”, ×, botão Ler/Editar), barra de estado
  mínima (título + `Saved/Dirty/Saving/Error` de `save_state_label()` via
  `poll_service_events`). Sem top bar, rail, breadcrumb, toasts, redimensionar.
- **Gap:** top bar inteira; breadcrumb navegável; toggle Edição|Leitura
  segmentado (hoje é botão único); rail de utilidades; larguras persisted
  (`left_width/right_width`, breakpoints `SIDEBAR_BREAKPOINT`/
  `RIGHT_BREAKPOINT`); contagens de palavras na status bar; toasts; restauração
  de workspace (última nota, expandidos, favoritos, recentes, painéis abertos,
  `WorkspaceState` em `nexus-storage/src/settings.rs`).
- **Fatia proposta (F4.2):** casca visual (top bar + breadcrumb + rail + status
  completa) só com estado local; persistência/restauração entra com §3.6.
- **Aceite G2:** capturas dark/light do workspace com tudo visível; breadcrumb
  clica e seleciona pasta; toggle segmentado troca o modo; status mostra
  contagens e os 4 estados de save; toast aparece em erro de save/conflicto.

### 2.3 Sidebar esquerda — Arquivos (busca, árvore, menu de contexto, DnD)

- **Egui:** `ui/sidebar.rs::{show_files,vault_header,sidebar_search,
  sidebar_footer,files_panel,filter_tree_rows,flatten_tree,tree_row,
  open_context_menu,apply_tree_drop,root_drop_zone,context_menu}` — coluna
  persistente independente do painel direito; busca filtra mantendo ancestrais;
  ações Nova nota/Pasta/Hoje/Reindexar; árvore com cache por revisão;
  seleção de pasta; menu de botão direito ancorado com clamp (Renomear,
  Duplicar, Mover…, Favoritar, Lixeira); drag-and-drop com destino destacado e
  zona-raiz; rodapé com nome/contagem, “Abrir outro Vault…” e “Lixeira…”.
- **GPUI hoje:** `[~]` `shell.rs::{flatten_tree,WorkspaceView::render}`: árvore
  recursiva com ▸/▾, clique abre nota/pasta, ativa destacada, rodapé
  “N notas · Armazenamento local”. Sem busca, sem ações, sem menu, sem DnD,
  sem largura ajustável/persistida. Decisão F3 mantida: **uma** sidebar só.
- **Gap:** todos os itens acima; é a maior tela da F4 em interação (menu/DnD já
  foram a frente mais longa do egui — ver onda “menu/DnD/bloco/highlight”).
- **Fatia proposta (F4.3):** (a) busca + ações + rodapé; (b) operações via
  contrato §3.3 + diálogos §2.11; (c) menu de contexto; (d) DnD. Nessa ordem.
- **Aceite G2:** capturas com busca filtrando; menu aberto (nota e pasta);
  durante o DnD com alvo destacado; criar/duplicar/mover/renomear/lixeira
  reflectidos na árvore **e** no disco.

### 2.4 Painéis de contexto (direita): Search, Favoritos, Tags, Hoje, Tarefas, Outline

Arquitetura do egui (importa para o desenho GPUI): a coluna esquerda é **sempre**
Arquivos (`show_files`); quem troca de conteúdo é o painel **direito**
(`ui/mod.rs::workspace`): `Connections|Files → right::show`, demais
`Sidebar::* → sidebar::show`, grafo aberto → `graph::show_inspector`. O enum é
`app.rs::Sidebar {Connections,Files,Search,Favorites,Tags,Today,Tasks,Outline}`
persistido por chave (`key/from_key`) no `WorkspaceState`.

- **Search — egui:** `ui/search.rs::show` (campo com foco compartilhando
  teclado com a lista, contagem, snippet/título/rel, ↑↓/Enter, estado
  “indexando”) + `app.rs::{note_search_query,run_search_now}` (debounce).
  **GPUI:** `[ ]`. **Gap:** tudo; depende de §3.1 (busca no serviço).
  **Fatia F4.4.** Aceite: digitar abre hit certo com Enter; #tag busca por tag.
- **Favoritos — egui:** `sidebar.rs::favorites_panel` (`app.rs::toggle_favorite/
  is_favorite`, lista persistida, estrela remove). **GPUI:** `[ ]`.
  **Fatia F4.4** (junto, precisa §3.6). Aceite: favoritar no menu (§2.3) lista aqui.
- **Tags — egui:** `sidebar.rs::tags_panel/tag_rows` (`index.all_tags()`,
  clique abre Search com `#tag`). **GPUI:** `[ ]`. **Fatia F4.4** (§3.1).
- **Hoje — egui:** `sidebar.rs::today_panel` (chave do dia, botão Nota de hoje,
  8 recentes navegáveis). **GPUI:** `[ ]`. **Fatia F4.4** (§3.3 daily + §3.6 recentes).
- **Tarefas — egui:** `sidebar.rs::tasks_panel/task_filter_controls` +
  `app.rs::{TaskItem,TaskFilter,filter_sort_tasks,refresh_tasks,toggle_task_any}`
  (filtros prioridade/projeto/prazo/mostrar-concluídas, ordenação
  prioridade→prazo→rel/linha com concluídas por último, toggle abre a nota na
  linha). **GPUI:** `[ ]` (só o checkbox clicável F-07 no editor).
  **Fatia F4.5** (§3.1 tarefas). Aceite: filtrar/ordenar igual ao egui; concluir
  pelo painel grava no disco.
- **Outline — egui:** `sidebar.rs::outline_panel/truncate_heading`
  (`index.headings`, salto para a linha, teclado). **GPUI:** `[ ]`.
  **Fatia F4.4** (§3.1 headings). Aceite: clicar salta no editor; nota sem
  títulos mostra o vazio correto.

### 2.5 Editor no modo Edição

- **Egui:** `ui/editor.rs::{show,tab_strip,editor_view,find_bar,banners}` +
  `ui/completion.rs` + `ui/code_highlight.rs::{tokenize,color_for,layout_job}`:
  abas com voltar/avançar (histórico), botão +; atalhos de formatação
  Ctrl+B/I/K (`wrap_selection`); completion `[[`/`#` com cache; gutter de
  linhas; highlight de código em fences por linguagem; find/replace na nota
  (contagem, anterior/próximo, substituir um/todos); sincronia de scroll
  leitura↔edição (`reader_sync`); banners de erro/conflito/externo/recovery.
- **GPUI hoje:** `[~]` alto — `editor/mod.rs` (F-01..F-07: wrap por linha
  lógica, scroll, cursor, seleção mouse/teclado, digitar/colar/apagar,
  undo/redo por deltas inversos via `apply_edit`, IME `EntityInputHandler`,
  highlight via adapter `highlight.rs`, completion `[[`, tarefa clicável) +
  dedup F3 (dono único do texto). **Faltam:** find/replace, gutter, highlight
  de código tokenizado (fence é só mono+fundo), atalhos Ctrl+B/I/K, histórico
  voltar/avançar, botão + de nova nota, sync de scroll com o Read, banners.
- **Gap extra de paridade fina:** fontes/tamanhos vêm de constante
  (`FONT_SIZE_PX=15`), não de Settings (§2.10); sem menu de contexto do editor.
- **Fatia proposta (F4.6):** find/replace (frontend puro sobre `Buffer`+
  `apply_replacement`); formatação Ctrl+B/I/K; gutter; code highlight reusando
  `nexus-ui/code_highlight` **como lógica portada** (não como dependência do
  egui — portar `tokenize/LangSpec` para o GPUI ou para o core, decisão §3.8);
  histórico e “+” com §2.11/§3.3.
- **Aceite G2:** capturas de find aberto, gutter numerando, fence colorida por
  linguagem; Ctrl+B/I/K envolvem a seleção; sem regressão nos 15 testes atuais
  do `nexus-gpui` (hoje 15; §2.6 adiciona os da leitura limpa).

### 2.6 Leitura (Read) — **leitura limpa entregue nesta onda**

- **Egui:** `ui/editor.rs::{reader_view,paint_reader_block,render_block,
  render_inline_aligned,render_span,render_image}` sobre
  `ReaderCache::blocks` (`nexus-service/editor_cache.rs`): blocos por tipo
  (Heading, Paragraph, Bullet/Ordered, Quote, Code com linguagem, Table, Rule,
  Frontmatter, Image→alt), spans inline já **limpos** (texto visível, estilo
  aplicado), links clicáveis (wiki resolve ou diálogo “criar”, URL externa,
  imagem como `[imagem: alt]`), tarefa clicável, linha de metadados (tags +
  data do disco), sincronia de viewport com o editor.
- **GPUI hoje (antes desta onda):** `[~]` F3: mesmo `ReaderCache`, mas o texto
  moldado era o **fonte cru** com estilo por cima — `**negrito**`, `[link](url)`,
  `[[nota]]`, `# Título` visíveis (ressalva do G3).
- **Esta onda (entrega):** `[x]` projeção de leitura em
  `editor/read_clean.rs`: por linha lógica, remove os marcadores mantendo o
  estilo (negrito/itálico/código sem `**`/`*`/`` ` ``; `[texto](url)`→`texto`;
  `[[nota]]`→`nota`; `# Título`→`Título` sem o `# `; `> ` cede lugar ao fundo
  de citação já existente). **Sem mutar o texto** (projeção só no prepaint/
  shaping), sem tocar save/undo; alternar preserva cursor/seleção porque o
  `Buffer` não muda (o código de edição já é bloqueado em read-mode).
  Fence de código **não** é apagada (conteúdo opaco, como no highlight do core).
- **Gap restante vs egui:** links ainda não clicáveis no Read; sem
  metadados (tags/data); sem gutter de blocos/tabelas/imagens como blocos
  próprios; sem sync de scroll leitura↔edição; tamanho de leitura fixo.
  Decisão registrada: a projeção é **por linha** (não por bloco do
  `ReaderCache`) porque o shaping do GPUI é por linha lógica — por isso título
  multilinha de parágrafo etc. seguem o parser de linha (§3.8 discute a
  alternativa via `InlineSpan` do `ReaderCache`).
- **Fatia proposta (F4.7):** links clicáveis + metadados (precisa §3.1/§3.5);
  tabelas/imagens como no egui; sync de scroll.
- **Aceite G2 (desta onda):** capturas `--shot --read` dark/light **sem sintaxe
  visível** e `--shot` edição **com sintaxe** (mesma nota); testes dos spans
  ocultos + preservação texto/cursor (ver relatório da onda).

### 2.7 Grafo

- **Egui:** `ui/graph.rs::{prepare,show,show_inspector,sidebar,canvas,
  rebuild,relax,visible_nodes,suggestions,zoom_overlay,fit}` + `GraphState`
  (assinatura por índice, layout por força relax, zoom/pan/clique/hover,
  filtros por tag/pasta/órfãs, foco local/global, agrupar por pasta, mostrar
  tags, sugestões por tags em comum (≤250 notas), inspetor lateral).
  Atalho Ctrl+G, abre no lugar do editor (`graph_open`).
- **GPUI hoje:** `[ ]` nada.
- **Gap:** tudo (renderização de canvas é a parte nova; dados dependem de §3.2).
- **Fatia proposta (F4.8, depois dos painéis):** dados primeiro como lista
  (§2.4/§2.9 provam o contrato), canvas com nós/arestas/zoom depois.
- **Aceite G2:** captura do grafo com a nota ativa destacada; clique abre a
  nota; filtros escondem nós; zoom cabe na tela (`fit`).

### 2.8 Palette de comandos (Ctrl+P/Ctrl+K)

- **Egui:** `ui/palette.rs::{show,build_rows,select_notes,apply}` + cache por
  revisão: 3 abas (Notas/Ações/Links, Tab/Shift+Tab), 17 comandos
  (`app.rs::Command` + tabela `COMMANDS`), notas do índice (cap 60 candidatos,
  12 exibidas), links de saída/backlinks sem duplicar, ↑↓/Enter/Esc, backdrop.
- **GPUI hoje:** `[ ]` (a completion do editor é outro popup, F-06).
- **Gap:** tudo; comandos que já existem no GPUI (Salvar, Ler/Editar) plugam
  direto; o resto depende de §3.3/§4 (nova nota, hoje, reindexar, temas…).
- **Fatia proposta (F4.9, junto de §2.11):** palette com abas e teclado; lista
  de comandos espelha `palette::COMMANDS` exatamente.
- **Aceite G2:** abrir com Ctrl+P e Ctrl+K (sem foco no editor), filtrar, trocar
  de aba, executar cada comando da tabela.

### 2.9 Painel direito — Propriedades e Conexões

- **Egui:** `ui/right.rs::show` (propriedades do frontmatter editáveis sobre o
  texto vivo — `app.rs::edit_frontmatter_property` valida chave/valor/duplicata;
  tags/contagens do índice; backlinks com contexto; links de saída resolvidos
  vs quebrados com “criar”; relacionadas por tags em comum; órfãs globais;
  atalho “Abrir no Graph →”), alimentado por `app.rs::{refresh_connections,
  Connections}` calculado do índice.
- **GPUI hoje:** `[ ]`.
- **Gap:** tudo; dados (§3.1/§3.4) e edição de propriedade (pode ser frontend
  via `apply_edit` sobre o texto da aba, como o egui faz sobre o vivo).
- **Fatia proposta (F4.10, depois de §2.4):** Conexões (só leitura) → Propriedades
  (edição) → criar link quebrado (§2.11 diálogo Link).
- **Aceite G2:** captura com as 4 seções; editar/remove propriedade grava no
  arquivo; backlink clica e abre; link quebrado oferece criar.

### 2.10 Settings e temas

- **Egui:** `ui/settings_ui.rs::{show,settings_appearance,settings_editor,
  settings_general,folder_field}` + `theme.rs::{Palette::new,ACCENTS,tokens,
  install_fonts,apply,build_style,prefers_reduced_motion}` +
  `nexus-storage/settings.rs::Settings` (tema, acento, `font_size`,
  `reading_size`, `autosave_ms`, `last_vault`, `recent_vaults`, `vaults{}`,
  `daily_folder`, `templates_folder`, `daily_template`; persistência atômica
  em `settings.json` fora do vault): Aparência (Escuro/Claro, 4 acentos,
  fonte da interface), Editor (fonte de leitura, autosave ms), Geral (vault
  atual, pastas Diário/Templates validadas como segmento único). Fontes
  embarcadas e `font_scale`; reduced-motion por env (`NEXUS_*`)/KDE.
- **GPUI hoje:** `[~]` `theme.rs`: valores dos tokens dark/light e acento
  Violeta **fixos**, tema por `--theme`/`NEXUS_GPUI_THEME` (padrão dark),
  fontes embarcadas registradas em `main.rs::load_fonts`. Sem tela, sem
  persistência, sem acentos alternativos, sem tamanhos configuráveis.
- **Gap:** tela de Settings (3 abas); ler/gravar `Settings` (contrato §3.6);
  aplicar acento/tamanhos ao vivo (re-shape do editor); reduced-motion;
  contraste AA por acento (a tabela do egui `readable_text` — portar a regra,
  não copiar cor a cor sem teste).
- **Fatia proposta (F4.11):** Settings de Appearance+Editor primeiro (só
  frontend + persistência §3.6); Geral quando §3.3 (pastas) estiver pronto.
- **Aceite G2:** capturar Settings nas 3 abas; trocar tema/acento/fonte muda a
  janela sem reiniciar e sobrevive ao reinício; pasta inválida é rejeitada.

### 2.11 Diálogos e formulários

- **Egui:** `ui/dialogs.rs::show` para `app.rs::Dialog {Rename,NewFolder,
  NewNote{template},Trash,TrashBin,Move,Link}` (campo de texto, confirmação,
  lista da lixeira com restaurar/apagar definitivo) + `app.rs::{create_note,
  create_note_from_template,discovered_templates,create_folder,rename_item,
  duplicate_item,move_item,trash_item,restore_trash_item,purge_trash_item}`
  (colisões sufixam número; template expande título/data da daily).
- **GPUI hoje:** `[ ]` (fechar aba suja usa confirmação por 2º clique).
- **Gap:** tudo; depende de §3.3. Picker de pasta do Welcome é §2.1.
- **Fatia proposta (F4.3/F4.9 junto):** um componente de diálogo GPUI reusável
  (campo + erro + confirmar/cancelar/ESC) e os 7 tipos sobre ele.
- **Aceite G2:** cada diálogo abre do seu gatilho (menu/atalho/palette), valida,
  cancela sem efeito, confirma com efeito no disco — capturas dos 7.

### 2.12 Conflito externo, recovery e salvamento

- **Egui:** `ui/editor.rs::banners` (erro de save com retry; conflito com
  “Manter minha versão / Usar versão do disco / Fazer merge”; mudança externa
  com carregar/manter; recovery com restaurar/descartar) +
  `app.rs::{resolve_conflict,load_external,keep_external,check_recovery,
  restore_recovery,discard_recovery,write_recovery,check_external_changes,
  SaveWorker/poll_saves,flush_dirty}` (autosave com debounce, save em worker,
  journal de recovery em `.nexus/`).
- **GPUI hoje:** `[~]` save síncrono pelo serviço com `ConflictDetected`
  (nunca sobrescreve) virando `Error:` na status bar; `poll_events` mínimo
  (`SaveFinished`, `ExternalChangeDetected`). Sem autosave, sem banner, sem
  recovery, sem merge.
- **Gap:** tudo acima menos o núcleo (que está certo e testado no serviço).
- **Fatia proposta (F4.12, por último — mexe no contrato §3.5):** banner de
  conflito/externo reaproveitando o erro tipado; recovery exige journal no
  serviço (escrita periódica do rascunho sujo) — não improvisar no frontend.
- **Aceite G2:** cenários com arquivo alterado por fora durante a edição
  (banner, três escolhas sem perda), recovery após “crash” simulado, autosave
  no intervalo configurado.

### 2.13 Atalhos globais (referência de paridade)

Egui (`app.rs::handle_shortcuts` + `palette::COMMANDS`): Ctrl+S salvar,
Ctrl+N nova nota, Ctrl+Shift+D hoje, Ctrl+F buscar (ou find no editor),
Ctrl+K/Ctrl+P palette, Ctrl+E ler/editar, Ctrl+W fechar aba, Ctrl+, settings,
Ctrl+Shift+R reindexar, Ctrl+Shift+O outline, Ctrl+Tab próxima,[Alt+←/→]
histórico, Ctrl+/ sidebar, Ctrl+\ painel direito, Ctrl+G grafo, Ctrl+1..9 por
aba; no editor Ctrl+B/I/K formatação, Ctrl+H substituir. **GPUI hoje:** só os
do editor (`editor::key_bindings`, incl. Ctrl+E/S) + Ctrl+Q sair. Cada atalho
novo entra junto da sua fatia (§4) — esta lista é o checklist da QA para §2.2/§2.8.

### 2.14 Acessibilidade, movimento e responsivo

- **Egui:** `widgets.rs::{ListNav,list_row_focused,focus_ring,ensure_visible_
  virtual}` (navegação ↑↓/Home/End em todas as listas, anel de foco),
  `theme.rs::prefers_reduced_motion/apply_reduced_motion` (env/KDE desligam
  animações e o fade do toast), breakpoints de largura que escondem painéis.
- **GPUI hoje:** `[ ]`/`[~]` — foco de teclado só no editor; listas existentes
  (árvore, abas) são clique-only; sem reduced-motion; janela fixa 1120×760.
- **Fatia:** `ListNav` equivalente GPUI reutilizável (entra em §2.4); anel de
  foco nos componentes §2.2. Aceite: navegar Favoritos/Tags/Tarefas só no
  teclado, com foco visível nas capturas.

### 2.15 Ícones e widgets compartilhados

- **Egui:** `icons.rs` (desenho vetorial próprio com cache por ícone/cor/
  tamanho) + `ui/widgets.rs` (botões primary/ghost/subtle/danger, chips, empty/
  loading states, kbd, list rows…).
- **GPUI hoje:** `[ ]` — glifos de texto (`▸▾●×`) e nenhum sistema de ícones.
- **Fatia:** portar o conjunto usado pelas telas acima como SVG/`gpui` paths
  num módulo `icons.rs` do GPUI (nomes espelham `Icon`), e um `widgets.rs`
  mínimo (botões, empty state, list row, focus ring) antes de §2.4.
  Aceite: nenhuma tela nova usa glifo improvisado onde o egui tem ícone.

## 3. Contratos de Backend necessários (NÃO implementar nesta onda)

Regras que valem para todos: **bytes** em todo offset (adendo F2 — o egui usa
chars em partes como find/recovery; o serviço converte na fronteira), erros
tipados estendendo `ServiceError` (nunca `String` solta nova), resultados
com **assinatura/revisão** barata para o frontend cachear linhas como já faz
com `ReaderCache` (digest) e o egui fazia (`index_dirty_at`), e limites
explícitos (`limit`) onde a lista pode crescer (busca, grafo, palette).

### 3.1 Índice consultável (busca, tags, tarefas, headings, contagens)

Hoje o `EditorService` expõe só `open_note/open_note_at/save/poll_events/vault()`
(`service.rs:261-341`) e o GPUI monta um índice **falso** só para completion
(`shell.rs::completion_index`, sem conteúdo/tags/links). O `nexus-storage`
já tem tudo (`Index::{search,all_tags,backlinks,outgoing,orphans,get}`,
`IndexedNote{tags,headings,words,chars,tasks}`, `IndexedTask`) — falta subir
para o serviço, com o índice real (build/persistência SQLite já existem).
Proposta:

```rust
impl EditorService {
    fn search(&mut self, query: &str, limit: usize) -> Result<Vec<SearchHit>, ServiceError>;
    fn note_meta(&self, rel: &str) -> Option<NoteMeta>; // tags, headings, words, chars, mtime
    fn tags(&self) -> Vec<(String, usize)>;              // all_tags()
    fn tasks(&self, filter: &TaskFilter) -> Result<TaskPage, ServiceError>; // ver abaixo
    fn index_state(&self) -> IndexState;                 // Ready|Building{done,total}, revision: u64
}
pub struct TaskFilter { priority: Option<u8>, project: Option<String>,
    due: DueFilter, show_done: bool, today: String }    // espelha app.rs::TaskFilter
```

### 3.2 Grafo e conexões

```rust
fn connections(&self, rel: &str) -> Result<Connections, ServiceError>;
// { backlinks: Vec<Backlink>, outgoing: Vec<(String, Option<String>)>, related: Vec<(String, usize)> }
fn graph_snapshot(&self, limit: usize) -> Result<GraphSnapshot, ServiceError>;
// { signature: u64, nodes: Vec<GraphNode{rel,title,tags,orphan}>,
//   edges: Vec<(String,String)>, truncated: bool }
fn orphans(&self) -> Vec<String>;
```

`signature` troca quando índice muda (o egui já assina assim em
`graph.rs::signature`); sugestões por tags em comum podem ficar no frontend
sobre o snapshot, como no egui.

### 3.3 Operações de vault e de arquivo

Hoje mutáveis só via `Vault` cru (o serviço só dá `vault() -> &Vault`, sem
`&mut`). Proposta — espelhar `vault.rs` + `app.rs`, devolvendo o `rel` criado/
afetado e topando colisões do lado do serviço:

```rust
fn create_vault(&self, parent: &Path, name: &str) -> Result<PathBuf, ServiceError>;
fn create_note(&mut self, parent: &str, name: &str, template: Option<&str>) -> Result<String, ServiceError>;
fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, ServiceError>;
fn rename_item(&mut self, rel: &str, new_name: &str) -> Result<String, ServiceError>; // novo rel
fn duplicate_item(&mut self, rel: &str) -> Result<String, ServiceError>;
fn move_item(&mut self, rel: &str, destination: &str) -> Result<String, ServiceError>;
fn trash_item(&mut self, rel: &str) -> Result<(), ServiceError>;
fn trash_entries(&self) -> Result<Vec<TrashEntry>, ServiceError>;
fn restore_trash(&mut self, trash_name: &str) -> Result<String, ServiceError>;
fn purge_trash(&mut self, trash_name: &str) -> Result<(), ServiceError>;
fn open_daily(&mut self, on: Option<&str>) -> Result<String, ServiceError>; // respeita daily_folder/template das Settings
fn templates(&self) -> Vec<(String, String)>;                               // rel, rótulo
fn create_link_note(&mut self, target: &str, from: &str) -> Result<String, ServiceError>; // diálogo Link
fn resolve_link(&self, target: &str, from_rel: &str) -> Option<String>;
```

Regra herdada do egui: renomear/mover/lixeira **re-enfileira abas sujas** e
cancela saves pendentes do rel (`cancel_pending_saves`) — o contrato precisa
dizer quem faz isso (serviço emite evento §3.5 ou o frontend fecha/reabre).

### 3.4 Propriedades do frontmatter

A edição pode ser frontend (o egui edita o texto vivo via
`app.rs::edit_frontmatter_property` + `markdown::{parse_frontmatter,
is_valid_key,is_valid_value}`), **desde que** passe por `apply_edit` (delta)
como qualquer edição. Se o Backend preferir dono no serviço, a alternativa é
`edit_property(&mut self, rel, key, value) -> Result<EditOutcome, ServiceError>`
com a mesma validação — decidir **antes** da fatia §2.9 para não ter dois donos.

### 3.5 Eventos, save/autosave, conflito e recovery

Hoje `ServiceEvent` só tem `SaveFinished`/`ExternalChangeDetected`. Proposta:

```rust
pub enum ServiceEvent {
    SaveFinished { rel: String, success: bool, error: Option<String> },
    ExternalChangeDetected { rel: String },
    IndexStateChanged { state: IndexState },        // §3.1: pronto/progresso
    VaultChanged { rel: String },                   // criou/moveu/apagou fora da aba ativa
    RecoveryAvailable { rel: String },               // journal encontrado na abertura
}
fn save_async(&mut self, rel: &str, text: &str, base_text: &str) -> Result<(), ServiceError>; // fila+worker, como o SaveWorker do egui
fn flush(&mut self) -> Vec<(String, Result<(), ServiceError>)>;  // antes de sair/fechar aba
fn resolve_conflict(&mut self, rel: &str, choice: ResolutionChoice, local: &str) -> Result<String, ServiceError>; // Local|External|Merged → texto resultante
fn check_recovery(&self, rel: &str) -> Option<String>;
fn discard_recovery(&mut self, rel: &str) -> Result<(), ServiceError>;
```

E o dono do journal de recovery (escrita quando sujo + limpeza no save) —
sugestão: serviço, disparado por `save`/tick do frontend; detalhar na spec do
Backend antes de §2.12.

### 3.6 Settings e estado de workspace

```rust
fn load_settings() -> Settings;                     // nexus-storage::Settings::load (já existe)
fn save_settings(&self, s: &Settings) -> Result<(), ServiceError>;
fn workspace_state(&self, vault_root: &Path) -> WorkspaceState;   // favoritos, recentes, expandidos, painéis
fn remember_workspace(&mut self, vault_root: &Path, state: &WorkspaceState) -> Result<(), ServiceError>;
fn toggle_favorite(&mut self, rel: &str) -> Vec<String>;          // lista nova, persistida
fn recent_notes(&self) -> Vec<String>;  fn push_recent(&mut self, rel: &str);
```

Sem isto, Welcome (§2.1) e a restauração de §2.2 ficam só em memória.

### 3.7 Abertura de vault (Welcome)

`create_vault` em §3.3 + `open_vault(root) -> EditorService` (hoje
`EditorService::new(Vault::open(root)?)` no frontend) e importação Obsidian
(hoje o egui só abre a pasta como está e reconhece `.obsidian` — confirmar se
o GPUI precisa de mais que isso; se não, §3.3 basta).

### 3.8 Decisões de fronteira a registrar (Backend+Frontend)

1. **Índice real no serviço** substitui o `completion_index` falso do shell:
   quem dispara build/persistência (SQLite) e quem assina progresso (§3.1/§3.5).
2. **Code highlight por linguagem** (`nexus-ui/ui/code_highlight.rs`): portar
   o tokenizer para `nexus-core` (reusável e testável) ou para o adapter do
   GPUI? Recomendação: core, com a mesma suíte de testes do egui.
3. **Leitura limpa por `InlineSpan` vs por linha:** esta onda fez por linha
   (shaping por linha lógica). Se §2.6 avançar para blocos (tabelas, imagens),
   o `ReaderCache::spans` já devolve spans limpos com `LinkTarget` — aí o
   shaping passa a ser por bloco e esta projeção vira só o caso simples.
4. **Offsets:** contrato em bytes; tarefas/headings vêm por **linha** (usize)
   do índice — a conversão linha→byte é do frontend (ele tem o texto).
5. `open_note_at` (temporário do spike): aposentar quando a casca abrir só por
   vault (§2.1) — registrar a remoção na F5, não agora.

## 4. Ordem de implementação sugerida (F4)

Ordem pensada para nunca bloquear o frontend puro atrás do contrato, mas
também nunca construir tela sobre dado falso:

| # | Fatia | Depende de | § |
|---|---|---|---|
| 1 | Leitura limpa (esta onda) | — (só GPUI) | 2.6 |
| 2 | Widgets/ícones mínimos + ListNav do GPUI | — | 2.14/2.15 |
| 3 | Contrato §3.1+§3.2 (índice/conexões no serviço) | Backend | 2.4, 2.9 |
| 4 | Painéis Search/Tags/Hoje/Outline/Favoritos + Conexões leitura | 2,3 (+§3.6 favoritos/recentes) | 2.4, 2.9 |
| 5 | Contrato §3.3+§3.6 (arquivos, settings, workspace) | Backend | 2.1, 2.3, 2.11 |
| 6 | Welcome completo + casca (top bar, breadcrumb, rail, status, toasts) | 5 | 2.1, 2.2 |
| 7 | Sidebar Arquivos completa (busca, ações, menu, DnD) + diálogos | 5,6 | 2.3, 2.11 |
| 8 | Tarefas (painel) | 3 | 2.4 |
| 9 | Find/replace, formatação, gutter, code highlight no editor | §3.8.2 | 2.5 |
| 10 | Palette de comandos | 5,6 | 2.8, 2.13 |
| 11 | Settings + temas aplicados | 5 | 2.10 |
| 12 | Grafo (dados → canvas) | 3 (snapshot) | 2.7 |
| 13 | Propriedades editáveis + criar link quebrado | §3.4 decidido | 2.9 |
| 14 | Read completo (links clicáveis, metadados, tabelas/imagens, sync scroll) | 3 | 2.6 |
| 15 | Conflito/recovery/autosave na UI | §3.5 | 2.12 |

Cada fatia fecha com: testes novos no `nexus-gpui`, capturas `--shot` dark/light
da tela, e os 4 gates verdes. O portão G2 julga o conjunto; fatias 12–15 podem
ser aprovadas em rodada própria se o CTO-QA preferir (a spec não muda).

## 5. Fora de escopo

- **F5:** remover o egui/`nexus-ui`, pacote e CI (§F5 do plano mestre).
  Até lá o egui é a referência viva de paridade — não tocar nele.
- Assistente/IA (o egui só mostra toast “não disponível”): continua fora.
- Qualquer mudança em `nexus-service/core/storage` nesta onda (só leitura para
  mapear; contratos novos são do Backend, §3).

## 6. Riscos registrados para a QA acompanhar no G2

1. **Char vs byte:** o egui mede find/recovery em chars; GPUI/serviço em bytes.
   Toda fatia com seleção (find, outline→linha, tarefas→linha) precisa de
   teste com emoji/CJK na fronteira, como no G0.
2. **Menu/DnD:** já foram a parte mais longa do egui (duas ondas com captura
   obrigatória). Reservar folga em §2.3; não prometer junto das outras fatias.
3. **Grafo grande:** `relax` sobre vaults grandes + snapshot completo pode
   estourar frame — o `limit`/truncamento de §3.2 é parte do contrato.
4. **Settings ao vivo:** trocar fonte/acento sem reabrir exige re-shape do
   editor inteiro; medir com a fixture de 120k linhas antes de aprovar §2.10.
5. **Ambiente:** gestos físicos, X11 e IME CJK seguem pendentes (§2, cabeçalho)
   — o G2 pode aprovar paridade programática/visual com essa ressalva, como
   no G3, mas não deve dar esses itens como verificados.

//! `nexus-gpui` — frontend GPUI do NEXUS (ADR-0003).
//!
//! F2: spike do editor. F3: casca P0 mínima (Welcome + workspace com
//! sidebar/abas/estado, modo leitura).
//!
//! Uso: `nexus-gpui [caminho] [--bench] [--quit-after-ms=N] [--theme=dark|light] [--read] [--shot <png>] [--demo-widgets] [--panels] [--panel=tags|outline|connections|favorites|today|tasks] [--search=<query>] [--search-modal=<query>] [--trash-modal] [--inspector-menu] [--tasks-done] [--tasks-project=<nome>] [--tasks-priority=<all|high|medium|low|none>] [--palette=<notes|actions|links>] [--palette-query=<texto>] [--settings=<appearance|editor|general>] [--settings-accent=<0-3>] [--graph] [--graph-rail] [--graph-panel] [--assistant] [--graph-large] [--graph-orphans] [--session=conflict|external|recovery|save-error]`
//! - Sem caminho, abre o Welcome (ou a demo, com `--bench`).
//! - Caminho para pasta abre o vault; para arquivo `.md`, o vault da pasta
//!   pai com a nota aberta em aba (igual ao `nexus <vault>` do egui).
//! - `--bench`: digita 20 caracteres no fim da aba ativa e sai (medição F-08).
//! - `--shot <png>`: após o primeiro frame, captura a janela e sai. No Linux
//!   do pin atual o GPUI não expõe leitura de volta da janela ao app, então
//!   a captura usa o compositor Wayland (`grim`) quando disponível —
//!   ferramenta de smoke visual, como o `--screenshot` do egui.
//! - Métricas de frame/edição em stderr com `NEXUS_GPUI_METRICS=1` (ou `--bench`).

mod dialog;
mod editor;
mod graph_layout;
// Conjunto mínimo da F4 fatia 2: ícones/widgets/ListNav para os painéis da
// fatia 4 — parte ainda sem consumidor fora dos testes (mesmo espírito do
// #[allow(dead_code)] do icons.rs do egui).
#[allow(dead_code)]
mod icons;
#[allow(dead_code)]
mod list_nav;
mod palette;
mod panels;
mod properties;
mod session_ui;
mod settings;
mod shell;
mod theme;
mod tree_drag;
#[allow(dead_code)]
mod widgets;

use gpui::prelude::*;
use gpui::{px, size, App, Bounds, KeyBinding, Window, WindowBounds, WindowOptions};
use gpui_platform::application;
use shell::{RootView, ScreenKind};
use std::borrow::Cow;
use std::path::PathBuf;
use std::time::Duration;

gpui::actions!(nexus_gpui_main, [QuitBinding]);

const GPUI_REV: &str = "66c3bc717f3930b216031296cecaadd5b5f78767";
// Pinado em 2026-12-12 (ver Cargo.toml). Mantido aqui só como registro legível.

fn load_fonts(cx: &App) -> bool {
    // app/assets/fonts — caminho real no workspace (a spec dizia nexus-ui/...).
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Italic.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/SourceSerif4-Regular.ttf").as_slice()),
    ];
    match cx.text_system().add_fonts(fonts) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("nexus-gpui: falha ao registrar fontes embutidas: {e}");
            false
        }
    }
}

struct Cli {
    positional: Option<PathBuf>,
    bench: bool,
    quit_after_ms: Option<u64>,
    /// Tema explícito (flag/env); `None` = vale o salvo nas Settings.
    theme_name: Option<String>,
    shot: Option<PathBuf>,
    read: bool,
    demo_widgets: bool,
    panels: bool,
    panel_kind: Option<panels::PanelKind>,
    search_seed: Option<String>,
    search_modal_seed: Option<String>,
    dialog_kind: Option<String>,
    ctx_menu_demo: bool,
    tasks_show_done: bool,
    tasks_project_seed: Option<String>,
    tasks_priority_seed: Option<String>,
    drag_demo: bool,
    palette_tab: Option<palette::PaletteTab>,
    palette_query: Option<String>,
    settings_tab: Option<settings::SettingsTab>,
    settings_accent: Option<usize>,
    graph_demo: bool,
    graph_rail_demo: bool,
    graph_panel_demo: bool,
    assistant_demo: bool,
    graph_large: bool,
    graph_orphans: bool,
    session_demo: Option<shell::SessionDemoKind>,
    trash_modal_demo: bool,
    inspector_menu_demo: bool,
}

fn parse_cli() -> Cli {
    let mut positional: Option<PathBuf> = None;
    let mut bench = false;
    let mut quit_after_ms = None;
    // Tema explícito só quando o env existe (precedência da fatia 10: a
    // flag/env é ferramenta dev e vence a sessão salva; sem ela, vale o
    // `theme` persistido nas Settings).
    let mut theme_name = std::env::var("NEXUS_GPUI_THEME").ok();
    let mut shot: Option<PathBuf> = None;
    let mut read = false;
    let mut demo_widgets = false;
    let mut panels_flag = false;
    let mut panel_kind: Option<panels::PanelKind> = None;
    let mut search_seed: Option<String> = None;
    let mut search_modal_seed: Option<String> = None;
    let mut dialog_kind: Option<String> = None;
    let mut ctx_menu_demo = false;
    let mut tasks_show_done = false;
    let mut tasks_project_seed: Option<String> = None;
    let mut tasks_priority_seed: Option<String> = None;
    let mut drag_demo = false;
    let mut palette_tab: Option<palette::PaletteTab> = None;
    let mut palette_query: Option<String> = None;
    let mut settings_tab: Option<settings::SettingsTab> = None;
    let mut settings_accent: Option<usize> = None;
    let mut graph_demo = false;
    let mut graph_rail_demo = false;
    let mut graph_panel_demo = false;
    let mut assistant_demo = false;
    let mut graph_large = false;
    let mut graph_orphans = false;
    let mut session_demo: Option<shell::SessionDemoKind> = None;
    let mut trash_modal_demo = false;
    let mut inspector_menu_demo = false;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--bench" {
            bench = true;
        } else if arg == "--demo-widgets" {
            // Dev/smoke (F4 fatia 2): painel de exemplo de widgets/ListNav
            // com dados locais sobre o vault de demonstração. Não é tela
            // de produto — serve para captura --shot pelos testes/QA.
            demo_widgets = true;
        } else if arg == "--panels" {
            // F4 fatia 4a: painéis reais sobre o índice do serviço. Sem
            // caminho, abre o vault determinístico de demonstração dos
            // painéis (receitas.md ativa) — smoke via --shot.
            panels_flag = true;
        } else if let Some(v) = arg.strip_prefix("--panel=") {
            panel_kind = panels::PanelKind::from_name(v);
        } else if arg == "--trash-modal" {
            // Dev/smoke (inspetor v3): modal da lixeira aberto com itens
            // semeados no vault demo, para a captura --shot.
            trash_modal_demo = true;
        } else if arg == "--inspector-menu" {
            // Dev/smoke (inspetor v3): menu de opções do cabeçalho do
            // inspetor aberto sobre o vault demo, para a captura --shot.
            inspector_menu_demo = true;
        } else if let Some(v) = arg.strip_prefix("--search-modal=") {
            // Dev/smoke: modal de busca (busca única) aberto com a query
            // semeada (vazia = estado inicial) para a captura --shot.
            search_modal_seed = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--search=") {
            search_seed = Some(v.to_string());
        } else if arg == "--tasks-done" {
            // Dev/smoke (F4 fatia 7): painel de Tarefas já com o filtro
            // "mostrar concluídas" ligado para a captura --shot.
            tasks_show_done = true;
        } else if let Some(v) = arg.strip_prefix("--tasks-project=") {
            // Dev/smoke (fatia 7): filtro de projeto já aplicado na captura.
            tasks_project_seed = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--tasks-priority=") {
            // Dev/smoke (fatia 7): filtro de prioridade já aplicado na captura.
            tasks_priority_seed = Some(v.to_string());
        } else if arg == "--drag-demo" {
            // Dev/smoke (DnD §2.3): árvore já com arraste em curso sobre alvo
            // válido, para a captura --shot mostrar o destaque sem gesto.
            drag_demo = true;
        } else if let Some(v) = arg.strip_prefix("--palette=") {
            // Dev/smoke (fatia 9): palette aberta na aba pedida para --shot.
            palette_tab = palette::PaletteTab::from_name(v);
        } else if let Some(v) = arg.strip_prefix("--palette-query=") {
            palette_query = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--settings=") {
            // Dev/smoke (fatia 10): tela de Settings aberta na aba pedida.
            settings_tab = settings::SettingsTab::from_name(v);
        } else if arg == "--graph" {
            // Dev/smoke (fatia 11): grafo aberto sobre o vault dos painéis.
            graph_demo = true;
        } else if arg == "--graph-rail" {
            // Dev/smoke (sidebar v2.1): grafo pelo rail em Global, com
            // o painel direito aberto como numa sessão real.
            graph_rail_demo = true;
        } else if arg == "--graph-panel" {
            // Dev/smoke (sidebar v2.1): grafo pelo Ver Graph do painel
            // Conexões, em foco local na nota ativa.
            graph_panel_demo = true;
        } else if arg == "--assistant" {
            // Dev/smoke (sidebar v2): assistente central aberto.
            assistant_demo = true;
        } else if arg == "--graph-large" {
            // Dev/smoke (fatia 11): grafo sobre o vault sintético grande
            // (640 notas; bench de prepaint com NEXUS_GPUI_METRICS=1).
            graph_large = true;
            graph_demo = true;
        } else if arg == "--graph-orphans" {
            // Dev/smoke (fatia 11): captura do grafo com o filtro Só
            // órfãs já aplicado.
            graph_orphans = true;
            graph_demo = true;
        } else if let Some(v) = arg.strip_prefix("--session=") {
            // Dev/smoke (fatia 15): banner de sessão semeado sobre o vault
            // demo dos painéis para a captura --shot.
            session_demo = shell::SessionDemoKind::from_name(v);
        } else if let Some(v) = arg.strip_prefix("--settings-accent=") {
            // Dev/smoke (fatia 10): acento inicial da captura, sem persistir.
            settings_accent = v.parse().ok();
        } else if let Some(v) = arg.strip_prefix("--dialog=") {
            // Dev/smoke (F4 fatia 6): abre um diálogo sobre o vault demo
            // para captura --shot (new-note|new-folder|rename|trash|move).
            // "link" (fatia 12): diálogo Link sobre [[rascunho]] quebrado.
            dialog_kind = Some(v.to_string());
        } else if arg == "--ctx-menu" {
            // Dev/smoke (F4 fatia 6): menu de contexto aberto para --shot.
            ctx_menu_demo = true;
        } else if arg == "--read" {
            read = true;
        } else if arg == "--shot" {
            if let Some(next) = args.get(i + 1) {
                shot = Some(PathBuf::from(next));
                i += 1;
            }
        } else if let Some(v) = arg.strip_prefix("--shot=") {
            shot = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--quit-after-ms=") {
            quit_after_ms = v.parse().ok();
        } else if let Some(v) = arg.strip_prefix("--theme=") {
            theme_name = Some(v.to_string());
        } else if !arg.starts_with("--") && positional.is_none() {
            positional = Some(PathBuf::from(arg));
        }
        i += 1;
    }
    Cli {
        positional,
        bench,
        quit_after_ms,
        theme_name,
        shot,
        read,
        demo_widgets,
        panels: panels_flag,
        panel_kind,
        search_seed,
        search_modal_seed,
        dialog_kind,
        ctx_menu_demo,
        tasks_show_done,
        tasks_project_seed,
        tasks_priority_seed,
        drag_demo,
        palette_tab,
        palette_query,
        settings_tab,
        settings_accent,
        graph_demo,
        graph_rail_demo,
        graph_panel_demo,
        assistant_demo,
        graph_large,
        graph_orphans,
        session_demo,
        trash_modal_demo,
        inspector_menu_demo,
    }
}

fn main() {
    let args = parse_cli();
    let started = std::time::Instant::now();
    let metrics_enabled = args.bench || std::env::var_os("NEXUS_GPUI_METRICS").is_some();
    // Precedência do tema na abertura (fatia 10): flag `--theme` ou env
    // `NEXUS_GPUI_THEME` explícitos vencem a sessão; sem eles, tema,
    // acento e escala vêm das Settings salvas (contrato §3.6, leitura pelo
    // serviço — nenhuma escrita aqui). `--settings-accent` é só captura.
    let saved = nexus_service::workspace_service::load_settings();
    let dark = match &args.theme_name {
        Some(name) => name != "light",
        None => saved.theme == nexus_storage::settings::ThemeMode::Dark,
    };
    let accent = args
        .settings_accent
        .filter(|i| *i < theme::ACCENTS.len())
        .unwrap_or(saved.accent);
    let theme = theme::Theme::new(dark, accent).with_font_size(saved.font_size);

    if let Some(shot) = &args.shot {
        if let Some(dir) = shot.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
    }

    // Tela inicial: caminho vira workspace (pasta ou arquivo); erro de
    // caminho cai no Welcome com a mensagem pronta.
    let mut welcome_error = String::new();
    let mut opened_bytes: u64 = 0;
    let initial_ws = match &args.positional {
        Some(path) => match shell::make_workspace_for_path(path, theme.clone(), metrics_enabled) {
            Ok(done) => Some(done),
            Err(e) => {
                eprintln!("nexus-gpui: {e}");
                welcome_error = e;
                None
            }
        },
        None if args.bench
            || args.demo_widgets
            || args.panels
            || args.palette_tab.is_some()
            || args.search_modal_seed.is_some()
            || args.settings_tab.is_some()
            || args.session_demo.is_some()
            || args.trash_modal_demo
            || args.inspector_menu_demo
            || args.graph_demo
            || args.graph_rail_demo
            || args.graph_panel_demo
            || args.assistant_demo =>
        {
            let file = if args.graph_large {
                shell::graph_large_vault_dir().join("comeco.md")
            } else if (args.panels
                || args.palette_tab.is_some()
                || args.search_modal_seed.is_some()
                || args.settings_tab.is_some()
                || args.session_demo.is_some()
                || args.trash_modal_demo
                || args.inspector_menu_demo
                || args.graph_demo
                || args.graph_rail_demo
                || args.graph_panel_demo
                || args.assistant_demo)
                && !args.bench
                && !args.demo_widgets
            {
                shell::panels_demo_vault_dir().join("receitas.md")
            } else {
                shell::demo_vault_dir().join("demonstracao.md")
            };
            match shell::make_workspace_for_path(&file, theme.clone(), metrics_enabled) {
                Ok(done) => Some(done),
                Err(e) => {
                    welcome_error = e;
                    None
                }
            }
        }
        None => None,
    };
    if let Some(path) = &args.positional {
        opened_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let (screen, pending_rel, title) = match initial_ws {
        Some((mut ws_view, pending)) => {
            if args.demo_widgets {
                ws_view.set_demo_widgets(true);
            }
            if args.panels
                || args.palette_tab.is_some()
                || args.search_modal_seed.is_some()
                || args.settings_tab.is_some()
                || args.graph_rail_demo
                || args.graph_panel_demo
                || args.assistant_demo
            {
                ws_view.set_panels_enabled(true);
                ws_view.set_panel_shot_focus(true);
                // Semente dev das capturas (favorito/recentes locais).
                ws_view.seed_panel_demo_data();
                if let Some(kind) = args.panel_kind {
                    ws_view.set_initial_panel(kind);
                }
                if let Some(query) = &args.search_seed {
                    ws_view.set_search_seed(query);
                }
                if args.tasks_show_done {
                    ws_view.set_tasks_show_done(true);
                }
                if let Some(project) = &args.tasks_project_seed {
                    ws_view.set_tasks_project(Some(project.clone()));
                }
                if args.drag_demo {
                    ws_view.set_initial_tree_drag();
                }
                if let Some(raw) = &args.tasks_priority_seed {
                    let priority = match raw.as_str() {
                        "high" | "alta" => {
                            Some(nexus_service::index_service::TaskPriorityFilter::High)
                        }
                        "medium" | "media" | "média" => {
                            Some(nexus_service::index_service::TaskPriorityFilter::Medium)
                        }
                        "low" | "baixa" => {
                            Some(nexus_service::index_service::TaskPriorityFilter::Low)
                        }
                        "none" | "sem" => {
                            Some(nexus_service::index_service::TaskPriorityFilter::Unprioritized)
                        }
                        _ => None,
                    };
                    if let Some(priority) = priority {
                        ws_view.set_tasks_priority(priority);
                    }
                }
            }
            if let Some(kind) = &args.dialog_kind {
                ws_view.set_initial_dialog(kind);
            }
            if args.ctx_menu_demo {
                ws_view.set_initial_ctx_menu();
            }
            if let Some(tab) = args.palette_tab {
                ws_view.set_initial_palette(tab, args.palette_query.as_deref().unwrap_or(""));
            }
            if let Some(query) = &args.search_modal_seed {
                ws_view.set_initial_search_modal(query);
            }
            if let Some(tab) = args.settings_tab {
                ws_view.set_initial_settings(tab);
            }
            if args.graph_demo {
                ws_view.set_initial_graph(args.graph_orphans);
            }
            if args.graph_rail_demo {
                ws_view.set_initial_graph_rail();
            }
            if args.graph_panel_demo {
                ws_view.set_initial_graph_panel();
            }
            if args.assistant_demo {
                ws_view.set_initial_assistant();
            }
            if let Some(kind) = args.session_demo {
                ws_view.set_initial_session(kind);
            }
            if args.trash_modal_demo {
                ws_view.set_initial_trash_modal();
            }
            if args.inspector_menu_demo {
                ws_view.set_initial_insp_menu();
            }
            let title = ws_view.vault_name().to_string();
            (Some(ws_view), pending, title)
        }
        None => (None, None, "NEXUS".to_string()),
    };

    let shot_path = args.shot.clone();
    let bench = args.bench;
    let quit_after_ms = args.quit_after_ms;
    let initial_read = args.read;

    application().run(move |cx: &mut App| {
        if !load_fonts(cx) {
            eprintln!("nexus-gpui: seguindo com fontes do sistema");
        }
        let mut bindings: Vec<KeyBinding> = editor::key_bindings();
        bindings.extend(list_nav::key_bindings());
        bindings.extend(shell::history_key_bindings());
        bindings.extend(shell::palette_key_bindings());
        bindings.push(KeyBinding::new("ctrl-q", QuitBinding, None));
        cx.bind_keys(bindings);
        // Ctrl+Q é tratado na raiz (RootView drena os saves antes de sair,
        // fatia 15) — handler no App não teria acesso ao workspace.

        let theme_for_view = theme.clone();
        let (screen_kind, pending) = match screen {
            Some(ws_view) => (ScreenKind::Workspace(cx.new(|_| ws_view)), pending_rel),
            None => (ScreenKind::Welcome, None),
        };
        if metrics_enabled {
            eprintln!(
                "NEXUS_GPUI_METRICS opened_us={} bytes={} gpui_rev={GPUI_REV}",
                started.elapsed().as_micros(),
                opened_bytes
            );
        }
        let bounds = Bounds::centered(None, size(px(1120.0), px(760.0)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window: &mut Window, cx: &mut App| {
                let view = cx.new(|cx| {
                    let mut root = RootView::new(
                        theme_for_view,
                        metrics_enabled,
                        screen_kind,
                        pending,
                        initial_read,
                        cx,
                    );
                    if !welcome_error.is_empty() {
                        root.set_welcome_error(welcome_error.clone());
                    }
                    root
                });
                view.update(cx, |root, cx| {
                    root.finish_initial_open(window, cx);
                    if root.is_welcome() {
                        let fh = root.welcome_focus_handle();
                        window.focus(&fh, cx);
                    }
                });
                view
            },
        );

        if let Some(shot) = shot_path.clone() {
            cx.spawn(async move |cx| {
                let window = match opening.await {
                    Ok(w) => w,
                    Err(_) => return,
                };
                let _ = window;
                // Deixa a casca pintar alguns frames antes da captura.
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let out = std::process::Command::new("grim").arg(&shot).status();
                let ok = matches!(out, Ok(s) if s.success());
                eprintln!("NEXUS_GPUI_METRICS shot={} grim_ok={}", shot.display(), ok);
                cx.update(|cx| cx.quit());
            })
            .detach();
        } else if bench {
            cx.spawn(async move |cx| {
                let window = match opening.await {
                    Ok(w) => w,
                    Err(_) => return,
                };
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let bench_result = window.update(cx, |view, window, cx| {
                    view.bench_first_tab(window, cx, 20);
                });
                if let Err(e) = bench_result {
                    eprintln!("nexus-gpui bench: {e}");
                }
                if metrics_enabled {
                    eprintln!("NEXUS_GPUI_METRICS bench_done");
                }
                let wait = quit_after_ms.unwrap_or(200);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        } else if let Some(ms) = quit_after_ms {
            cx.spawn(async move |cx| {
                let _ = opening.await;
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        } else {
            // Caminho normal (sem shot/bench/quit): ninguém aguardava
            // `opening`, e sem ativação explícita o compositor
            // (mango/Wayland) não mapeia a janela — o processo ficava
            // vivo e invisível. Aguardar a abertura e ativar espelha
            // os ramos de smoke acima, que mapeavam por aguardarem.
            cx.spawn(async move |cx| {
                if let Ok(window) = opening.await {
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                }
            })
            .detach();
        }
    });
}

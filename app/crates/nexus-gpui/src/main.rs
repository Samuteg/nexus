//! `nexus-gpui` — spike F2 do frontend GPUI (ADR-0003).
//!
//! Janela única com o editor P0 sobre o `nexus-service`. Fora do spike:
//! casca, sidebar, grafo, temas além do mínimo (F3/F4).
//!
//! Uso: `nexus-gpui [caminho.md] [--bench] [--quit-after-ms=N] [--theme=dark|light]`
//! - Sem caminho, abre uma nota de demonstração temporária.
//! - `--bench`: após abrir, digita 20 caracteres no fim e sai (medição F-08).
//! - Métricas de frame/edição em stderr com `NEXUS_GPUI_METRICS=1` (ou `--bench`).

mod editor;
mod theme;

use editor::EditorView;
use gpui::prelude::*;
use gpui::{px, size, App, Bounds, Focusable, KeyBinding, Window, WindowBounds, WindowOptions};
use gpui_platform::application;
use nexus_service::service::EditorService;
use nexus_storage::index::{Index as StorageIndex, IndexedNote};
use nexus_storage::vault::Vault;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

fn demo_note() -> PathBuf {
    let dir = std::env::temp_dir().join("nexus-gpui-spike");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("demonstracao.md");
    if !path.exists() {
        let sample = "# Spike do editor GPUI\n\n\
            Abra com **negrito**, *itálico*, `código`, [link](https://example.com) e [[outra nota]].\n\n\
            - [ ] tarefa aberta\n- [x] tarefa feita\n\n```rust\nfn main() { println!(\"olá\"); }\n```\n\nLinha longa para testar quebra de texto na largura da janela — o wrap ajusta sem rolar na horizontal.\n\nDigite [[ para ver o completion e Ctrl+S para salvar.\n";
        let _ = std::fs::write(&path, sample);
        let _ = std::fs::write(
            dir.join("outra nota.md"),
            "# Outra nota\n\nNota vizinha para aparecer no completion [[.\n",
        );
        let _ = std::fs::write(
            dir.join("segunda nota.md"),
            "# Segunda nota\n\nOutra vizinha do completion.\n",
        );
    }
    path
}

/// Índice mínimo de completion a partir dos nomes do vault da pasta aberta
/// (títulos/rels; sem conteúdo — igual ao caminho de índices do egui quando
/// não há índice persistido, e suficiente para o popup do spike).
fn completion_index(vault: &Vault) -> StorageIndex {
    let mut index = StorageIndex::default();
    let mut entries: BTreeMap<String, IndexedNote> = BTreeMap::new();
    for rel in vault.notes.keys() {
        let title = Path::new(rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.clone());
        entries.insert(
            rel.clone(),
            IndexedNote {
                rel: rel.clone(),
                title,
                content: String::new(),
                lower: rel.to_lowercase(),
                tags: Vec::new(),
                links: Vec::new(),
                headings: Vec::new(),
                words: 0,
                chars: 0,
                mtime: None,
                tasks: Vec::new(),
            },
        );
    }
    index.entries = entries;
    index
}

struct Cli {
    path: PathBuf,
    bench: bool,
    quit_after_ms: Option<u64>,
    theme_name: String,
}

fn parse_cli() -> Cli {
    let mut path: Option<PathBuf> = None;
    let mut bench = false;
    let mut quit_after_ms = None;
    let mut theme_name = std::env::var("NEXUS_GPUI_THEME").unwrap_or_else(|_| "dark".to_string());
    for arg in std::env::args().skip(1) {
        if arg == "--bench" {
            bench = true;
        } else if let Some(v) = arg.strip_prefix("--quit-after-ms=") {
            quit_after_ms = v.parse().ok();
        } else if let Some(v) = arg.strip_prefix("--theme=") {
            theme_name = v.to_string();
        } else if !arg.starts_with("--") {
            path = Some(PathBuf::from(arg));
        }
    }
    Cli {
        path: path.unwrap_or_else(demo_note),
        bench,
        quit_after_ms,
        theme_name,
    }
}

fn main() {
    let args = parse_cli();
    let started = std::time::Instant::now();
    let metrics_enabled = args.bench || std::env::var_os("NEXUS_GPUI_METRICS").is_some();

    // O serviço lê o disco; o vault do spike é a pasta do arquivo aberto
    // (é o que dá rel/índice para save e completion sem casca).
    let vault_root = args
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let vault = match Vault::open(vault_root.clone()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "nexus-gpui: não consegui abrir o vault {}: {e}",
                vault_root.display()
            );
            std::process::exit(1);
        }
    };
    let file_name = args
        .path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "nota.md".to_string());
    let rel = file_name.clone();
    let index = completion_index(&vault);

    application().run(move |cx: &mut App| {
        if !load_fonts(cx) {
            eprintln!("nexus-gpui: seguindo com fontes do sistema");
        }
        let mut bindings: Vec<KeyBinding> = editor::key_bindings();
        bindings.push(KeyBinding::new("ctrl-q", QuitBinding, None));
        cx.bind_keys(bindings);
        cx.on_action(|_: &QuitBinding, cx: &mut App| cx.quit());

        let service = EditorService::new(vault);
        let note = match service.open_note_at(&args.path) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("nexus-gpui: erro ao abrir {}: {e:?}", args.path.display());
                cx.quit();
                return;
            }
        };
        if metrics_enabled {
            eprintln!(
                "NEXUS_GPUI_METRICS opened_us={} bytes={} gpui_rev={GPUI_REV}",
                started.elapsed().as_micros(),
                note.text.len()
            );
        }
        let theme = theme::Theme::by_name(&args.theme_name);
        let bounds = Bounds::centered(None, size(px(1120.0), px(760.0)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(file_name.to_string().into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window: &mut Window, cx: &mut App| {
                let view = cx.new(|cx| {
                    EditorView::new(
                        cx.focus_handle(),
                        note,
                        service,
                        Some(index),
                        theme,
                        file_name,
                        rel,
                        metrics_enabled,
                    )
                });
                let fh = view.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
                view
            },
        );

        if args.bench {
            let quit_after_bench = args.quit_after_ms;
            cx.spawn(async move |cx| {
                let window = match opening.await {
                    Ok(w) => w,
                    Err(_) => return,
                };
                // Deixa o primeiro frame pintar e mede a abertura a frio.
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let bench_result = window.update(cx, |view, window, cx| {
                    view.bench_type(window, cx, 20);
                });
                if let Err(e) = bench_result {
                    eprintln!("nexus-gpui bench: {e}");
                }
                if metrics_enabled {
                    eprintln!("NEXUS_GPUI_METRICS bench_done");
                }
                let wait = quit_after_bench.unwrap_or(200);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        } else if let Some(ms) = args.quit_after_ms {
            cx.spawn(async move |cx| {
                let _ = opening.await;
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}

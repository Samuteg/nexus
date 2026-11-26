# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop (Linux; Windows/macOS preparados no código de inicialização da janela)

## Stack
Rust + egui (eframe) — aplicação desktop nativa pura (sem Tauri, sem WebView)

## Users

Primary users:
- People who use advanced note-taking systems
- Students and researchers
- Developers
- Writers and content creators
- Professionals who organize large volumes of information
- People interested in personal productivity
- Users of PKM and Second Brain systems

Their situation:
- Working with digital knowledge and information
- Need to organize, search, and connect their thoughts
- Using markdown-based systems for content creation
- Looking for sophisticated knowledge management capabilities

Their job:
- Capture, organize, connect, search, and utilize their information in a unified environment
- Build a personal knowledge base that can grow over years without losing organization or speed
- Integrate knowledge, tasks, projects, and AI assistance

## Product Purpose

NEXUS is an advanced personal knowledge management system designed to allow users to capture, organize, connect, search, and utilize their information in a unified environment.

The product combines the freedom of local files from Obsidian with the visual flexibility of organization tools, the intelligence of AI assistants, and the efficiency of a native desktop application. It aims to work as a user's second digital memory, enabling them to build a personal knowledge base that can grow over years without losing organization, speed, or reliability.

Success means:
- Users can efficiently manage their digital knowledge
- The system scales to handle thousands of notes without significant slowdown
- Knowledge discovery and connections are intuitive and powerful
- The interface is elegant for daily prolonged use

## Positioning

NEXUS differentiates from other PKM systems by:
- Being built as a native desktop application using modern Rust + egui architecture
- Having a modular architecture with clear separation of concerns (Core Engine, Vault Manager, Search Engine, Graph Engine, etc.)
- Persistência em arquivos Markdown nativos (vault local), com índice derivado em memória espelhado em SQLite/FTS5 local (<vault>/.nexus/index.sqlite) e snapshot JSON de recuperação
- Offering a sophisticated three-panel interface design
- Being designed for performance on modest hardware
- Having strict data ownership principles (user data belongs to the user)
- Maintaining strict Markdown format readability outside the system

## Operating Context

The application operates as:
- A desktop application for Linux (with preparation for Windows, macOS, Android, iOS)
- A local-first system where data is stored locally with optional synchronization
- A modular system with independent engines for different functionalities
- A highly responsive application optimized for working with large volumes of notes
- Supporting thousands of notes with persistent performance

The development environment uses:
- Rust programming language with egui for UI
- eframe 0.29.1 as the native windowing/application shell (X11/Wayland, Linux)
- In-memory index (BTreeMap, persisted to <vault>/.nexus/index.json) for search and metadata
- Markdown files (.md) as the single source of truth for content — no relational database

## Capabilities and Constraints

Confirmed functionality:
- Advanced Markdown editor with multiple editing modes (Source, Reading, Live Preview)
- Three-panel interface (Left: File Explorer, Search, Favorites, Tags, Daily Notes, Tasks, Graph; Center: Markdown Editor, Reading View, Canvas, Multiple Tabs, Split Views; Right: Backlinks, Outgoing Links, Properties, Related Notes, Contextual Information)
- Vault management (create, open, switch between vaults)
- Note creation, editing, and management with autosave
- Search functionality with indexing
- Knowledge Graph visualization
- Infinite Canvas for visual organization
- Task management and project organization
- AI assistant integration (optional, privacy-focused)
- Plugin system for extensibility
- Dark and Light themes with custom theming
- Keyboard shortcuts and command palette
- Multiple vault support with Obsidian compatibility

Technical constraints:
- Performance: Application should work efficiently on modest hardware
- Architecture: Modular design with independent engines
- Storage: Files are the source of truth (Markdown); derived data (links, headings, tags, full-text) lives in an in-memory index mirrored to a local SQLite/FTS5 database at <vault>/.nexus/index.sqlite, with a JSON snapshot for recovery
- Synchronization: Local-first with optional WebDAV synchronization
- Privacy: No telemetry by default, user data belongs to user
- Compatibility: Supports common Markdown formats, wiki links, tags, YAML frontmatter

Undecided product facts:
- Specific visual design language and aesthetic direction
- Exact theming and customization options
- Advanced AI provider integrations
- Mobile application specifics (Android/iOS development)

## Brand Commitments

No explicit brand commitments identified from the code or documentation.

## Evidence on Hand

- PRD.md: Comprehensive product requirements document
- Craft.json: Development instructions and project structure
- Source code: Rust implementation with egui UI
- Modular architecture: Clear separation of concerns
- Feature set: Supports all major PKM functionality
- Technology stack: Rust + egui (eframe) — desktop nativo puro; persistência em Markdown + índice em memória
- Design principles: Inspired by Obsidian's elegance and simplicity

Absence: No explicit brand guidelines, logo, or marketing materials found.

## Product Principles

1. Performance is a architectural priority - the system must remain responsive with thousands of notes
2. Design and visual experience are product priorities - elegant, sophisticated interface is essential
3. User data belongs to the user - local-first approach with strong privacy guarantees
4. Markdown must remain readable outside NEXUS - file format portability
5. The application must work offline - core functionality available without internet
6. Synchronization must not put data at risk - secure, reliable sync mechanism
7. AI must be optional and respect privacy - opt-in, local processing preferred
8. Advanced features must not burden the editor - core editor experience always responsive
9. The system must be modular and prepared for expansion - clear extension points
10. Announced features must be truly implemented and tested - no feature creep

## Accessibility & Inclusion

No specific accessibility requirements identified from the current codebase.

Common accessibility features that should be implemented:
- Keyboard navigation throughout the application
- Screen reader compatibility
- Focus management for modal dialogs
- High contrast modes
- Respect for system reduced motion preferences
- Support for assistive technologies

The application should follow platform accessibility guidelines for the target operating systems.
# NEXUS
## Product Requirements Document (PRD)

**Produto:** NEXUS  
**Categoria:** Personal Knowledge Management System (PKM)  
**Versão do documento:** 1.0  
**Plataforma inicial:** Linux Desktop  
**Tipo de aplicação:** Desktop, Local-first e extensível  
**Status:** Especificação inicial para desenvolvimento

---

# 1. VISÃO GERAL DO PRODUTO

## 1.1. Descrição

NEXUS é um sistema avançado de gerenciamento de conhecimento pessoal, desenvolvido para permitir que usuários capturem, organizem, conectem, pesquisem e utilizem suas informações em um ambiente único.

O produto será inspirado na filosofia de organização do Obsidian, mas terá identidade visual, arquitetura e funcionalidades próprias.

O objetivo é combinar:

- Editor Markdown avançado.
- Sistema de notas interligadas.
- Knowledge Graph.
- Canvas visual infinito.
- Inteligência Artificial.
- Gerenciamento de tarefas e projetos.
- Sincronização entre dispositivos.
- Sistema de plugins.
- Personalização avançada.

O NEXUS deverá funcionar como uma segunda memória digital, permitindo que o usuário construa uma base pessoal de conhecimento que possa crescer durante anos sem perder organização, velocidade ou confiabilidade.

## 1.2. Visão do produto

Criar uma aplicação que reúna a liberdade de arquivos locais do Obsidian, a flexibilidade visual de ferramentas de organização, a inteligência de assistentes de IA e a eficiência de um aplicativo desktop nativo.

A experiência deverá ser:

- Visualmente sofisticada.
- Extremamente responsiva.
- Minimalista, mas funcional.
- Privada e segura.
- Confiável.
- Extensível.
- Independente de serviços proprietários para acessar os dados.

## 1.3. Princípios fundamentais

Toda decisão de desenvolvimento deverá respeitar estes princípios:

1. Performance é uma prioridade arquitetural.
2. Design e experiência visual são prioridades de produto.
3. Os dados do usuário pertencem ao usuário.
4. Markdown deve permanecer legível fora do NEXUS.
5. A aplicação deve funcionar offline.
6. A sincronização nunca deve colocar os dados em risco.
7. A IA deve ser opcional e respeitar a privacidade.
8. Recursos avançados não devem prejudicar o editor.
9. O sistema deve ser modular e preparado para expansão.
10. Funcionalidades anunciadas devem ser realmente implementadas e testadas.

---

# 2. OBJETIVOS E INDICADORES DE SUCESSO

## 2.1. Objetivos principais

- Criar uma ferramenta profissional de gerenciamento de conhecimento.
- Permitir trabalhar com milhares de notas sem lentidão significativa.
- Oferecer sincronização segura entre dispositivos.
- Facilitar a descoberta de conexões entre informações.
- Integrar conhecimento, tarefas, projetos e IA.
- Manter os dados em formatos portáveis.
- Oferecer uma interface elegante para uso diário prolongado.

## 2.2. Indicadores de sucesso

O projeto deverá acompanhar:

| Indicador | Meta inicial |
|---|---|
| Inicialização a frio | Até 2 segundos, quando o hardware permitir |
| Abertura de nota já indexada | P95 abaixo de 100 ms |
| Busca em vault de 10 mil notas | P95 abaixo de 200 ms |
| Interação básica do editor | Sem bloqueios perceptíveis |
| Experiência de edição | Meta de 60 FPS nas interações visuais |
| Sincronização | Executada em segundo plano |
| Integridade de arquivos | Nenhuma perda silenciosa |
| Operação offline | Funcionalidade principal disponível |
| Compatibilidade Markdown | Arquivos legíveis fora do NEXUS |

Os indicadores devem ser medidos em máquinas de referência documentadas. Os valores são metas de engenharia, não resultados presumidos.

---

# 3. PÚBLICO-ALVO

## 3.1. Usuários principais

- Pessoas que utilizam sistemas de notas avançados.
- Estudantes e pesquisadores.
- Desenvolvedores.
- Escritores e criadores de conteúdo.
- Profissionais que organizam grandes volumes de informação.
- Pessoas interessadas em produtividade pessoal.
- Usuários de sistemas PKM e Second Brain.

## 3.2. Perfil de utilização

O NEXUS deverá atender desde usuários que possuem poucas centenas de notas até usuários com dezenas de milhares de documentos.

A interface deve ser fácil de utilizar inicialmente, mas oferecer profundidade para usuários avançados.

---

# 4. PLATAFORMAS E ARQUITETURA

## 4.1. Plataformas

Prioridade inicial:

1. Linux Desktop.

Preparação arquitetural para:

2. Windows.
3. macOS.
4. Android.
5. iOS.

Não implementar as plataformas secundárias antes de estabilizar a versão Linux.

## 4.2. Stack tecnológica recomendada

- Desktop runtime: Tauri 2.
- Backend: Rust.
- Frontend: React.
- Linguagem: TypeScript.
- Build: Vite.
- Editor Markdown: CodeMirror 6.
- Banco de índice: SQLite.
- Busca textual: SQLite FTS5.
- Graph: Graphology + Sigma.js.
- Canvas: compatibilidade com JSON Canvas.
- Sincronização: arquitetura modular com WebDAV como primeiro provedor.

Antes de implementar, verificar a compatibilidade real das tecnologias no ambiente de desenvolvimento.

Não substituir tecnologias por alternativas mais simples sem documentar o motivo técnico.

> **Status real da implementação (atualizado em 2026-11-26):** a stack listada acima é o alvo de longo prazo. O app atual é **Rust + egui (eframe)** — aplicação desktop nativa pura, sem Tauri, sem WebView, sem React, sem TypeScript. A interface é desenhada diretamente com egui (painéis, navegação, widgets). A fonte da verdade são arquivos Markdown; o índice derivado vive em memória e é persistido em `<vault>/.nexus/index.json` (versão 2). O índice derivado é espelhado em um banco **SQLite/FTS5 local** (`<vault>/.nexus/index.sqlite`) usado para busca, tags, backlinks e links externos; `<vault>/.nexus/index.json` permanece como snapshot de recuperação. Não há backend remoto, autenticação, colaboração ou criptografia. Consulte `docs/refactoring/` e o CHANGELOG para o estado detalhado.

## 4.3. Arquitetura modular

Separar o sistema em módulos independentes:

- Core Engine.
- Vault Manager.
- Filesystem Service.
- Markdown Engine.
- Search Engine.
- Link Engine.
- Graph Engine.
- Canvas Engine.
- Sync Engine.
- AI Engine.
- Task Engine.
- Plugin Engine.
- Theme Engine.
- Settings Manager.

Cada módulo deverá possuir interfaces claras e responsabilidades bem definidas.

O editor e o gerenciamento de arquivos não poderão depender da disponibilidade dos módulos de IA, Graph, Canvas ou Plugins.

## 4.4. Comunicação interna

Operações pesadas devem ser processadas pelo backend.

A interface deve utilizar comunicação assíncrona com o backend e evitar operações síncronas que bloqueiem a renderização.

Implementar:
- Eventos de progresso.
- Cancelamento de operações demoradas.
- Tratamento de erros.
- Filas de processamento.
- Controle de concorrência.
- Recuperação de operações interrompidas.

---

# 5. DESIGN E IDENTIDADE VISUAL

## 5.1. Direção visual

O NEXUS deve ter uma identidade visual inspirada na elegância e simplicidade do Obsidian.

Referências:
- Dark Mode do Obsidian.
- Interfaces profissionais de desenvolvimento.
- Aplicações minimalistas de produtividade.
- Editores de texto avançados.

Não copiar logotipos, marcas, identidade proprietária ou recursos visuais exclusivos de terceiros.

## 5.2. Paleta de cores

Tema padrão:

- Background principal: grafite muito escuro.
- Background secundário: grafite ligeiramente mais claro.
- Superfícies: tons neutros escuros.
- Texto principal: branco suave.
- Texto secundário: cinza neutro.
- Destaques: violeta ou roxo discreto.
- Estados positivos, alertas e erros: cores semanticamente distintas.

Evitar cores excessivamente saturadas.

## 5.3. Tipografia

Oferecer tipografia confortável para leitura prolongada.

Separar:
- Fonte da interface.
- Fonte de leitura.
- Fonte monoespaçada para código.

Permitir personalização futura de fontes e tamanhos.

## 5.4. Animações

Animações devem ser leves, discretas e rápidas.

Requisitos:
- Evitar animações pesadas.
- Evitar transições que atrasem a interação.
- Respeitar a preferência de redução de movimento do sistema.
- Não animar constantemente elementos que não precisam de atualização.

## 5.5. Layout principal

Implementar uma interface de três painéis:

**Painel esquerdo:**
- File Explorer.
- Search.
- Favorites.
- Tags.
- Daily Notes.
- Tasks.
- Graph.

**Painel central:**
- Markdown Editor.
- Reading View.
- Canvas.
- Multiple Tabs.
- Split Views.

**Painel direito:**
- Backlinks.
- Outgoing Links.
- Properties.
- Related Notes.
- Contextual Information.

**Barra inferior:**
- Vault atual.
- Estado de sincronização.
- Contagem de palavras.
- Estado do editor.
- Indicador de indexação.

O usuário deverá poder:
- Ocultar painéis.
- Redimensionar painéis.
- Reorganizar áreas de trabalho.
- Criar layouts personalizados.
- Salvar layouts.
- Alternar entre diferentes modos de trabalho.

## 5.6. Temas

Implementar:
- Dark Theme padrão.
- Light Theme.
- Sistema de temas customizados.
- Personalização de cores.
- Personalização de tipografia.
- Personalização de espaçamento.

---

# 6. GERENCIAMENTO DE VAULTS

## 6.1. Funcionalidades

O sistema deverá permitir:

- Criar vaults.
- Abrir vaults existentes.
- Alternar entre vaults.
- Escolher qualquer pasta local autorizada.
- Importar vaults do Obsidian.
- Reconhecer estruturas existentes.
- Criar pastas e subpastas.
- Criar notas.
- Renomear arquivos.
- Mover arquivos.
- Duplicar notas.
- Excluir notas.
- Restaurar arquivos quando houver backup ou lixeira configurada.

## 6.2. Compatibilidade com Obsidian

Implementar compatibilidade com os formatos comuns:

- Markdown.
- Wiki links.
- Tags.
- YAML Frontmatter.
- Links relativos.
- Imagens e anexos.
- Organização por pastas.
- Arquivos de configuração e metadados conhecidos, quando aplicável.

A importação não deverá modificar ou eliminar os arquivos originais.

Identificar incompatibilidades e documentá-las.

## 6.3. Sistema de armazenamento

Os arquivos Markdown deverão ser a fonte original dos conteúdos.

SQLite será utilizado para:
- Índices.
- Pesquisa.
- Metadados derivados.
- Cache.
- Relações entre notas.

O banco de índice deverá ser regenerável a partir dos arquivos do vault.

Não tornar o banco SQLite a única fonte de conteúdo do usuário.

---

# 7. EDITOR MARKDOWN

## 7.1. Funcionalidades básicas

Implementar um editor avançado utilizando CodeMirror 6.

Suportar:
- Markdown padrão.
- Headings.
- Negrito.
- Itálico.
- Tachado.
- Listas.
- Listas aninhadas.
- Checkboxes.
- Tabelas.
- Citações.
- Blocos de código.
- Syntax highlighting.
- Links externos.
- Imagens.
- Arquivos anexados.
- YAML Frontmatter.

## 7.2. Modos de edição

Disponibilizar:

1. Source Mode.
2. Reading Mode.
3. Live Preview.

Permitir alternância rápida entre os modos.

## 7.3. Recursos avançados

- Autocomplete.
- Command palette.
- Atalhos de teclado.
- Localização de palavras.
- Substituição de texto.
- Navegação por headings.
- Contagem de palavras.
- Histórico de alterações.
- Recuperação de conteúdo após falhas.
- Múltiplas abas.
- Split editing.
- Pré-visualização de imagens.

## 7.4. Salvamento

Implementar autosave.

Requisitos:
- Salvamento após pequenas janelas de inatividade.
- Salvamento explícito com atalho.
- Indicador de estado do arquivo.
- Gravação atômica quando possível.
- Prevenção contra sobrescrita inesperada.
- Recuperação de conteúdo em caso de falha.
- Detecção de modificações feitas por programas externos.

Não bloquear a digitação durante o salvamento.

---

# 8. SISTEMA DE LINKS E BACKLINKS

## 8.1. Links internos

Utilizar sintaxe:

[[Nome da Nota]]

Suportar também:
- Links com alias.
- Links para headings.
- Links para blocos, quando aplicável.
- Links relativos entre arquivos.

## 8.2. Backlinks

Exibir:
- Notas que apontam para a nota atual.
- Links existentes dentro da nota atual.
- Quantidade de conexões.
- Contexto de cada conexão.
- Links ainda não resolvidos.

## 8.3. Links não resolvidos

Quando um usuário criar um link para uma nota inexistente, permitir criar essa nota diretamente pelo link.

Não criar arquivos automaticamente sem ação ou configuração explícita.

## 8.4. Indexação

O índice deverá ser atualizado incrementalmente.

Alterações em uma nota devem recalcular apenas as relações afetadas sempre que possível.

---

# 9. KNOWLEDGE GRAPH

## 9.1. Objetivo

Oferecer uma representação visual do conhecimento do usuário.

## 9.2. Funcionalidades

- Graph Global.
- Graph Local.
- Zoom.
- Pan.
- Seleção de nós.
- Pesquisa de nós.
- Filtragem por tags.
- Filtragem por pastas.
- Destaque de conexões.
- Navegação para notas.
- Grupos de nós.
- Controle de profundidade.
- Ocultação de nós isolados.
- Layouts de visualização.

## 9.3. Desempenho

Utilizar renderização eficiente, preferencialmente WebGL para grafos grandes.

Implementar:
- Carregamento progressivo.
- Redução de elementos fora da área visível.
- Atualização incremental.
- Filtros processados de maneira eficiente.
- Limites configuráveis de nós renderizados.

O Graph não deverá ser carregado automaticamente ao abrir o editor.

---

# 10. INFINITE CANVAS

## 10.1. Objetivo

Permitir que usuários organizem conhecimento visualmente.

## 10.2. Elementos

- Cartões de notas.
- Blocos de texto.
- Imagens.
- Links.
- Grupos.
- Conexões.
- Setas.
- Etiquetas.
- Cores.
- Agrupamentos visuais.

## 10.3. Interações

- Drag and drop.
- Zoom.
- Pan.
- Seleção múltipla.
- Redimensionamento.
- Organização automática opcional.
- Copiar e colar.
- Undo e Redo.

## 10.4. Formato de armazenamento

Utilizar JSON Canvas como formato principal de interoperabilidade.

Extensão:
.canvas

Permitir:
- Criar Canvas.
- Abrir Canvas.
- Salvar Canvas.
- Importar JSON Canvas.
- Exportar JSON Canvas.

Não exigir banco de dados proprietário para acessar os conteúdos dos quadros.

---

# 11. NEXUS AI

## 11.1. Objetivo

A IA deverá atuar como assistente de conhecimento pessoal.

Não deverá ser apenas um chatbot genérico.

## 11.2. Funcionalidades

- Resumir notas.
- Resumir conjuntos de notas.
- Responder perguntas sobre o vault.
- Encontrar informações relacionadas.
- Identificar conexões potenciais.
- Sugerir organização.
- Gerar estruturas de notas.
- Criar outlines.
- Extrair tarefas.
- Explicar conceitos.
- Gerar perguntas de revisão.
- Sugerir tags.

## 11.3. Busca contextual

A IA deverá conseguir pesquisar informações relevantes antes de construir uma resposta.

A arquitetura poderá utilizar:
- Busca textual.
- Recuperação de conteúdo.
- Embeddings opcionais.
- RAG (Retrieval-Augmented Generation).

Não indexar todo o conteúdo em serviços externos automaticamente.

## 11.4. Provedores

Criar arquitetura independente de provedor.

Possibilitar integração com:
- Modelos locais.
- APIs compatíveis com OpenAI.
- Outros provedores configuráveis.

## 11.5. Privacidade

- IA desativada até configuração.
- Consentimento antes de enviar dados externos.
- Controle de quais notas podem ser utilizadas.
- Indicação clara do conteúdo compartilhado.
- Credenciais armazenadas de maneira segura.
- Preferência por modelos locais quando possível.

A IA deverá trabalhar em segundo plano e nunca bloquear o editor.

---

# 12. TASK MANAGER

## 12.1. Objetivo

Permitir administrar tarefas e projetos dentro do ambiente de conhecimento.

## 12.2. Funcionalidades

- Criar tarefas.
- Editar tarefas.
- Concluir tarefas.
- Definir prioridades.
- Definir vencimentos.
- Associar tarefas a projetos.
- Associar tarefas a notas.
- Filtrar tarefas.
- Criar listas.
- Criar checklists.
- Visualizar tarefas por status.

## 12.3. Visualizações

- Today.
- Upcoming.
- All Tasks.
- Completed.
- Projects.
- Kanban.
- Calendar.

## 12.4. Compatibilidade

Sempre que possível, armazenar as informações de tarefas em sintaxe Markdown e metadados portáveis.

Evitar dependência obrigatória de um sistema proprietário.

---

# 13. PLUGIN SYSTEM

## 13.1. Objetivo

Permitir que terceiros expandam as funcionalidades sem alterar o núcleo da aplicação.

## 13.2. Funcionalidades

- Instalar plugins.
- Ativar plugins.
- Desativar plugins.
- Remover plugins.
- Configurar plugins.
- Gerenciar permissões.
- Visualizar informações.
- Verificar compatibilidade.
- Exibir erros.

## 13.3. Arquitetura

Criar uma API de extensões documentada.

Considerar WebAssembly ou outro mecanismo sandbox apropriado para extensões não confiáveis.

Cada plugin deverá declarar:
- Nome.
- Versão.
- Autor.
- Descrição.
- Compatibilidade.
- Permissões solicitadas.

## 13.4. Segurança

Nenhum plugin deverá receber acesso irrestrito por padrão.

Permissões deverão ser concedidas explicitamente.

Separar permissões de:
- Leitura de notas.
- Escrita de notas.
- Acesso à rede.
- Acesso a configurações.
- Comandos especiais.

Falhas de plugins não podem derrubar o editor principal.

Criar primeiro a API, o mecanismo de permissões e um plugin de demonstração. O marketplace completo será desenvolvido posteriormente.

---

# 14. SINCRONIZAÇÃO MULTIDISPOSITIVO

## 14.1. Objetivo

Permitir acessar os mesmos vaults em diferentes dispositivos.

O NEXUS deverá ser Local-first.

A experiência principal deve continuar funcionando sem conexão com a internet.

## 14.2. Estratégia inicial

Implementar WebDAV como primeiro provedor.

Criar uma interface de provedores para permitir futuras integrações.

## 14.3. Funcionalidades

- Sincronização incremental.
- Sincronização automática opcional.
- Sincronização manual.
- Indicador de progresso.
- Estado de sincronização.
- Controle de dispositivos.
- Histórico de versões.
- Exclusões sincronizadas.
- Recuperação após falhas.
- Operação offline.
- Detecção de modificações simultâneas.

## 14.4. Criptografia

Implementar criptografia ponta a ponta.

Requisitos:
- Criptografia no dispositivo antes do envio.
- Descriptografia apenas em dispositivos autorizados.
- Chaves protegidas.
- Credenciais guardadas no mecanismo seguro do sistema.
- Nunca armazenar senhas em texto puro.
- Nunca enviar conteúdo sem criptografia ao provedor.

Utilizar bibliotecas criptográficas consolidadas e protocolos documentados. Não criar algoritmos criptográficos próprios.

## 14.5. Resolução de conflitos

Quando dois dispositivos modificarem o mesmo arquivo simultaneamente:

1. Identificar as duas versões.
2. Tentar mesclagem segura.
3. Preservar versões anteriores.
4. Criar cópias de conflito quando necessário.
5. Solicitar intervenção do usuário quando não houver resolução segura.

Nunca sobrescrever silenciosamente uma versão modificada.

---

# 15. SEARCH ENGINE

## 15.1. Objetivo

Fornecer pesquisa rápida em todo o vault.

## 15.2. Funcionalidades

- Busca por título.
- Busca por conteúdo.
- Busca por tags.
- Busca por pasta.
- Filtros.
- Resultados com trechos relevantes.
- Histórico recente.
- Pesquisa incremental.
- Atalhos de teclado.

## 15.3. Tecnologia

Utilizar SQLite FTS5 como base de busca textual.

Implementar atualização incremental do índice.

A pesquisa não deverá depender de leitura completa dos arquivos a cada consulta.

O índice deve poder ser reconstruído integralmente.

---

# 16. CONFIGURAÇÕES E PERSONALIZAÇÃO

Criar uma central de configurações com:

- Aparência.
- Temas.
- Tipografia.
- Layout.
- Editor.
- Atalhos.
- Vaults.
- Busca.
- Graph.
- Canvas.
- IA.
- Plugins.
- Sincronização.
- Segurança.
- Backup.

As configurações devem ser organizadas e fáceis de localizar.

Permitir restaurar padrões.

---

# 17. SEGURANÇA E PRIVACIDADE

## 17.1. Princípios

- Local-first.
- Sem telemetria por padrão.
- Sem compartilhamento oculto de dados.
- Sem sincronização automática sem configuração.
- Sem envio automático de notas para serviços externos.
- Controle explícito de permissões.

## 17.2. Proteção dos arquivos

- Operações destrutivas exigem confirmação.
- Exclusões recuperáveis quando possível.
- Backup antes de migrações.
- Prevenção de sobrescrita inesperada.
- Verificação de integridade.
- Recuperação após encerramento inesperado.

## 17.3. Segurança da aplicação

- Validar entradas.
- Prevenir path traversal.
- Restringir acesso ao vault autorizado.
- Proteger credenciais.
- Utilizar mecanismos seguros de comunicação entre frontend e backend.
- Restringir permissões de plugins.
- Registrar erros sem incluir conteúdos privados das notas.

---

# 18. PERFORMANCE E OTIMIZAÇÃO

Esta seção é um requisito obrigatório do produto.

A aplicação não deverá depender de hardware de ponta para proporcionar uma experiência fluida.

## 18.1. Inicialização

- Carregar primeiro o núcleo da aplicação.
- Carregar o vault e o estado de interface prioritariamente.
- Indexar em segundo plano.
- Carregar módulos sob demanda.
- Restaurar o último contexto de trabalho sem bloquear a interface.

## 18.2. Uso de memória

- Evitar carregar todos os arquivos simultaneamente.
- Liberar recursos de módulos fechados.
- Utilizar cache com limites definidos.
- Evitar cópias desnecessárias de grandes documentos.
- Monitorar vazamentos de memória.
- Implementar descarte de recursos de visualização.

## 18.3. Processamento

Processar em segundo plano:
- Indexação.
- Busca.
- Sincronização.
- Cálculo de backlinks.
- Preparação do Graph.
- Processamento de IA.
- Atualização de metadados.

## 18.4. Interface

Evitar:
- Re-renderizações desnecessárias.
- Listas sem virtualização.
- Carregamentos de imagens sem limites.
- Animações permanentes.
- Componentes que atualizem toda a aplicação quando apenas um elemento mudar.

## 18.5. Testes de escala

Validar progressivamente:

- Vault de 1.000 notas.
- Vault de 10.000 notas.
- Vault de 50.000 notas.
- Documentos Markdown grandes.
- Grafos com pelo menos 1.000 nós.
- Canvas com muitos elementos.

Documentar consumo de memória, CPU, latência e tempo de abertura.

---

# 19. EXPERIÊNCIA DO USUÁRIO

## 19.1. Onboarding

No primeiro uso:

1. Apresentar o NEXUS.
2. Oferecer criação de novo vault.
3. Permitir abrir pasta existente.
4. Permitir importar um vault do Obsidian.
5. Mostrar atalhos essenciais.
6. Disponibilizar um tutorial opcional.

O onboarding deve ser simples e rápido.

## 19.2. Command Palette

Criar uma paleta de comandos global.

Exemplos:
- Create Note.
- Open Note.
- Open Graph.
- Open Canvas.
- Search.
- Create Daily Note.
- Open Tasks.
- Toggle Sidebar.
- Open Settings.
- Sync Now.

## 19.3. Navegação

Permitir navegação rápida entre:
- Notas recentes.
- Notas favoritas.
- Backlinks.
- Projetos.
- Tags.
- Canvas.
- Graph.

## 19.4. Acessibilidade

- Navegação por teclado.
- Foco visível.
- Contraste adequado.
- Rótulos acessíveis.
- Compatibilidade com recursos de acessibilidade disponíveis no sistema.
- Preferência por redução de movimento.

---

# 20. ESTRUTURA DE DADOS

Adotar uma arquitetura que preserve a portabilidade.

Entidades principais:

**Vault**
- Identificador.
- Caminho local.
- Configurações.
- Estado de sincronização.

**Note**
- Caminho.
- Conteúdo Markdown.
- Título.
- Tags.
- Frontmatter.
- Datas de criação e atualização.

**Link**
- Nota de origem.
- Nota de destino.
- Tipo.
- Contexto.

**Task**
- Conteúdo.
- Estado.
- Prioridade.
- Vencimento.
- Projeto.
- Nota relacionada.

**Canvas**
- Identificador.
- Elementos.
- Conexões.
- Configuração visual.

**Plugin**
- Identificador.
- Manifesto.
- Versão.
- Permissões.
- Configurações.

**Device**
- Identificador.
- Nome.
- Estado de autorização.
- Informações necessárias à sincronização segura.

O banco de dados deve conter índices e metadados derivados, não substituir os arquivos originais.

---

# 21. ESTRUTURA DE INTERFACE E TELAS

Criar as seguintes telas:

1. Welcome Screen.
2. Vault Selector.
3. Main Workspace.
4. Markdown Editor.
5. Search.
6. Global Graph.
7. Local Graph.
8. Canvas.
9. Task Manager.
10. AI Assistant.
11. Plugin Manager.
12. Sync Settings.
13. Conflict Resolution.
14. Theme Settings.
15. General Settings.
16. Keyboard Shortcuts.
17. About NEXUS.

Todas as telas devem seguir o mesmo design system.

Garantir estados:
- Loading.
- Empty.
- Success.
- Error.
- Offline.
- Syncing.
- Conflict.

Não criar telas decorativas sem funcionalidades implementadas.

---

# 22. ESCOPO E PRIORIZAÇÃO

Classificar recursos em três níveis.

## P0 — Obrigatório para o MVP

- Aplicação desktop Linux.
- Estrutura visual completa.
- Vault Manager.
- File Explorer.
- Criação e edição de arquivos Markdown.
- Visualização Markdown.
- Autosave.
- Navegação entre notas.
- Organização em pastas.
- Busca inicial.
- Temas Dark e Light.
- Arquitetura de indexação.
- Recuperação básica de alterações.
- Testes de integridade.

## P1 — Funcionalidades essenciais da versão avançada

- Wiki Links.
- Backlinks.
- Graph.
- Busca avançada.
- Tags.
- Daily Notes.
- Templates.
- JSON Canvas.
- Gerenciador de tarefas.
- WebDAV.
- Sincronização criptografada.
- Histórico de versões.

## P2 — Ecossistema avançado

- Nexus AI.
- Modelos locais.
- RAG.
- Plugin System.
- Marketplace.
- Temas de terceiros.
- Recursos de personalização avançada.
- Aplicativos complementares para outras plataformas.

O P0 deve estar funcional e testado antes de expandir o desenvolvimento para os módulos mais complexos.

---

# 23. PLANO DE DESENVOLVIMENTO

## Fase 0 — Arquitetura e planejamento

Entregáveis:
- Arquitetura técnica.
- Estrutura de diretórios.
- Modelo de dados.
- Design system.
- Estratégia de armazenamento.
- Estratégia de indexação.
- Estratégia de sincronização.
- Análise de riscos.
- Plano de testes.

## Fase 1 — MVP funcional

Entregáveis:
- Aplicação desktop.
- Vaults.
- File Explorer.
- Editor Markdown.
- Preview.
- Salvamento automático.
- Pesquisa básica.
- Dark e Light Mode.

## Fase 2 — Knowledge Engine

Entregáveis:
- Indexação SQLite.
- Wiki Links.
- Backlinks.
- Tags.
- Busca avançada.
- Graph.

## Fase 3 — Sincronização

Entregáveis:
- WebDAV.
- Criptografia.
- Dispositivos.
- Histórico.
- Resolução de conflitos.
- Offline.

## Fase 4 — Produtividade

Entregáveis:
- Tasks.
- Projetos.
- Kanban.
- Calendário.
- Daily Notes.
- Templates.

## Fase 5 — Visualização

Entregáveis:
- Infinite Canvas.
- JSON Canvas.
- Graph avançado.
- Recursos visuais.

## Fase 6 — Inteligência e extensibilidade

Entregáveis:
- Nexus AI.
- RAG.
- Provedores locais.
- API de Plugins.
- Sandbox.
- Gerenciador de extensões.

---

# 24. CRITÉRIOS DE ACEITAÇÃO

O projeto será considerado funcional em sua primeira etapa quando:

1. O aplicativo abrir no Linux.
2. O usuário conseguir criar um vault.
3. O usuário conseguir abrir uma pasta existente.
4. O usuário conseguir criar notas Markdown.
5. As notas forem salvas como arquivos reais.
6. O usuário conseguir fechar e abrir novamente a aplicação sem perder dados.
7. A edição e visualização funcionarem.
8. A busca localizar conteúdos existentes.
9. O sistema conseguir identificar mudanças nos arquivos.
10. A interface continuar responsiva durante operações em segundo plano.
11. Os testes essenciais passarem.
12. O projeto tiver instruções claras de compilação e execução.

Cada módulo avançado terá seus próprios critérios de aceitação antes de ser considerado concluído.

---

# 25. TESTES E QUALIDADE

Implementar:

- Testes unitários.
- Testes de integração.
- Testes de interface.
- Testes de persistência.
- Testes de sincronização.
- Testes de recuperação.
- Testes de segurança.
- Testes de desempenho.

Testar especificamente:
- Encerramento inesperado durante edição.
- Arquivos alterados externamente.
- Renomeação de notas com links existentes.
- Vault com grande quantidade de arquivos.
- Conexão interrompida durante sincronização.
- Conflitos simultâneos.
- Falhas de plugins.
- Falhas de conexão com IA.

Nunca marcar funcionalidades como concluídas apenas porque a interface visual foi criada.

---

# 26. ENTREGÁVEIS DO PROJETO

Ao final de cada fase, fornecer:

- Código-fonte organizado.
- Estrutura modular.
- Aplicação executável.
- Instruções de instalação.
- Instruções de compilação.
- Testes realizados.
- Problemas conhecidos.
- Recursos efetivamente implementados.
- Próximas etapas.

A aplicação deverá possuir um processo documentado de geração de pacote Linux.

Priorizar inicialmente um formato de distribuição funcional e adequado ao ambiente de desenvolvimento, preparando outros formatos posteriormente.

---

# 27. DIRETRIZES OBRIGATÓRIAS PARA O AGENTE DE DESENVOLVIMENTO

Este documento é a fonte principal dos requisitos do NEXUS.

Antes de implementar:

1. Analise todos os requisitos.
2. Identifique possíveis conflitos técnicos.
3. Proponha a arquitetura.
4. Mostre a estrutura do projeto.
5. Explique como os dados serão armazenados.
6. Explique como a performance será preservada.
7. Identifique riscos de segurança.
8. Defina o plano do MVP.

Depois, implemente efetivamente a Fase 1.

Não tente desenvolver todos os módulos simultaneamente.

Não substitua funcionalidades reais por telas estáticas.

Não simule sincronização, IA, busca ou plugins como se estivessem funcionando.

Não remova funcionalidades já implementadas sem justificativa.

Não faça mudanças destrutivas nos vaults do usuário.

Não comprometa os arquivos originais para simplificar a arquitetura.

Quando houver limitações do ambiente de desenvolvimento, explique claramente e proponha uma solução compatível, sem fingir que a funcionalidade foi concluída.

Mantenha o projeto preparado para implementar todas as fases futuras sem precisar reescrever o núcleo.

# 28. RESULTADO ESPERADO

Construir um sistema de conhecimento pessoal de nível profissional.

O NEXUS deverá ser:

- Visualmente sofisticado.
- Extremamente responsivo.
- Local-first.
- Seguro.
- Confiável.
- Extensível.
- Compatível com Markdown.
- Preparado para sincronização.
- Inteligente.
- Capaz de crescer junto com o usuário.

A experiência final deve combinar a elegância do Obsidian com uma arquitetura moderna, desempenho cuidadosamente otimizado e um ecossistema de conhecimento integrado.

**PRINCIPAL DIRETRIZ: NÃO SACRIFICAR PERFORMANCE, SEGURANÇA OU INTEGRIDADE DOS DADOS PARA ADICIONAR FUNCIONALIDADES OU EFEITOS VISUAIS.**

O objetivo é construir um aplicativo real, sustentável e utilizável diariamente, não apenas um protótipo visual.

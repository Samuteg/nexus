# SaveQueue - Análise Semântica e Comportamental

## Visão Geral

`SaveQueue` é um sistema de salvamento assíncrono que move operações de I/O de escrita de notas para uma thread background (`SaveWorker`). Isso evita stall da interface durante bursts de edição. O sistema implementa coalescência de jobs para a mesma nota (mantendo apenas o texto mais recente) e fornece feedback assíncrono sobre o sucesso/fracasso de cada escrita.

## API Pública: Ordem, Garantias e Momento de Conclusão

### 1. `submit(job: SaveJob)`

**Ordem**:
- Enfileira o job na fila mpsc do worker
- O job é processado na ordem FIFO dentro de cada batch coalescido
- Se múltiplos jobs para a mesma nota forem enfileirados, apenas o último texto é mantido (via `coalesce()`)

**Garantias**:
- Thread-safe: pode ser chamado de qualquer thread
- O job é enfileirado imediatamente; a escrita real ocorre assincronamente
- O texto mais recente sempre vence na coalescência

**Momento de conclusão**:
- O método retorna imediatamente após enfileirar
- A escrita efetiva ocorre quando o worker processa o job
- O resultado é comunicado via `SaveOutcome` retornado por `drain()` ou `shutdown()`

---

### 2. `cancel(root: &Path, rel: &str)`

**Ordem**:
- Adiciona o caminho completo (root + rel) ao conjunto `cancelled` protegido por Mutex
- O worker verifica esse conjunto antes de cada escrita (função `consume_cancellation()`)

**Garantias**:
- Thread-safe: trava o Mutex para inserção
- Paths inválidos são ignorados silenciosamente (erro em `vault::safe_join`)
- A remoção do conjunto ocorre quando o job correspondente é processado

**Momento de conclusão**:
- O método retorna imediatamente após registrar a cancelamento
- A escrita é efetivamente cancelada quando o worker processa o job e encontra o path no conjunto `cancelled`

---

### 3. `drain() -> Vec<SaveOutcome>`

**Ordem**:
- Consome todos os outcomes disponíveis na fila mpsc de resultados
- Não bloqueia; usa `try_iter()`

**Garantias**:
- Thread-safe: operações de canal são thread-safe
- Retorna outcomes na ordem em que foram produzidos pelo worker
- Outcomes são removidos da fila após serem consumidos

**Momento de conclusão**:
- O método retorna imediatamente com todos os outcomes disponíveis
- Outcomes ainda não produzidos não são retornados
- Chamado tipicamente uma vez por frame (UI)

---

### 4. `shutdown() -> Vec<SaveOutcome>`

**Ordem**:
1. `drop(tx)` fecha o canal de envio, sinalizando ao worker que não há mais jobs
2. `handle.join()` espera o término da thread worker
3. Consome todos os outcomes restantes na fila de resultados

**Garantias**:
- Completeness: todas as escritas pendentes são concluídas antes do retorno
- Durabilidade: jobs com `sync=true` são garantidos fsync antes do rename
- Thread-safety: manipulação segura de canais e JoinHandle

**Momento de conclusão**:
- O método bloqueia até que:
  - Todos os jobs em andamento terminem
  - Todos os jobs enfileirados sejam processados
  - Todos os outcomes sejam retornados
- Retorna apenas quando o worker terminou completamente

**Uso típico**:
- Durante shutdown do aplicativo (`flush_dirty()`)
- Quando o vault é fechado
- Antes de operações que requerem estado consistente do filesystem

---

### 5. `shutdown_box(self: Box<Self>) -> Vec<SaveOutcome>` (via trait)

**Ordem**:
- Desempacota o Box e chama `shutdown()`
- Consome a ownership do SaveWorker

**Garantias**:
- Permite shutdown através de trait object (`Box<dyn SaveQueueRepository>`)
- Mantém a mesma semântica de `shutdown()`

**Momento de conclusão**:
- Mesmo que `shutdown()`: bloqueia até conclusão completa

---

## Integração com NexusApp

### `wait_for_saves(app: &mut NexusApp)`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs:2305`

**Comportamento**:
```rust
fn wait_for_saves(app: &mut NexusApp) {
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while app.tabs.iter().any(|tab| tab.pending_save.is_some()) {
        app.poll_saves();
        if Instant::now() > deadline {
            panic!("o worker de saves não respondeu a tempo");
        }
    }
}
```

**O que espera**:
- Espera até que todas as tabs não tenham mais `pending_save` marcado
- Isso indica que todos os saves enfileirados foram concluídos e processados
- Polls o worker periodicamente via `poll_saves()`

**Onde é chamado**:
1. `autosave_writes_through_the_worker()` (linha 2340) - teste de integração
2. `a_late_save_does_not_mark_newer_text_as_saved()` (linha 2357) - teste de concorrência
3. `autosave_through_worker_writes_to_disk_and_updates_saved_text()` (linha 2717) - teste de autosave
4. `late_save_does_not_overwrite_newer_text()` (linha 2737) - teste de concorrência

**Timeout**: 5 segundos (hardcoded) - proteção contra deadlocks ou worker travado

---

### `poll_saves()`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs:965`

**Comportamento**:
```rust
pub fn poll_saves(&mut self) {
    let Some(saver) = self.saver.as_ref() else {
        return;
    };
    for outcome in saver.drain() {
        self.apply_save_outcome(outcome);
    }
}
```

**O que faz**:
- Chama `drain()` no SaveWorker para consumir todos os outcomes disponíveis
- Aplica cada outcome via `apply_save_outcome()`
- Atualiza estado das tabs (saved_text, disk_mtime, pending_save, etc.)
- Remove recovery files após saves bem-sucedidos
- Atualiza índice e estado de salvamento

**Quando chamado**:
- Uma vez por frame (UI render loop)
- Antes de operações que precisam de estado consistente
- Em resposta a eventos de usuário que podem afetar saves pendentes

---

### `flush_dirty()`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs:476`

**Comportamento**:
```rust
pub fn flush_dirty(&mut self) {
    let Some(saver) = self.saver.take() else {
        return;
    };
    let Some(root) = self.vault.as_ref().map(|vault| vault.root.clone()) else {
        return;
    };
    for tab in &self.tabs {
        if tab.dirty() || tab.pending_save.is_some() {
            saver.submit(SaveJob {
                root: root.clone(),
                rel: tab.rel.clone(),
                text: tab.text.clone(),
                sync: true,  // <-- fsync garantido
            });
        }
    }
    for outcome in saver.shutdown() {
        self.apply_save_outcome(outcome);
    }
}
```

**Garantias**:
- Durable pass: todos os saves são feitos com `sync=true` (fsync antes do rename)
- Completeness: espera término de todos os jobs antes de retornar
- Atomicidade: ou todos os saves são aplicados ou nenhum (via shutdown completo)

**Quando chamado**:
- Durante shutdown do aplicativo
- Antes de operações que requerem estado consistente do filesystem
- Quando fechando tabs com conteúdo não salvo

---

### `apply_save_outcome(outcome: SaveOutcome)`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs:974`

**Comportamento**:
- Atualiza `saved_text` e `disk_mtime` da tab correspondente
- Remove `pending_save` se o texto salvo corresponde ao texto pendente
- Remove recovery files após saves bem-sucedidos
- Atualiza índice com novo conteúdo
- Limpa `change_at` e `error` em sucesso
- Em erro: registra erro, limpa `pending_save`, mostra toast

**Importante**:
```rust
let confirmed = self.tabs[idx].pending_save.as_deref() == Some(outcome.text.as_str());
```
- Apenas remove `pending_save` se o outcome corresponde ao texto que estava pendente
- Isso previne remoção prematura se o usuário continuou editando durante o save

---

### `cancel_pending_saves(rel: &str)`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs:1041`

**Comportamento**:
- Remove `pending_save` de todas as tabs com path correspondente ou prefixo (para pastas)
- Chama `saver.cancel(root, rel)` para notificar o worker
- Usado antes de trash/rename para evitar ressurreição de arquivos

**Ordem crítica**:
1. `rename_item()`: chama `cancel_pending_saves()` ANTES de renomear
2. `trash_item()`: chama `cancel_pending_saves()` ANTES de mover para lixeira
3. Depois do cancelamento bem-sucedido, operações prosseguem

---

## Fluxo de Coalescência

### Função `coalesce(batch: Vec<SaveJob>) -> Vec<SaveJob>`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-storage/src/save_queue.rs:38`

**Comportamento**:
- Mantém apenas o job mais recente por nota (por `(root, rel)`)
- Preserva a ordem de primeira aparição de cada nota
- `sync` é sticky: se qualquer job no grupo pediu fsync, o sobrevivente também pede
- O texto mais recente sempre vence

**Exemplo**:
```rust
Input:  [job(a.md, "um", false), job(b.md, "outro", false),
         job(a.md, "dois", false), job(a.md, "três", true)]
Output: [job(a.md, "três", true), job(b.md, "outro", false)]
```

---

## Worker Loop

### Função `worker_loop()`

**Localização**: `/home/void/Projects/nexus/app/crates/nexus-storage/src/save_queue.rs:151`

**Fluxo**:
1. Recebe primeiro job da fila
2. Tenta receber jobs adicionais disponíveis (`try_iter()`) para formar um batch
3. Aplica `coalesce()` ao batch
4. Para cada job coalescido:
   - Verifica se foi cancelado (função `consume_cancellation()`)
   - Se cancelado: pula para o próximo job
   - Se não cancelado: escreve a nota via `vault::write_note_at()`
   - Envia outcome para a fila de resultados
5. Repete até a fila de jobs ser fechada (shutdown)

**Importante**:
- A verificação de cancelamento ocorre ANTES da escrita
- Se um job foi cancelado, ele nunca toca o filesystem
- A escrita é feita com ou sem `sync` conforme especificado no job coalescido

---

## Testes de Integração (UI)

### `autosave_writes_through_the_worker()`
- Enfileira um save via `save_tab()`
- Verifica que `pending_save` é marcado
- Chama `wait_for_saves()`
- Confirma que o arquivo no disco foi atualizado
- Confirma que `saved_text` e `pending_save` foram limpos

### `a_late_save_does_not_mark_newer_text_as_saved()`
- Enfileira um save com texto "versão A"
- Continua editando para "versão B"
- Chama `wait_for_saves()`
- Confirma que o disco tem "versão A" (o que foi enfileirado)
- Confirma que a tab ainda está dirty com "versão B"
- Demonstra que saves são baseados no texto enfileirado, não no texto atual

### `flush_dirty_persists_every_pending_note_before_exiting()`
- Enfileira um save
- Chama `flush_dirty()`
- Confirma que o arquivo foi salvo
- Demonstra que `flush_dirty()` é o caminho durable para shutdown

### `close_tab_with_pending_save_flushes_sync_and_removes_tab()`
- Fecha uma tab com conteúdo não salvo
- Confirma que o save síncrono ocorreu antes do fechamento
- Demonstra que fechar tabs com conteúdo dirty faz save automático

### `trash_cancels_a_pending_save_instead_of_resurrecting_the_note()`
- Enfileira um save
- Move a nota para lixeira (que chama `cancel_pending_saves()`)
- Confirma que o arquivo não ressuscita na lixeira
- Demonstra que cancelamento remove jobs pendentes antes da operação

### `rename_item_requeues_dirty_tabs_after_renaming()`
- Enfileira um save
- Renomeia a nota (que chama `cancel_pending_saves()`)
- Confirma que o save pendente é recriado com o texto atualizado
- Demonstra que rename re-enfileira tabs dirty após a operação

---

## Testes Unitários (SaveWorker)

### `coalesces_repeated_jobs_keeping_the_last_text()`
- Verifica que múltiplos jobs para a mesma nota são coalescidos
- Confirma que o texto mais recente vence
- Confirma que `sync` sticky é preservado

### `writes_notes_and_reports_the_new_mtime()`
- Spawna um SaveWorker
- Enfileira jobs para duas notas diferentes
- Chama `shutdown()`
- Confirma que ambas as notas foram escritas
- Confirma que outcomes contêm mtime válido

### `reports_errors_instead_of_panicking()`
- Enfileira um job com path inválido (../fora.md)
- Chama `shutdown()`
- Confirma que o outcome contém erro
- Confirma que nenhum arquivo foi criado fora do vault

### `cancelled_jobs_are_dropped_without_touching_the_disk()`
- Cancela um job antes de enfileirar
- Enfileira o job cancelado
- Chama `shutdown()`
- Confirma que apenas o job não cancelado foi escrito
- Confirma que o arquivo cancelado não existe no disco

### `leaves_no_temporary_files_behind()`
- Enfileira um job
- Chama `shutdown()`
- Verifica que nenhum arquivo temporário (nexus-tmp*) permaneceu
- Demonstra que o worker limpa seus temporários

---

## Resumo de Semântica

| Operação | Thread-safe | Bloqueante | Garante fsync | Completeness | Uso típico |
|----------|-------------|------------|---------------|--------------|-------------|
| `submit()` | ✅ Sim | ❌ Não | ❌ Não | ❌ Parcial | Enfileirar saves |
| `cancel()` | ✅ Sim | ❌ Não | ❌ Não | ❌ Parcial | Pré-trash/rename |
| `drain()` | ✅ Sim | ❌ Não | ❌ Não | ❌ Parcial | UI frame loop |
| `shutdown()` | ✅ Sim | ✅ Sim | ✅ (se sync=true) | ✅ Completa | Shutdown app |
| `shutdown_box()` | ✅ Sim | ✅ Sim | ✅ (se sync=true) | ✅ Completa | Via trait object |

---

## Contrato do Trait `SaveQueueRepository`

```rust
pub trait SaveQueueRepository: Send {
    fn submit(&self, job: SaveJob);
    fn cancel(&self, root: &Path, rel: &str);
    fn drain(&self) -> Vec<SaveOutcome>;
    fn shutdown_box(self: Box<Self>) -> Vec<SaveOutcome>;
}
```

**Restrições**:
- `Send` mas não `Sync` (devido a `mpsc::Receiver` em `SaveWorker`)
- `shutdown_box` consome a ownership para evitar downcast/Any

---

## Pontos de Atenção

1. **Ordem de operações crítica**:
   - `cancel_pending_saves()` DEVE ser chamado ANTES de trash/rename
   - Isso previne que saves em voo ressuscitem arquivos apagados/renomeados

2. **Coalescência vs. concorrência**:
   - Se usuário digita rápido, múltiplos saves são coalescidos
   - Apenas o texto no momento do enfileiramento é salvo
   - Edições após o enfileiramento não afetam o save em andamento

3. **Timeout em `wait_for_saves()`**:
   - 5 segundos é um limite conservador
   - Panic se o worker não responder é intencional (detecta deadlock)

4. **Durabilidade vs. performance**:
   - `flush_dirty()` usa `sync=true` para fsync garantido
   - `save_tab()` usa `sync=false` para performance (autosave)
   - Trade-off: durabilidade custa performance

5. **State consistency**:
   - `apply_save_outcome()` só atualiza tabs que ainda existem
   - Tabs fechadas/trashed durante saves não são atualizadas
   - Isso previne race conditions

---

## Referências Cruzadas

- `/home/void/Projects/nexus/app/crates/nexus-storage/src/save_queue.rs` - Implementação principal
- `/home/void/Projects/nexus/app/crates/nexus-storage/src/repository.rs` - Trait e factory
- `/home/void/Projects/nexus/app/crates/nexus-ui/src/app.rs` - Integração com UI
- Testes em `nexus-ui/src/app.rs` - Testes de integração
- Testes em `nexus-storage/src/save_queue.rs` - Testes unitários

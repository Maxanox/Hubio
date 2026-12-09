//! Protocole d'événements **des agents** Hubio, inspiré
//! d'[AG-UI](https://docs.ag-ui.com) (Agent-User Interaction).
//!
//! Ces événements ne décrivent qu'une chose : ce qu'un agent fait sur une
//! tâche (ses tours, ses messages, ses appels d'outils, les accords qu'il
//! attend, son budget). Ce n'est pas un bus d'événements général de l'OS.
//!
//! L'interface ne parle qu'au cœur. Pour montrer ce que fait une tâche, elle
//! lit son **fil** : une suite d'événements typés, tirée du journal de la
//! tâche (la source de vérité, voir `hubio-core::journal`). Le cœur expose
//! ce fil par la méthode `task_stream` ; cette crate en définit la forme et
//! la traduction, sans entrée-sortie et sans dépendre du cœur.
//!
//! - [`EventKind`] : le vocabulaire. Les familles viennent d'AG-UI : cycle
//!   de vie (`run_started`, `run_finished`, `run_error`, `step_*`), messages
//!   (`text_message_start/content/end`), appels d'outils
//!   (`tool_call_start/args/end/result`), état (`state_snapshot`,
//!   `state_delta` en JSON Patch), extension (`custom`, `raw`). Hubio ajoute
//!   ce qu'AG-UI n'a pas : suspension et reprise (`run_suspended`,
//!   `run_resumed`), exécution par le cœur (`tool_call_running`) et
//!   approbations (`approval_requested`, `approval_resolved`,
//!   `action_denied`).
//! - [`Projector`] : traduit le journal d'une tâche en fil. Déterministe :
//!   rejouer le journal redonne le même fil, donc un client reprend avec
//!   `after` = le dernier `seq` reçu.
//! - [`Thread`] : le côté client, qui replie le fil en messages, appels
//!   d'outils, approbations et état. L'interface fait la même chose en
//!   TypeScript (`ui/src/lib/agent-events.ts`).
//! - [`patch`] : le JSON Patch des deltas d'état.
//!
//! Ce qui diffère d'AG-UI, et pourquoi :
//!
//! - **Pas de transport.** AG-UI relie un agent à son interface (souvent en
//!   SSE). Chez Hubio, l'agent ne parle jamais à l'interface : le cœur est
//!   entre les deux et décide de tout. Le fil passe par le pont `hubio://`
//!   comme les autres méthodes.
//! - **Tiré du journal, pas émis par l'agent.** Un agent ne peut rien écrire
//!   dans le fil qui ne soit passé par le cœur ; ce que l'interface montre
//!   est ce qui est arrivé.
//! - **Noms en `snake_case`** comme le reste du protocole Hubio, et un champ
//!   `seq` sur chaque événement pour reprendre.
//!
//! La version du protocole est [`PROTOCOL_VERSION`] ; la spec de référence
//! est `wit/hubio.wit` (interface `agent-events`), le guide `docs/evenements-agents.md`.

mod event;
pub mod patch;
mod projector;
mod thread;

pub use event::{
    Event, EventKind, Role, RunOutcome, RunStatus, SuspendReason, TaskView, ToolStatus,
};
pub use projector::{Projector, project, project_after};
pub use thread::{Approval, Item, Message, Thread, ToolCall};

/// Version du protocole d'événements des agents. Elle change quand un événement change
/// de forme ; en ajouter un nouveau ne la change pas (les clients ignorent
/// les types inconnus).
pub const PROTOCOL_VERSION: &str = "0.1.0";

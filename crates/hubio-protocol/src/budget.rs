//! Budget d'une tâche, à plusieurs dimensions : actions, tours de modèle,
//! tokens, coût, durée.
//!
//! Trois compteurs de même forme ([`Budget`]) : `limits` (0 = pas de limite),
//! `spent` (consommé et réglé) et `reserved` (promis, pas encore réglé). Une
//! opération **réserve** avant de commencer, puis **règle** à la fin : la
//! réservation est libérée et la consommation réelle passe dans `spent`.
//! Une opération n'est permise que si `spent + reserved + demande` tient dans
//! les limites.
//!
//! Aujourd'hui seules les actions (une par capability autorisée, réglée au
//! compte rendu de l'agent) et la durée sont consommées. Tours, tokens et coût
//! le seront par les appels de modèle (étape 4 du plan du harness).
//!
//! Un budget épuisé ne refuse plus la tâche pour de bon : il la **suspend**,
//! et `extend_budget` la relance.
//!
//! Ce module vit dans `hubio-protocol` parce que ces calculs sont purs : le
//! cœur les applique, et `hubio-agent-events` en a besoin pour suivre les limites
//! d'une tâche sans dépendre du cœur.

use serde::{Deserialize, Serialize};

pub use crate::protocol::Budget;

/// Une dimension du budget, pour dire laquelle est épuisée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Actions,
    Turns,
    Tokens,
    CostMicro,
    WallMs,
}

impl Dimension {
    pub fn label(self) -> &'static str {
        match self {
            Self::Actions => "actions",
            Self::Turns => "tours",
            Self::Tokens => "tokens",
            Self::CostMicro => "coût",
            Self::WallMs => "durée",
        }
    }
}

/// Somme, dimension par dimension (sans débordement).
pub fn add(a: &Budget, b: &Budget) -> Budget {
    Budget {
        actions: a.actions.saturating_add(b.actions),
        turns: a.turns.saturating_add(b.turns),
        tokens: a.tokens.saturating_add(b.tokens),
        cost_micro: a.cost_micro.saturating_add(b.cost_micro),
        wall_ms: a.wall_ms.saturating_add(b.wall_ms),
    }
}

/// Différence, dimension par dimension, bornée à 0.
pub fn sub(a: &Budget, b: &Budget) -> Budget {
    Budget {
        actions: a.actions.saturating_sub(b.actions),
        turns: a.turns.saturating_sub(b.turns),
        tokens: a.tokens.saturating_sub(b.tokens),
        cost_micro: a.cost_micro.saturating_sub(b.cost_micro),
        wall_ms: a.wall_ms.saturating_sub(b.wall_ms),
    }
}

/// Ajoute `extra` aux limites. Une dimension sans limite (0) le reste.
pub fn extend(limits: &Budget, extra: &Budget) -> Budget {
    let grow = |limit: u64, extra: u64| {
        if limit == 0 {
            0
        } else {
            limit.saturating_add(extra)
        }
    };
    Budget {
        actions: grow(limits.actions.into(), extra.actions.into())
            .try_into()
            .unwrap_or(u32::MAX),
        turns: grow(limits.turns.into(), extra.turns.into())
            .try_into()
            .unwrap_or(u32::MAX),
        tokens: grow(limits.tokens, extra.tokens),
        cost_micro: grow(limits.cost_micro, extra.cost_micro),
        wall_ms: grow(limits.wall_ms, extra.wall_ms),
    }
}

/// La première dimension où `committed + ask` dépasse `limits`, s'il y en
/// a une. `committed` = consommé + réservé.
pub fn exceeds(limits: &Budget, committed: &Budget, ask: &Budget) -> Option<Dimension> {
    let over =
        |limit: u64, committed: u64, ask: u64| limit != 0 && committed.saturating_add(ask) > limit;
    if over(
        limits.actions.into(),
        committed.actions.into(),
        ask.actions.into(),
    ) {
        Some(Dimension::Actions)
    } else if over(
        limits.turns.into(),
        committed.turns.into(),
        ask.turns.into(),
    ) {
        Some(Dimension::Turns)
    } else if over(limits.tokens, committed.tokens, ask.tokens) {
        Some(Dimension::Tokens)
    } else if over(limits.cost_micro, committed.cost_micro, ask.cost_micro) {
        Some(Dimension::CostMicro)
    } else if over(limits.wall_ms, committed.wall_ms, ask.wall_ms) {
        Some(Dimension::WallMs)
    } else {
        None
    }
}

/// Une action, pour réserver.
pub const ONE_ACTION: Budget = Budget {
    actions: 1,
    turns: 0,
    tokens: 0,
    cost_micro: 0,
    wall_ms: 0,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(n: u32) -> Budget {
        Budget {
            actions: n,
            ..Budget::default()
        }
    }

    #[test]
    fn zero_means_no_limit() {
        let limits = Budget {
            actions: 2,
            ..Budget::default()
        };
        assert_eq!(exceeds(&limits, &actions(1), &ONE_ACTION), None);
        assert_eq!(
            exceeds(&limits, &actions(2), &ONE_ACTION),
            Some(Dimension::Actions)
        );
        let huge = Budget {
            tokens: 1_000_000,
            ..Budget::default()
        };
        assert_eq!(exceeds(&limits, &Budget::default(), &huge), None);
    }

    #[test]
    fn extend_keeps_unlimited_dimensions_unlimited() {
        let limits = Budget {
            actions: 2,
            ..Budget::default()
        };
        let extra = Budget {
            actions: 3,
            tokens: 50,
            ..Budget::default()
        };
        let grown = extend(&limits, &extra);
        assert_eq!(grown.actions, 5);
        assert_eq!(grown.tokens, 0);
    }

    #[test]
    fn add_and_sub_saturate() {
        assert_eq!(sub(&actions(1), &actions(3)).actions, 0);
        assert_eq!(add(&actions(u32::MAX), &actions(1)).actions, u32::MAX);
    }
}

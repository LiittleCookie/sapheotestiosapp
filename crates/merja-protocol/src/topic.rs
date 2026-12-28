//! Changement de sujet : l'outil le signale, l'utilisateur décide.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::sessions::Session;

/// Sujet proposé à part. Texte écrit par une IA : à montrer tel quel, sans l'interpréter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SessionTopic {
    /// 80 caractères au plus, sur une ligne.
    pub title: String,
    /// La demande à traiter, 8 000 caractères au plus.
    pub request: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TopicState {
    pub topic: Option<SessionTopic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopicAction {
    /// Ouvre une session neuve qui continue celle-ci, avec la demande.
    Open,
    /// L'outil traite la demande ici.
    Stay,
    /// Retire la carte sans rien écrire.
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct DecideTopic {
    pub action: TopicAction,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct TopicOutcome {
    /// La session ouverte par `open`.
    pub session: Option<Session>,
}

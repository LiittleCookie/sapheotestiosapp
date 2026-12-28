//! Reprise : le point d'une conversation, écrit pour la continuer dans une nouvelle session.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecapState {
    #[default]
    #[serde(rename = "none")]
    Absent,
    /// La demande est partie, ou attend la fin du tour.
    Writing,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecapSource {
    /// Écrite par l'outil de la session.
    Agent,
    /// Tirée de la conversation par Merja, sans IA.
    Merja,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Recap {
    pub state: RecapState,
    pub source: Option<RecapSource>,
    pub text: Option<String>,
    pub created_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AskRecap {
    /// Absent : Merja choisit, l'outil s'il peut répondre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<RecapSource>,
}

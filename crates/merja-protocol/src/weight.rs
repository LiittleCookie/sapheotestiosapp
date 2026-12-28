//! Ce que pèse une session avant tout travail, et ce qu'on lui retire. Capacité `projects.weight`.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightSource {
    /// Donné par l'outil.
    Measured,
    /// Calculé d'après la longueur du texte.
    Estimated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct WeightAmount {
    pub tokens: u64,
    pub source: WeightSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightKind {
    /// Consignes propres à l'outil.
    System,
    /// Ses outils intégrés.
    Tools,
    /// `CLAUDE.md`, `AGENTS.md`…
    Instructions,
    Skills,
    Mcp,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightAdvice {
    /// Pas servi une fois dans ce projet, sur assez de sessions pour le dire.
    NeverUsed,
    /// Listé deux fois au départ.
    Duplicate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct WeightItem {
    pub name: String,
    /// `null` : inconnu.
    pub amount: Option<WeightAmount>,
    pub path: Option<String>,
    /// Coupé pour ce projet. `amount` est alors le dernier poids connu.
    pub off: bool,
    pub can_cut: bool,
    /// Sessions de ce projet qui s'en sont servies, parmi `sessions`. `null` : inconnu.
    pub used: Option<u32>,
    pub advice: Option<WeightAdvice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct WeightPart {
    pub kind: WeightKind,
    pub amount: Option<WeightAmount>,
    /// Du plus lourd au plus léger.
    pub items: Vec<WeightItem>,
}

/// Contexte réel de la première réponse de la dernière session, lu dans son journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FirstReply {
    pub tokens: u64,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightState {
    Ready,
    Measuring,
    /// Jamais mesuré, ou la mesure n'a rien rendu.
    Missing,
    /// Cet outil n'a pas encore de session dans ce projet, et ne dit rien sans elle.
    NeedsSession,
    /// Cet outil ne le dit pas.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Weight {
    /// `claude`, `codex`, ou un outil du catalogue.
    pub tool: String,
    pub account_id: Option<String>,
    pub state: WeightState,
    pub total: Option<WeightAmount>,
    pub first: Option<FirstReply>,
    /// Sessions de ce projet relues pour `used`, sur 30 jours.
    pub sessions: Option<u32>,
    pub measured_at_ms: Option<i64>,
    pub parts: Vec<WeightPart>,
}

/// Ce qui est coupé pour un outil dans un projet, en entier : une liste vide rétablit tout.
/// Vaut pour les sessions ouvertes ou rouvertes ensuite.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SetCuts {
    pub tool: String,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub mcp: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
}

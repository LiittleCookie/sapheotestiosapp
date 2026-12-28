//! Modèles et effort proposés à l'ouverture d'une session, et effort d'une session en cours.
//! Capacités `sessions.advice` et `sessions.effort`.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::sessions::SessionKind;

/// Ce qui va être ouvert : `POST /v1/launch-options`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LaunchRequest {
    pub kind: SessionKind,
    /// Outil du catalogue, pour le genre `assistant`.
    #[serde(default)]
    pub assistant: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
    /// Dossier de départ. Par défaut, le home.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Modèle choisi, dans les mots de l'outil.
    #[serde(default)]
    pub model: Option<String>,
    /// Demande en cours d'écriture, pour le conseil. Ni gardée ni journalisée.
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LaunchOptions {
    /// Vide si l'outil ne les donne pas.
    pub models: Vec<ModelChoice>,
    /// Celui qui sera pris.
    pub model: Option<String>,
    /// `null` : l'outil n'a pas ce réglage, ou on n'en sait rien.
    pub effort: Option<LaunchEffort>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Ancien modèle, à ranger à part.
    pub older: bool,
}

/// Place d'un niveau, du plus léger au plus poussé, commune à tous les outils.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffortStep {
    Off,
    Light,
    Medium,
    Strong,
    Stronger,
    Max,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EffortLevel {
    /// Nom donné par l'outil, à lui renvoyer.
    pub id: String,
    pub step: Option<EffortStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LaunchEffort {
    /// Du plus léger au plus poussé.
    pub levels: Vec<EffortLevel>,
    /// Appliqué si on ne demande rien.
    pub current: Option<String>,
    /// Enregistré par l'utilisateur dans l'outil.
    pub saved: Option<String>,
    pub advice: Option<EffortAdvice>,
    /// Niveau à montrer comme choisi : l'enregistré, sinon le conseillé, sinon celui du modèle.
    pub chosen: EffortChoice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EffortAdvice {
    pub level: String,
    pub reason: AdviceReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AdviceReason {
    SmallChange,
    Draft,
    Question,
    Feature,
    Bug,
    EdgeCases,
    Refactor,
    Tests,
    Design,
    Security,
    Performance,
    Large,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EffortChoice {
    pub level: Option<String>,
    pub from: ChosenFrom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChosenFrom {
    Saved,
    /// Le seul cas où le client envoie `effort` sans que l'utilisateur ait touché un niveau.
    Advice,
    Model,
}

/// Effort d'une session en cours : `GET /v1/sessions/{id}/effort`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SessionEffort {
    pub levels: Vec<EffortLevel>,
    pub current: Option<String>,
    pub cache: CacheEffect,
    pub scope: EffortScope,
}

/// Ce que devient la conversation déjà lue par le modèle quand l'effort change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CacheEffect {
    Kept,
    /// Tout est relu au prochain message.
    Lost,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffortScope {
    Session,
    /// Le changement devient aussi le réglage par défaut de l'outil.
    Default,
}

/// `POST /v1/sessions/{id}/effort`. Refus : `effort_unavailable`, `invalid_effort`, `session_busy`,
/// `effort_needs_default`, `effort_unchanged_screen`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SetEffort {
    pub level: String,
    /// Accord pour que ce niveau devienne le réglage par défaut de l'outil.
    #[serde(default)]
    pub as_default: bool,
}

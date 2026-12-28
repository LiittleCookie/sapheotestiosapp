//! Preuve de fin : ce qui a vraiment tourné après la dernière modification du code, lu dans la session
//! et jamais dans ce que l'outil affirme. Dans le doute, « non confirmé ».
//!
//! `GET /v1/sessions/{id}/proofs` ; `POST /v1/sessions/{id}/proofs/run` demande à l'outil, par la file,
//! de lancer ce qui n'est pas prouvé. Capacité `sessions.proofs`. L'événement `changed` de sujet
//! `chat` invite à relire.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofKind {
    Tests,
    Types,
    Lint,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProofState {
    /// Lancé après la dernière modification, avec pour lui-même le code de sortie 0.
    Passed,
    Failed,
    /// Le code a été modifié depuis.
    Stale,
    /// Le projet a ce contrôle, qui n'a pas été lancé.
    NotRun,
    /// Lancé, mais rien ne prouve son résultat.
    Unconfirmed,
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Proof {
    pub kind: ProofKind,
    pub state: ProofState,
    /// Commande lancée, abrégée.
    pub label: Option<String>,
    pub at_ms: Option<i64>,
    pub passed: Option<u32>,
    pub failed: Option<u32>,
    pub skipped: Option<u32>,
    /// Une partie seulement : un fichier, un filtre, un paquet.
    pub partial: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Proofs {
    /// Dernière modification du code, si elle est datée.
    pub changed_at_ms: Option<i64>,
    /// Vide si la session n'a pas modifié de code, ou tant que l'outil travaille.
    pub items: Vec<Proof>,
}

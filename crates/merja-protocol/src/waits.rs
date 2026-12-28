//! Attentes : Merja surveille à la place de l'outil, et lui écrit quand c'est fini.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitEvent {
    /// Les contrôles d'une pull request. `target` : son numéro.
    Checks,
    /// Un port local qui répond. `target` : le port.
    Port,
    /// Une autre session qui a fini. `target` : son nom ou son identifiant.
    Session,
    /// Une commande lancée par `via-merja`. `target` : l'identifiant du lancement.
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AddWait {
    pub event: WaitEvent,
    pub target: String,
    /// 60 par défaut, 720 au plus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// 100 caractères au plus, rappelés dans l'avis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Wait {
    pub id: String,
    pub event: WaitEvent,
    /// À montrer : numéro de la PR, port, nom de la session ou commande.
    pub target: String,
    pub created_at_ms: i64,
    /// Échéance.
    pub until_ms: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Waits {
    /// De la plus ancienne à la plus récente.
    pub items: Vec<Wait>,
}

/// Une attente enregistrée, ou son résultat si c'était déjà fait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct WaitAnswer {
    pub wait: Option<Wait>,
    pub result: Option<String>,
}

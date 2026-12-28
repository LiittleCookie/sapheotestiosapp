//! Notifications d'un iPhone : clé du compte développeur, inscription de l'appareil, activité en cours.
//!
//! L'agent parle à Apple avec la clé qu'on lui a confiée, ou passe par le relais de l'éditeur de l'app. Ce qu'il
//! envoie est chiffré avec une clé créée par l'iPhone : ni l'un ni l'autre ne peut le lire.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Serveur d'Apple qui connaît le jeton : une app lancée par Xcode n'a pas le même que celle de
/// TestFlight ou de l'App Store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PushEnvironment {
    Sandbox,
    Production,
}

/// Clé APNs du compte développeur : `PUT /v1/push/key`. Jamais rendue ensuite.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct PushKey {
    /// Dix caractères, affichés par Apple à côté de la clé.
    pub key_id: String,
    /// Identifiant de l'équipe, dix caractères.
    pub team_id: String,
    /// Contenu du fichier `.p8`.
    pub pem: String,
}

impl std::fmt::Debug for PushKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PushKey").field("key_id", &self.key_id).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PushKeyInfo {
    pub key_id: String,
    pub team_id: String,
}

/// Quand l'appareil veut être prévenu. Ne plus l'être du tout : `DELETE /v1/push/device`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PushWhen {
    /// Même app fermée.
    #[default]
    Always,
    /// Tant que l'app est ouverte, à l'écran ou en arrière-plan. L'agent la réveille et elle montre elle-même :
    /// fermée par l'utilisateur, iOS ne la réveille plus et rien ne s'affiche.
    Running,
}

/// Ce que l'utilisateur veut recevoir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct PushPreferences {
    /// Activité en direct : Dynamic Island et écran verrouillé.
    pub activity: bool,
    /// Questions et autorisations.
    pub asks: bool,
    /// Un agent a fini.
    pub done: bool,
    /// Un compte a atteint sa limite.
    pub limits: bool,
    /// Capacité `push.when`.
    pub when: PushWhen,
}

impl Default for PushPreferences {
    fn default() -> Self {
        Self { activity: true, asks: true, done: true, limits: true, when: PushWhen::Always }
    }
}

/// Son de chaque notification : un fichier livré avec l'app, ou `null` pour une notification muette.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct PushSounds {
    /// Une question ou une autorisation attend.
    pub asks: Option<String>,
    /// Un agent a fini.
    pub done: Option<String>,
    /// Un compte a atteint sa limite.
    pub error: Option<String>,
}

/// Relais de l'éditeur de l'app, qui signe à la place d'un serveur sans clé APNs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PushRelay {
    /// Nom d'hôte, joint en HTTPS.
    pub host: String,
    /// Accordé par le relais à l'app de cet appareil. Il ne donne droit qu'à des notifications de cette app.
    pub permit: String,
}

impl std::fmt::Debug for PushRelay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PushRelay").field("host", &self.host).finish_non_exhaustive()
    }
}

/// Inscription de l'appareil qui appelle : `PUT /v1/push/device`. Remplace la précédente.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct PushDevice {
    pub environment: PushEnvironment,
    /// Identifiant de l'app.
    pub bundle: String,
    /// Clé AES de 256 bits créée par l'appareil, en base64.
    pub seal_key: String,
    /// Jeton des notifications ordinaires. Absent si l'utilisateur les a refusées.
    #[serde(default)]
    pub alert_token: Option<String>,
    /// Jeton qui permet de lancer une activité app fermée.
    #[serde(default)]
    pub start_token: Option<String>,
    #[serde(default)]
    pub preferences: PushPreferences,
    /// Absent : le son d'iOS, comme avant la capacité `push.sounds`.
    #[serde(default)]
    pub sounds: Option<PushSounds>,
    /// Capacité `push.relay`. Ne sert que si le serveur n'a pas de clé APNs.
    #[serde(default)]
    pub relay: Option<PushRelay>,
}

impl std::fmt::Debug for PushDevice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushDevice")
            .field("environment", &self.environment)
            .field("bundle", &self.bundle)
            .field("alert", &self.alert_token.is_some())
            .field("start", &self.start_token.is_some())
            .field("preferences", &self.preferences)
            .field("relay", &self.relay)
            .finish_non_exhaustive()
    }
}

/// Activité affichée par l'appareil : `PUT /v1/push/activity`. Sans jeton : elle est terminée.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct PushActivity {
    #[serde(default)]
    pub token: Option<String>,
    /// Début de l'activité : iOS les arrête toutes après huit heures.
    pub started_at_ms: i64,
    /// L'utilisateur l'a retirée d'un geste : l'agent n'en lance plus avant que l'app en montre une nouvelle.
    #[serde(default)]
    pub dismissed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PushStatus {
    /// Clé enregistrée, sans son contenu.
    pub key: Option<PushKeyInfo>,
    /// Cet appareil est inscrit.
    pub registered: bool,
    /// L'agent connaît le jeton d'une activité affichée par cet appareil.
    pub activity: bool,
    /// Sans clé sur ce serveur, les envois à cet appareil passent par le relais. Capacité `push.relay`.
    #[serde(default)]
    pub relay: bool,
    pub last: Option<PushOutcome>,
}

/// Dernier envoi pour cet appareil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PushOutcome {
    pub at_ms: i64,
    pub accepted: bool,
    /// Raison donnée par Apple (`BadDeviceToken`…) ou par le relais (`BadPermit`…), ou `unreachable`.
    pub reason: Option<String>,
}

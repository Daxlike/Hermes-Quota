//! Format de `%APPDATA%\HermesQuotaTray\config.json` : lecture tolerante du
//! fichier de la version 1.3.0 et ecriture des memes cles, plus la liste des
//! fournisseurs affiches.

use serde_json::{json, Value};

use crate::core::auth::validate_base_url;
use crate::core::text::DisplayMode;

/// Aucun serveur par defaut : chaque installation saisit l'adresse de son propre Hermes.
pub const DEFAULT_BASE_URL: &str = "";
pub const DEFAULT_REFRESH_MINUTES: u32 = 5;
pub const MIN_REFRESH_MINUTES: u32 = 1;
pub const MAX_REFRESH_MINUTES: u32 = 120;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub base_url: String,
    pub refresh_minutes: u32,
    pub widget_enabled: bool,
    pub widget_x: Option<i32>,
    pub widget_attach: bool,
    pub display_mode: DisplayMode,
    /// Slugs explicitement affiches, meme sans donnees de quota.
    pub shown_providers: Vec<String>,
    /// Slugs explicitement masques.
    pub hidden_providers: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            base_url: DEFAULT_BASE_URL.to_string(),
            refresh_minutes: DEFAULT_REFRESH_MINUTES,
            widget_enabled: true,
            widget_x: None,
            widget_attach: true,
            display_mode: DisplayMode::Restant,
            shown_providers: Vec::new(),
            hidden_providers: Vec::new(),
        }
    }
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn bool_of(value: Option<&Value>, fallback: bool) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => text.trim().to_lowercase() != "false",
        Some(Value::Number(number)) => number.as_f64().map(|v| v != 0.0).unwrap_or(fallback),
        _ => fallback,
    }
}

fn int_of(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(number)) => number.as_i64().or_else(|| number.as_f64().map(|v| v as i64)),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn slugs_of(value: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(Value::Array(items)) = value {
        for item in items {
            if let Some(text) = item.as_str() {
                let trimmed = text.trim();
                if !trimmed.is_empty() && !out.iter().any(|slug| slug == trimmed) {
                    out.push(trimmed.to_string());
                }
            }
        }
    }
    out
}

impl Config {
    /// Lecture tolerante : une cle absente ou invalide garde la valeur par defaut.
    pub fn from_json(payload: &Value) -> Config {
        let mut config = Config::default();

        let url = text_of(payload.get("BaseUrl"));
        if !url.trim().is_empty() {
            // Une BaseUrl refusee laisse la valeur par defaut : le jeton Bearer
            // ne doit jamais partir en clair.
            if let Some(valid) = validate_base_url(&url) {
                config.base_url = valid;
            }
        }

        if let Some(minutes) = int_of(payload.get("RefreshMinutes")) {
            if (MIN_REFRESH_MINUTES as i64..=MAX_REFRESH_MINUTES as i64).contains(&minutes) {
                config.refresh_minutes = minutes as u32;
            }
        }

        config.widget_enabled = bool_of(payload.get("WidgetEnabled"), config.widget_enabled);
        config.widget_attach = bool_of(payload.get("WidgetAttach"), config.widget_attach);

        if let Some(x) = int_of(payload.get("WidgetX")) {
            config.widget_x = Some(x as i32);
        }

        config.display_mode = DisplayMode::resolve(Some(&text_of(payload.get("DisplayMode"))));

        config.shown_providers = slugs_of(payload.get("ShownProviders"));
        config.hidden_providers = slugs_of(payload.get("HiddenProviders"));
        // Une meme entree dans les deux listes : le masquage l'emporte, donc on
        // retire le slug de la liste d'affichage explicite.
        config.shown_providers.retain(|slug| !config.hidden_providers.contains(slug));

        config
    }

    /// Lecture depuis le contenu brut du fichier (JSON invalide : defauts).
    pub fn from_text(text: &str) -> Config {
        match serde_json::from_str::<Value>(text) {
            Ok(payload) => Config::from_json(&payload),
            Err(_) => Config::default(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "BaseUrl": self.base_url,
            "RefreshMinutes": self.refresh_minutes,
            "WidgetEnabled": self.widget_enabled,
            "WidgetX": self.widget_x,
            "WidgetAttach": self.widget_attach,
            "DisplayMode": self.display_mode.key(),
            "ShownProviders": self.shown_providers,
            "HiddenProviders": self.hidden_providers,
        })
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Bascule l'affichage d'un fournisseur dans les listes explicites.
    pub fn toggle_provider(&mut self, slug: &str, currently_shown: bool) {
        self.shown_providers.retain(|item| item != slug);
        self.hidden_providers.retain(|item| item != slug);
        if currently_shown {
            self.hidden_providers.push(slug.to_string());
        } else {
            self.shown_providers.push(slug.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_par_defaut() {
        let config = Config::default();
        assert_eq!(config.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.refresh_minutes, 5);
        assert!(config.widget_enabled);
        assert!(config.widget_attach);
        assert_eq!(config.widget_x, None);
        assert_eq!(config.display_mode, DisplayMode::Restant);
    }

    #[test]
    fn config_de_la_version_1_3_0() {
        let text = r#"{
            "BaseUrl": "https://hermes.example.com/",
            "RefreshMinutes": 10,
            "WidgetEnabled": true,
            "WidgetX": 1420,
            "WidgetAttach": true,
            "DisplayMode": "consommé"
        }"#;
        let config = Config::from_text(text);
        assert_eq!(config.base_url, "https://hermes.example.com");
        assert_eq!(config.refresh_minutes, 10);
        assert!(config.widget_enabled);
        assert_eq!(config.widget_x, Some(1420));
        assert_eq!(config.display_mode, DisplayMode::Consomme);
    }

    #[test]
    fn valeurs_invalides_ignorees() {
        let text = r#"{
            "BaseUrl": "http://clear.text",
            "RefreshMinutes": 999,
            "WidgetEnabled": "false",
            "WidgetX": "beaucoup",
            "WidgetAttach": "false",
            "DisplayMode": "n importe quoi"
        }"#;
        let config = Config::from_text(text);
        assert_eq!(config.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.refresh_minutes, 5);
        assert!(!config.widget_enabled);
        assert_eq!(config.widget_x, None);
        assert!(!config.widget_attach);
        assert_eq!(config.display_mode, DisplayMode::Restant);

        assert_eq!(Config::from_text("pas du json").base_url, DEFAULT_BASE_URL);
        assert_eq!(Config::from_text("{}").refresh_minutes, 5);
    }

    #[test]
    fn bornes_de_rafraichissement() {
        assert_eq!(Config::from_text(r#"{"RefreshMinutes":1}"#).refresh_minutes, 1);
        assert_eq!(Config::from_text(r#"{"RefreshMinutes":120}"#).refresh_minutes, 120);
        assert_eq!(Config::from_text(r#"{"RefreshMinutes":0}"#).refresh_minutes, 5);
        assert_eq!(Config::from_text(r#"{"RefreshMinutes":121}"#).refresh_minutes, 5);
        assert_eq!(Config::from_text(r#"{"RefreshMinutes":"15"}"#).refresh_minutes, 15);
    }

    #[test]
    fn aller_retour_json() {
        let mut config = Config::default();
        config.base_url = "https://192.168.1.20:8443/dash".to_string();
        config.refresh_minutes = 7;
        config.widget_enabled = false;
        config.widget_x = Some(-12);
        config.display_mode = DisplayMode::Consomme;

        let text = config.to_text();
        let back = Config::from_text(&text);
        assert_eq!(back, config);
        assert!(text.contains("\"ShownProviders\""));
        assert!(text.contains("\"HiddenProviders\""));
        assert!(text.contains("\"DisplayMode\": \"consomme\""));
    }

    #[test]
    fn listes_de_fournisseurs() {
        let text = r#"{
            "ShownProviders": ["nous", "ollama-cloud"],
            "HiddenProviders": ["anthropic", "anthropic"]
        }"#;
        let config = Config::from_text(text);
        assert_eq!(config.shown_providers, vec!["nous".to_string(), "ollama-cloud".to_string()]);
        assert_eq!(config.hidden_providers, vec!["anthropic".to_string()]);

        let mut config = Config::default();
        config.toggle_provider("anthropic", true);
        assert_eq!(config.hidden_providers, vec!["anthropic".to_string()]);
        assert!(config.shown_providers.is_empty());
        config.toggle_provider("anthropic", false);
        assert!(config.hidden_providers.is_empty());
        assert_eq!(config.shown_providers, vec!["anthropic".to_string()]);
        config.toggle_provider("anthropic", true);
        assert!(config.shown_providers.is_empty());

        // Un slug present dans les deux listes est retire de l'affichage explicite.
        let both = Config::from_text(r#"{"ShownProviders":["nous"],"HiddenProviders":["nous"]}"#);
        assert!(both.shown_providers.is_empty());
        assert_eq!(both.hidden_providers, vec!["nous".to_string()]);
    }
}

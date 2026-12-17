//! Libelles francais, durees, rythme, noms de fournisseurs, messages d'erreur.
//! Pur : aucune dependance Windows, aucune horloge implicite.

use crate::core::time::{format_ddmm, format_hhmm, Timestamp};

/// Arrondi au plus proche en s'eloignant de zero (comme MidpointRounding.AwayFromZero).
pub fn round_half_away(value: f64) -> i64 {
    if value >= 0.0 {
        (value + 0.5).floor() as i64
    } else {
        (value - 0.5).ceil() as i64
    }
}

/// Traduction francaise des libelles connus, libelle brut sinon.
/// Le separateur est le point median U+00B7, jamais un tiret.
pub fn window_label_fr(label: &str) -> String {
    if label.trim().is_empty() {
        return "Fenêtre".to_string();
    }
    let key = label.trim().to_lowercase();
    let translated = match key.as_str() {
        "current session" | "session" | "5h session" | "5 h session" => Some("Session · 5 h"),
        "current week" | "weekly" | "week" => Some("Semaine"),
        "current week (opus)" => Some("Semaine Opus"),
        "current week (sonnet)" => Some("Semaine Sonnet"),
        "api key quota" => Some("Quota clé API"),
        "monthly credits" => Some("Crédits du mois"),
        "monthly" => Some("Mois"),
        "limite atteinte" => Some("Limite atteinte"),
        _ => None,
    };
    match translated {
        Some(text) => text.to_string(),
        None => label.to_string(),
    }
}

/// Duree nominale d'une fenetre de quota, en heures. `None` si inconnue.
pub fn window_duration_hours(label: &str) -> Option<f64> {
    if label.trim().is_empty() {
        return None;
    }
    let key = label.trim().to_lowercase();
    if key.contains("session") {
        return Some(5.0);
    }
    if key.contains("week") || key.contains("semaine") || key.contains("hebdo") {
        return Some(168.0);
    }
    if key.contains("month") || key.contains("mois") || key.contains("mensuel") {
        return Some(720.0);
    }
    if key.contains("day") || key.contains("jour") || key.contains("quotidien") || key.contains("daily") {
        return Some(24.0);
    }
    None
}

/// Duree lisible : `38 min`, `3,4 h`, `13 h`.
pub fn format_duration_hours(hours: f64) -> String {
    let hours = if hours < 0.0 { 0.0 } else { hours };
    if hours < 1.0 {
        let mut minutes = round_half_away(hours * 60.0);
        if minutes < 1 {
            minutes = 1;
        }
        return format!("{minutes} min");
    }
    let rounded = (hours * 10.0).round() / 10.0;
    if rounded >= 10.0 {
        return format!("{} h", round_half_away(rounded));
    }
    format!("{:.1}", rounded).replace('.', ",") + " h"
}

/// Date de reinitialisation, en heure locale et au format absolu :
/// `Réinitialisation le 18/11 à 04:10`. Inconnue : `Réinitialisation inconnue`.
pub fn format_reset_label(resets_at: Option<Timestamp>, local_offset_seconds: i64) -> String {
    match resets_at {
        Some(ts) => format!(
            "Réinitialisation le {} à {}",
            format_ddmm(ts, local_offset_seconds),
            format_hhmm(ts, local_offset_seconds)
        ),
        None => "Réinitialisation inconnue".to_string(),
    }
}

/// Estimation de rythme pour une fenetre de quota.
#[derive(Debug, Clone, PartialEq)]
pub struct Pace {
    pub has_estimate: bool,
    pub text: String,
    pub hours_left: Option<f64>,
}

impl Pace {
    pub fn none() -> Self {
        Pace { has_estimate: false, text: String::new(), hours_left: None }
    }
}

/// `épuisé dans ~X` quand le rythme predit l'epuisement AVANT la
/// reinitialisation. Rien sinon : plus de mention « tient jusqu'au reset ».
///
/// Rien si le temps ecoule depuis l'ouverture de la fenetre est inferieur a
/// 10 minutes, si `used_percent` est nul ou deja a 100, si le reset est passe
/// ou si la duree nominale est inconnue.
pub fn window_pace(
    label: &str,
    used_percent: Option<f64>,
    resets_at: Option<Timestamp>,
    now: Timestamp,
) -> Pace {
    let used = match used_percent {
        Some(value) => value,
        None => return Pace::none(),
    };
    let resets_at = match resets_at {
        Some(value) => value,
        None => return Pace::none(),
    };
    let duration = match window_duration_hours(label) {
        Some(value) => value,
        None => return Pace::none(),
    };
    if used <= 0.0 || used >= 100.0 {
        return Pace::none();
    }
    let window_start = resets_at.add_hours(-duration);
    let elapsed_hours = window_start.hours_until(now);
    if elapsed_hours < 10.0 / 60.0 {
        return Pace::none();
    }
    let hours_to_reset = now.hours_until(resets_at);
    if hours_to_reset <= 0.0 {
        return Pace::none();
    }
    let rate_per_hour = used / elapsed_hours;
    if rate_per_hour <= 0.0 {
        return Pace::none();
    }
    let remaining = 100.0 - used;
    if remaining <= 0.0 {
        return Pace::none();
    }
    let hours_left = remaining / rate_per_hour;
    if hours_left >= hours_to_reset {
        return Pace::none();
    }
    Pace {
        has_estimate: true,
        text: "épuisé dans ~".to_string() + &format_duration_hours(hours_left),
        hours_left: Some(hours_left),
    }
}

/// Nom lisible d'un fournisseur.
pub fn provider_display_name(slug: &str, name: &str) -> String {
    match slug {
        "anthropic" => return "Claude".to_string(),
        "openai-codex" => return "ChatGPT / Codex".to_string(),
        _ => {}
    }
    if !name.trim().is_empty() {
        return name.to_string();
    }
    if !slug.trim().is_empty() {
        return slug.to_string();
    }
    "Fournisseur".to_string()
}

/// Pastille d'un fournisseur : initiale et cle de couleur (la palette Windows
/// resout la cle en RGB). Aucun logo de marque n'est dessine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderBadge {
    pub initial: String,
    pub key: &'static str,
}

pub fn provider_badge(slug: &str, display_name: &str) -> ProviderBadge {
    let key = match slug {
        "anthropic" => "claude",
        "openai-codex" => "chatgpt",
        "ollama-cloud" => "ollama",
        _ => "other",
    };
    let initial = display_name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "?".to_string());
    ProviderBadge { initial, key }
}

/// Nom court pour le widget de la barre des taches.
pub fn short_provider_name(slug: &str, name: &str) -> String {
    match slug {
        "anthropic" => return "Claude".to_string(),
        "openai-codex" => return "Codex".to_string(),
        "google" => return "Gemini".to_string(),
        "xai" => return "Grok".to_string(),
        "ollama-cloud" => return "Ollama".to_string(),
        _ => {}
    }
    if !name.trim().is_empty() {
        let trimmed = name.trim();
        if trimmed.chars().count() <= 12 {
            return trimmed.to_string();
        }
        let short: String = trimmed.chars().take(11).collect();
        return short + ".";
    }
    if !slug.trim().is_empty() {
        return slug.to_string();
    }
    "IA".to_string()
}

/// Mode d'affichage : `restant` (defaut) ou `consomme`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    Restant,
    Consomme,
}

impl DisplayMode {
    pub fn key(self) -> &'static str {
        match self {
            DisplayMode::Restant => "restant",
            DisplayMode::Consomme => "consomme",
        }
    }

    pub fn resolve(value: Option<&str>) -> DisplayMode {
        match value.map(|text| text.trim().to_lowercase()).as_deref() {
            Some("consomme") | Some("consommé") | Some("consumed") | Some("used") => DisplayMode::Consomme,
            _ => DisplayMode::Restant,
        }
    }
}

/// Pourcentage a afficher selon le mode (la couleur reste basee sur le restant).
pub fn display_percent(remaining: Option<f64>, mode: DisplayMode) -> Option<i64> {
    let remaining = remaining?;
    match mode {
        DisplayMode::Consomme => Some(round_half_away(100.0 - remaining)),
        DisplayMode::Restant => Some(round_half_away(remaining)),
    }
}

/// Message francais d'un code d'erreur interne.
pub fn friendly_error(code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    match code {
        "network" => "Réseau indisponible".to_string(),
        "session-expired" => "Session expirée".to_string(),
        "not-signed-in" => "Non connecté".to_string(),
        "login-timeout" => "Connexion non terminée (délai de 5 min)".to_string(),
        "login-token" => "Connexion refusée par le serveur".to_string(),
        "login-error" => "Connexion impossible".to_string(),
        "login-unavailable" => "Ce serveur n'accepte pas de connexion par navigateur".to_string(),
        "internal" => "Incident interne (voir log.txt)".to_string(),
        other if other.starts_with("http-5") => {
            format!("Erreur du serveur Hermes ({})", &other[5..])
        }
        other if other.starts_with("http-") => format!("Erreur HTTP {}", &other[5..]),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::parse_iso8601;

    #[test]
    fn libelles() {
        assert_eq!(window_label_fr("Current session"), "Session · 5 h");
        assert_eq!(window_label_fr("Session"), "Session · 5 h");
        assert!(window_label_fr("Session").contains('\u{00B7}'), "point median U+00B7");
        assert_eq!(window_label_fr("Current week"), "Semaine");
        assert_eq!(window_label_fr("Weekly"), "Semaine");
        assert_eq!(window_label_fr("Fenetre du mois"), "Fenetre du mois");
        assert_eq!(window_label_fr(""), "Fenêtre");
        assert_eq!(window_label_fr("Monthly credits"), "Crédits du mois");
        assert_eq!(window_label_fr("Current week (opus)"), "Semaine Opus");
        assert_eq!(window_label_fr("API key quota"), "Quota clé API");
    }

    #[test]
    fn durees_nominales() {
        assert_eq!(window_duration_hours("Current session"), Some(5.0));
        assert_eq!(window_duration_hours("Session"), Some(5.0));
        assert_eq!(window_duration_hours("Weekly"), Some(168.0));
        assert_eq!(window_duration_hours("Current week"), Some(168.0));
        assert_eq!(window_duration_hours("Semaine"), Some(168.0));
        assert_eq!(window_duration_hours("Monthly credits"), Some(720.0));
        assert_eq!(window_duration_hours("Alpha"), None);
        assert_eq!(window_duration_hours(""), None);
    }

    #[test]
    fn durees_lisibles() {
        assert_eq!(format_duration_hours(0.625), "38 min");
        assert_eq!(format_duration_hours(3.4), "3,4 h");
        assert_eq!(format_duration_hours(12.6), "13 h");
        assert_eq!(format_duration_hours(0.001), "1 min");
        assert_eq!(format_duration_hours(-2.0), "1 min");
        assert_eq!(format_duration_hours(10.0), "10 h");
    }

    #[test]
    fn dates_de_reinitialisation() {
        assert_eq!(
            format_reset_label(parse_iso8601("2026-11-18T04:10:00Z"), 0),
            "Réinitialisation le 18/11 à 04:10"
        );
        // Decalage local fixe : 04:10 UTC = 05:10 a Paris en hiver.
        assert_eq!(
            format_reset_label(parse_iso8601("2026-11-18T04:10:00Z"), 3600),
            "Réinitialisation le 18/11 à 05:10"
        );
        // Format absolu meme pour un reset proche.
        assert_eq!(
            format_reset_label(parse_iso8601("2026-11-17T14:13:30Z"), 0),
            "Réinitialisation le 17/11 à 14:13"
        );
        assert_eq!(format_reset_label(None, 0), "Réinitialisation inconnue");
    }

    #[test]
    fn rythme() {
        let now = parse_iso8601("2026-11-17T12:00:00Z").unwrap();
        let w = |label: &str, used: Option<f64>, offset: Option<f64>| {
            (label.to_string(), used, offset.map(|h| now.add_hours(h)))
        };

        let (label, used, reset) = w("Session", Some(80.0), Some(2.5));
        let burn = window_pace(&label, used, reset, now);
        assert!(burn.has_estimate);
        assert_eq!(burn.text, "épuisé dans ~38 min");
        assert!((burn.hours_left.unwrap() - 0.625).abs() < 0.01);

        let (label, used, reset) = w("Session", Some(50.0), Some(2.5));
        let hold = window_pace(&label, used, reset, now);
        assert!(!hold.has_estimate, "pas d'epuisement avant le reset : rien");
        assert_eq!(hold.text, "");

        let (label, used, reset) = w("Weekly", Some(60.0), Some(100.0));
        let week = window_pace(&label, used, reset, now);
        assert!(week.has_estimate);
        assert!(week.text.starts_with("épuisé dans ~"));
        assert!(week.hours_left.unwrap() > 40.0);

        let (label, used, reset) = w("Session", Some(0.0), Some(3.0));
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Session", Some(10.0), Some(4.9166667));
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Session", Some(100.0), Some(2.0));
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Session", Some(50.0), None);
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Alpha", Some(50.0), Some(2.0));
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Session", Some(50.0), Some(-1.0));
        assert!(!window_pace(&label, used, reset, now).has_estimate);

        let (label, used, reset) = w("Session", None, Some(2.0));
        assert!(!window_pace(&label, used, reset, now).has_estimate);
        assert_eq!(window_pace(&label, used, reset, now).text, "");
    }

    #[test]
    fn noms() {
        assert_eq!(provider_display_name("anthropic", "Anthropic"), "Claude");
        assert_eq!(provider_display_name("openai-codex", "ChatGPT or Codex Subscription"), "ChatGPT / Codex");
        assert_eq!(provider_display_name("ollama-cloud", "Ollama Cloud"), "Ollama Cloud");
        assert_eq!(provider_display_name("inconnu", ""), "inconnu");
        assert_eq!(provider_display_name("", ""), "Fournisseur");

        assert_eq!(short_provider_name("anthropic", "Anthropic"), "Claude");
        assert_eq!(short_provider_name("openai-codex", "ChatGPT or Codex Subscription"), "Codex");
        assert_eq!(short_provider_name("mistral", "Mistral"), "Mistral");
        assert_eq!(short_provider_name("x", "UnNomTresLongPourLaBarre"), "UnNomTresLo.");
        assert_eq!(short_provider_name("x", ""), "x");
        assert_eq!(short_provider_name("", ""), "IA");
        assert_eq!(short_provider_name("google", "Google"), "Gemini");
    }

    #[test]
    fn pastilles() {
        assert_eq!(provider_badge("anthropic", "Claude").initial, "C");
        assert_eq!(provider_badge("anthropic", "Claude").key, "claude");
        assert_eq!(provider_badge("openai-codex", "ChatGPT / Codex").initial, "C");
        assert_eq!(provider_badge("openai-codex", "ChatGPT / Codex").key, "chatgpt");
        assert_eq!(provider_badge("ollama-cloud", "Ollama Cloud").initial, "O");
        assert_eq!(provider_badge("ollama-cloud", "Ollama Cloud").key, "ollama");
        assert_eq!(provider_badge("mistral", "Mistral").initial, "M");
        assert_eq!(provider_badge("mistral", "Mistral").key, "other");
        assert_eq!(provider_badge("x", "").initial, "?");
    }

    #[test]
    fn mode_et_pourcentages() {
        assert_eq!(DisplayMode::resolve(None), DisplayMode::Restant);
        assert_eq!(DisplayMode::resolve(Some("n importe quoi")), DisplayMode::Restant);
        assert_eq!(DisplayMode::resolve(Some("consomme")), DisplayMode::Consomme);
        assert_eq!(DisplayMode::resolve(Some("consommé")), DisplayMode::Consomme);
        assert_eq!(DisplayMode::resolve(Some("used")), DisplayMode::Consomme);
        assert_eq!(DisplayMode::resolve(Some(" CONSUMED ")), DisplayMode::Consomme);

        assert_eq!(display_percent(Some(93.0), DisplayMode::Restant), Some(93));
        assert_eq!(display_percent(Some(93.0), DisplayMode::Consomme), Some(7));
        assert_eq!(display_percent(None, DisplayMode::Consomme), None);
        assert_eq!(display_percent(Some(0.4), DisplayMode::Restant), Some(0));
        assert_eq!(display_percent(Some(99.6), DisplayMode::Restant), Some(100));
    }

    #[test]
    fn erreurs() {
        assert_eq!(friendly_error("network"), "Réseau indisponible");
        assert_eq!(friendly_error("session-expired"), "Session expirée");
        assert_eq!(friendly_error("not-signed-in"), "Non connecté");
        assert_eq!(friendly_error("login-timeout"), "Connexion non terminée (délai de 5 min)");
        assert_eq!(friendly_error("login-token"), "Connexion refusée par le serveur");
        assert_eq!(friendly_error("login-error"), "Connexion impossible");
        assert_eq!(
            friendly_error("login-unavailable"),
            "Ce serveur n'accepte pas de connexion par navigateur"
        );
        assert_eq!(friendly_error("http-503"), "Erreur du serveur Hermes (503)");
        assert_eq!(friendly_error("http-404"), "Erreur HTTP 404");
        assert_eq!(friendly_error(""), "");
    }
}

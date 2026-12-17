//! Lecture du payload `/api/model/options`, normalisation des fournisseurs,
//! minimum restant, bandes de couleur, infobulle et donnees du widget.

use serde_json::Value;

use crate::core::text::{
    display_percent, provider_display_name, round_half_away, short_provider_name, window_label_fr,
    DisplayMode,
};
use crate::core::time::{parse_iso8601, Timestamp};

/// Bande de couleur d'un quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Green,
    Orange,
    Red,
    Grey,
}

impl Band {
    pub fn key(self) -> &'static str {
        match self {
            Band::Green => "green",
            Band::Orange => "orange",
            Band::Red => "red",
            Band::Grey => "grey",
        }
    }

    /// Vert au dessus de 50 % restant, orange de 20 a 50, rouge en dessous.
    pub fn from_remaining(remaining: Option<f64>) -> Band {
        let value = match remaining {
            Some(value) => value,
            None => return Band::Grey,
        };
        if value > 50.0 {
            Band::Green
        } else if value >= 20.0 {
            Band::Orange
        } else {
            Band::Red
        }
    }
}

/// Une fenetre de quota d'un fournisseur ou d'un compte.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaWindow {
    pub label: String,
    pub label_fr: String,
    pub scope: String,
    pub used_percent: Option<f64>,
    pub remaining_percent: Option<f64>,
    pub resets_at: Option<Timestamp>,
    pub account_label: String,
}

/// Un compte d'un fournisseur (forme `usage.accounts[]`).
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaAccount {
    pub id: String,
    pub label: String,
    pub state: String,
    pub windows: Vec<QuotaWindow>,
}

/// Un fournisseur normalise.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaProvider {
    pub slug: String,
    pub raw_name: String,
    pub display_name: String,
    pub authenticated: bool,
    pub windows: Vec<QuotaWindow>,
    pub accounts: Vec<QuotaAccount>,
}

impl QuotaProvider {
    pub fn has_usage(&self) -> bool {
        !self.windows.is_empty() || !self.accounts.is_empty()
    }

    pub fn status(&self) -> &'static str {
        if !self.authenticated {
            "not-authenticated"
        } else if !self.has_usage() {
            "no-usage"
        } else {
            "ok"
        }
    }
}

fn prop<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object().and_then(|object| object.get(name))
}

/// `[string]$value` de PowerShell : nombre, booleen et chaine sont acceptes.
fn as_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => if *flag { "True".to_string() } else { "False".to_string() },
        _ => String::new(),
    }
}

/// `[double]$value` tolerant : nombre ou chaine numerique, sinon `None`.
fn as_number(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => {
            if text.trim().is_empty() {
                return None;
            }
            text.trim().parse::<f64>().ok()
        }
        _ => None,
    }
}

fn as_bool(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => {
            let lowered = text.trim().to_lowercase();
            lowered == "true" || lowered == "1"
        }
        Some(Value::Number(number)) => number.as_f64().map(|v| v != 0.0).unwrap_or(false),
        _ => false,
    }
}

/// Une fenetre normalisee a partir de son objet JSON.
pub fn window_from_json(window: &Value, account_label: &str) -> QuotaWindow {
    let label = as_text(prop(window, "label"));
    let mut scope = as_text(prop(window, "scope"));
    if scope.trim().is_empty() {
        scope = "account".to_string();
    }
    let used = as_number(prop(window, "used_percent"));
    let remaining = used.map(|value| (100.0 - value).clamp(0.0, 100.0));
    let resets_at = prop(window, "resets_at").and_then(|value| parse_iso8601(&as_text(Some(value))));
    QuotaWindow {
        label_fr: window_label_fr(&label),
        label,
        scope,
        used_percent: used,
        remaining_percent: remaining,
        resets_at,
        account_label: account_label.to_string(),
    }
}

fn windows_from_json(raw: Option<&Value>, account_label: &str) -> Vec<QuotaWindow> {
    let mut out = Vec::new();
    if let Some(Value::Array(items)) = raw {
        for item in items {
            if item.is_null() {
                continue;
            }
            out.push(window_from_json(item, account_label));
        }
    }
    out
}

/// Transforme le JSON de `/api/model/options` en liste normalisee.
/// Le slug `moa` est ignore : ce n'est pas un fournisseur.
pub fn providers_from_payload(payload: &Value) -> Vec<QuotaProvider> {
    let mut out = Vec::new();
    let providers = match prop(payload, "providers").and_then(|value| value.as_array()) {
        Some(items) => items,
        None => return out,
    };
    for entry in providers {
        if entry.is_null() {
            continue;
        }
        let slug = as_text(prop(entry, "slug"));
        if slug.trim().is_empty() || slug == "moa" {
            continue;
        }
        let raw_name = as_text(prop(entry, "name"));
        let authenticated = as_bool(prop(entry, "authenticated"));
        let usage = prop(entry, "usage");
        let windows = windows_from_json(prop(usage.unwrap_or(&Value::Null), "windows"), "");

        let mut accounts = Vec::new();
        if let Some(Value::Array(items)) = prop(usage.unwrap_or(&Value::Null), "accounts") {
            for account in items {
                if account.is_null() {
                    continue;
                }
                let state = as_text(prop(account, "state"));
                if state == "unavailable" {
                    continue;
                }
                let label = as_text(prop(account, "label"));
                let id = as_text(prop(account, "id"));
                let mut account_windows = windows_from_json(prop(account, "windows"), &label);
                if state == "limited" && account_windows.is_empty() {
                    let synthetic = serde_json::json!({
                        "label": "Limite atteinte",
                        "used_percent": 100,
                        "scope": "account",
                        "resets_at": prop(account, "resets_at").cloned().unwrap_or(Value::Null),
                    });
                    account_windows.push(window_from_json(&synthetic, &label));
                }
                accounts.push(QuotaAccount { id, label, state, windows: account_windows });
            }
        }

        out.push(QuotaProvider {
            display_name: provider_display_name(&slug, &raw_name),
            slug,
            raw_name,
            authenticated,
            windows,
            accounts,
        });
    }
    out
}

/// Fenetres de portee `account` d'un fournisseur : seules elles disent si le
/// compte entier est epuise. Les fenetres `model` sont ignorees pour le minimum.
pub fn provider_account_windows(provider: &QuotaProvider) -> Vec<&QuotaWindow> {
    let mut out = Vec::new();
    for window in &provider.windows {
        if window.scope == "account" && window.remaining_percent.is_some() {
            out.push(window);
        }
    }
    for account in &provider.accounts {
        for window in &account.windows {
            if window.scope == "account" && window.remaining_percent.is_some() {
                out.push(window);
            }
        }
    }
    out
}

/// Pourcentage restant le plus bas parmi les fenetres `account`, tous
/// fournisseurs confondus. `None` si aucune donnee exploitable.
pub fn min_remaining_percent(providers: &[QuotaProvider]) -> Option<i64> {
    let mut minimum: Option<f64> = None;
    for provider in providers {
        for window in provider_account_windows(provider) {
            let value = window.remaining_percent.unwrap_or(0.0);
            minimum = match minimum {
                None => Some(value),
                Some(current) if value < current => Some(value),
                other => other,
            };
        }
    }
    minimum.map(round_half_away)
}

/// Infobulle : resume par fournisseur visible, tronquee proprement.
pub fn tray_tooltip(
    providers: &[QuotaProvider],
    auth_state: &str,
    error_message: &str,
    max_length: usize,
    mode: DisplayMode,
) -> String {
    if auth_state == "needs-login" {
        return "Hermes Quota : déconnecté, menu puis Se reconnecter".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    for provider in providers {
        if !provider.authenticated {
            continue;
        }
        let mut values: Vec<String> = Vec::new();
        for window in provider_account_windows(provider) {
            if let Some(percent) = display_percent(window.remaining_percent, mode) {
                values.push(format!("{percent}%"));
            }
        }
        if !values.is_empty() {
            parts.push(format!("{} {}", provider.display_name, values.join("/")));
        }
    }

    let mut text = if parts.is_empty() {
        if !error_message.trim().is_empty() {
            format!("Hermes Quota : {error_message}")
        } else {
            "Hermes Quota : aucune donnée de quota".to_string()
        }
    } else {
        parts.join(" | ")
    };

    let max_length = max_length.max(4);
    if text.chars().count() > max_length {
        let keep: String = text.chars().take(max_length - 3).collect();
        text = keep.trim_end().to_string() + "...";
    }
    text
}

/// Etat complet de l'icone.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayState {
    pub text: String,
    pub band: Band,
    pub remaining: Option<i64>,
    pub tooltip: String,
}

pub fn tray_state(providers: &[QuotaProvider], auth_state: &str, error_message: &str, mode: DisplayMode) -> TrayState {
    let minimum = min_remaining_percent(providers);
    let mut text = "?".to_string();
    let mut band = Band::Grey;
    if auth_state == "needs-login" {
        text = "!".to_string();
    } else if let Some(value) = minimum {
        text = display_percent(Some(value as f64), mode).unwrap_or(0).to_string();
        band = Band::from_remaining(Some(value as f64));
    }
    TrayState {
        text,
        band,
        remaining: minimum,
        tooltip: tray_tooltip(providers, auth_state, error_message, 127, mode),
    }
}

/// Un bloc du widget : nom court, pourcentage, mini-barres.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetBlock {
    pub name: String,
    pub percent_text: String,
    pub bars: Vec<WidgetBar>,
    pub min_remaining: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WidgetBar {
    pub value: f64,
    pub band: Band,
}

/// Fenetres `session` et `semaine` d'un fournisseur, pour les deux mini-barres.
/// Repli sur les deux premieres fenetres si les libelles sont inconnus.
pub fn provider_widget_windows(provider: &QuotaProvider) -> (Option<QuotaWindow>, Option<QuotaWindow>) {
    let all = provider_account_windows(provider);
    let mut session: Option<&QuotaWindow> = None;
    let mut week: Option<&QuotaWindow> = None;
    for window in &all {
        let duration = match crate::core::text::window_duration_hours(&window.label) {
            Some(value) => value,
            None => continue,
        };
        if duration <= 24.0 && session.is_none() {
            session = Some(window);
        } else if duration > 24.0 && week.is_none() {
            week = Some(window);
        }
    }
    if session.is_none() && week.is_none() {
        if !all.is_empty() {
            session = Some(all[0]);
        }
        if all.len() >= 2 {
            week = Some(all[1]);
        }
    }
    (session.cloned(), week.cloned())
}

/// Donnees du widget : un bloc par fournisseur authentifie avec des donnees.
pub fn build_widget_data(providers: &[QuotaProvider], mode: DisplayMode) -> Vec<WidgetBlock> {
    let mut blocks = Vec::new();
    for provider in providers {
        if !provider.authenticated || !provider.has_usage() {
            continue;
        }
        let windows = provider_account_windows(provider);
        if windows.is_empty() {
            continue;
        }
        let mut minimum: Option<f64> = None;
        for window in &windows {
            let value = window.remaining_percent.unwrap_or(0.0);
            minimum = match minimum {
                None => Some(value),
                Some(current) if value < current => Some(value),
                other => other,
            };
        }
        let displayed = display_percent(minimum, mode);
        let (session, week) = provider_widget_windows(provider);
        let mut bars = Vec::new();
        for window in [session, week].into_iter().flatten() {
            if let Some(remaining) = window.remaining_percent {
                if let Some(value) = display_percent(Some(remaining), mode) {
                    bars.push(WidgetBar { value: value as f64, band: Band::from_remaining(Some(remaining)) });
                }
            }
        }
        blocks.push(WidgetBlock {
            name: short_provider_name(&provider.slug, &provider.raw_name),
            percent_text: match displayed {
                Some(value) => format!("{value} %"),
                None => "n/d".to_string(),
            },
            bars,
            min_remaining: minimum,
        });
    }
    blocks
}

/// Choix d'affichage d'un fournisseur : les listes explicites priment sur la
/// regle par defaut (seuls les fournisseurs qui ont des donnees de quota).
pub fn is_provider_shown(provider: &QuotaProvider, shown: &[String], hidden: &[String]) -> bool {
    if hidden.iter().any(|slug| slug == &provider.slug) {
        return false;
    }
    if shown.iter().any(|slug| slug == &provider.slug) {
        return true;
    }
    provider.has_usage()
}

/// Fournisseurs a afficher dans l'icone, le panneau et le widget.
pub fn visible_providers<'a>(
    providers: &'a [QuotaProvider],
    shown: &[String],
    hidden: &[String],
) -> Vec<&'a QuotaProvider> {
    providers.iter().filter(|provider| is_provider_shown(provider, shown, hidden)).collect()
}

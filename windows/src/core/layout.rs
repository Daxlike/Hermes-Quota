//! Mise en page du panneau detaille : lignes pretes a dessiner, positions y et
//! hauteurs en pixels logiques (la maquette 2.2.0). La couleur est un symbole,
//! le pourcentage sert a remplir une barre. Aucune dependance Windows.

use crate::core::model::{Band, QuotaProvider, QuotaWindow};
use crate::core::text::{
    display_percent, format_reset_label, provider_badge, window_pace, DisplayMode,
};
use crate::core::time::{format_hhmm, Timestamp};

/// Geometrie logique du panneau (mesures a 100 %).
pub const PANEL_WIDTH_LOGICAL: i32 = 380;
pub const PANEL_PAD_X_LOGICAL: i32 = 26;
pub const PANEL_PAD_TOP_LOGICAL: i32 = 24;
pub const PANEL_PAD_BOTTOM_LOGICAL: i32 = 18;
pub const PANEL_RADIUS_LOGICAL: i32 = 16;

/// Titre : 14 pt gras (hauteur de ligne Segoe UI ~25 px, marge incluse).
const TITLE_HEIGHT: i32 = 26;
/// Pastille 16 px, nom 10.5 pt.
const PROVIDER_HEIGHT: i32 = 20;
const ACCOUNT_HEIGHT: i32 = 16;
/// Libelle et valeur 9 pt.
const WINDOW_HEIGHT: i32 = 17;
const BAR_HEIGHT: i32 = 6;
/// Date 8 pt.
const DATE_HEIGHT: i32 = 15;
const NOTE_HEIGHT: i32 = 16;
const EMPTY_HEIGHT: i32 = 19;
const FOOTER_HEIGHT: i32 = 15;
const ERROR_HEIGHT: i32 = 16;

/// Espacements de la maquette.
const SPACE_TITLE: i32 = 24;
const SPACE_PROVIDER: i32 = 14;
const SPACE_LABEL_BAR: i32 = 6;
const SPACE_BAR_DATE: i32 = 6;
const SPACE_QUOTA: i32 = 16;
const SPACE_PROVIDERS: i32 = 22;
const SPACE_LAST_QUOTA: i32 = 18;
const SPACE_SEPARATOR_FOOTER: i32 = 10;
const SPACE_ACCOUNT_TOP: i32 = 4;
const SPACE_ACCOUNT_QUOTA: i32 = 8;
const SPACE_ERROR: i32 = 6;

/// Type de ligne du panneau (l'ordre d'affichage est celui du vecteur).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Title,
    Provider,
    Account,
    Window,
    Bar,
    Reset,
    Note,
    Empty,
    Separator,
    Footer,
    Error,
}

impl RowKind {
    pub fn key(self) -> &'static str {
        match self {
            RowKind::Title => "title",
            RowKind::Provider => "provider",
            RowKind::Account => "account",
            RowKind::Window => "window",
            RowKind::Bar => "bar",
            RowKind::Reset => "reset",
            RowKind::Note => "note",
            RowKind::Empty => "empty",
            RowKind::Separator => "separator",
            RowKind::Footer => "footer",
            RowKind::Error => "error",
        }
    }

    pub fn from_key(key: &str) -> RowKind {
        match key {
            "title" => RowKind::Title,
            "provider" => RowKind::Provider,
            "account" => RowKind::Account,
            "window" => RowKind::Window,
            "bar" => RowKind::Bar,
            "reset" => RowKind::Reset,
            "note" => RowKind::Note,
            "empty" => RowKind::Empty,
            "separator" => RowKind::Separator,
            "footer" => RowKind::Footer,
            "error" => RowKind::Error,
            _ => RowKind::Window,
        }
    }
}

/// Une ligne du panneau, avec sa position calculee.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub text: String,
    /// Texte secondaire : valeur du quota, initiale de pastille, suffixe de rythme.
    pub detail: String,
    /// Symbole de couleur du texte principal.
    pub color: String,
    /// Symbole de couleur du texte secondaire (`detail`).
    pub detail_color: String,
    /// Cle de pastille (`claude`, `chatgpt`, `ollama`, `other`) ; vide sinon.
    pub badge: String,
    pub percent: Option<f64>,
    /// Position verticale logique depuis le haut de la carte.
    pub y: i32,
    /// Hauteur logique de la ligne (sans l'espacement qui la precede).
    pub height: i32,
}

impl Row {
    /// Ligne neutre, pratique pour les tests de metriques.
    pub fn placeholder(kind: RowKind) -> Row {
        Row {
            kind,
            text: String::new(),
            detail: String::new(),
            color: String::new(),
            detail_color: String::new(),
            badge: String::new(),
            percent: None,
            y: 0,
            height: 0,
        }
    }
}

/// Contenu du panneau detaille.
#[derive(Debug, Clone, PartialEq)]
pub struct PopupLayout {
    pub rows: Vec<Row>,
    pub provider_count: usize,
    /// Hauteur totale logique, padding bas compris.
    pub height: i32,
}

/// Entrees de `popup_layout`, pour eviter une signature a huit parametres.
pub struct PopupInput<'a> {
    pub providers: &'a [QuotaProvider],
    pub mode: DisplayMode,
    pub last_updated: Option<Timestamp>,
    pub local_offset_seconds: i64,
    pub error_message: &'a str,
    pub auth_state: &'a str,
    pub version: &'a str,
}

impl<'a> Default for PopupInput<'a> {
    fn default() -> Self {
        PopupInput {
            providers: &[],
            mode: DisplayMode::Restant,
            last_updated: None,
            local_offset_seconds: 0,
            error_message: "",
            auth_state: "ok",
            version: "",
        }
    }
}

/// Accumulateur : chaque ligne connait son y et sa hauteur logiques.
struct Sheet {
    rows: Vec<Row>,
    y: i32,
}

impl Sheet {
    fn new() -> Sheet {
        Sheet { rows: Vec::new(), y: PANEL_PAD_TOP_LOGICAL }
    }

    fn push(&mut self, gap: i32, kind: RowKind, height: i32, text: impl Into<String>, color: &str) -> &mut Row {
        self.y += gap;
        let row = Row {
            kind,
            text: text.into(),
            detail: String::new(),
            color: color.to_string(),
            detail_color: String::new(),
            badge: String::new(),
            percent: None,
            y: self.y,
            height,
        };
        self.y += height;
        self.rows.push(row);
        self.rows.last_mut().expect("ligne poussee")
    }
}

/// Lignes d'une fenetre de quota : libelle + valeur, barre, date absolue et
/// eventuellement le suffixe de rythme quand l'epuisement precede le reset.
fn push_window(
    sheet: &mut Sheet,
    window: &QuotaWindow,
    mode: DisplayMode,
    now: Timestamp,
    local_offset: i64,
    gap_before: i32,
) {
    let remaining = window.remaining_percent;
    let mut value_text = "n/d".to_string();
    let mut color = "grey".to_string();
    let mut bar_value: Option<f64> = None;

    if let Some(displayed) = display_percent(remaining, mode) {
        value_text = match mode {
            DisplayMode::Consomme => format!("{displayed} % consommé"),
            DisplayMode::Restant => format!("{displayed} % restant"),
        };
        bar_value = Some(displayed as f64);
        color = Band::from_remaining(remaining).key().to_string();
    }

    let row = sheet.push(gap_before, RowKind::Window, WINDOW_HEIGHT, window.label_fr.clone(), "secondary");
    row.detail = value_text;
    row.detail_color = color.clone();
    row.percent = bar_value;

    if let Some(value) = bar_value {
        let bar = sheet.push(SPACE_LABEL_BAR, RowKind::Bar, BAR_HEIGHT, "", &color);
        bar.percent = Some(value);
    }

    // Date absolue, toujours presente (inconnue comprise).
    let reset = sheet.push(
        SPACE_BAR_DATE,
        RowKind::Reset,
        DATE_HEIGHT,
        format_reset_label(window.resets_at, local_offset),
        "faint",
    );
    // Rythme uniquement s'il predit l'epuisement AVANT la reinitialisation.
    let pace = window_pace(&window.label, window.used_percent, window.resets_at, now);
    if pace.has_estimate {
        reset.detail = format!(" · {}", pace.text);
        reset.detail_color = "orange".to_string();
    }
}

/// Contenu du panneau : titre, fournisseurs authentifies (compte par compte
/// quand le serveur en expose plusieurs), separateur, pied, erreur.
pub fn popup_layout(input: &PopupInput) -> PopupLayout {
    let now = Timestamp::from_secs(0.0);
    popup_layout_at(input, now)
}

/// Variante avec l'instant courant explicite (le rythme depend de `now`).
pub fn popup_layout_at(input: &PopupInput, now: Timestamp) -> PopupLayout {
    let mut sheet = Sheet::new();
    sheet.push(0, RowKind::Title, TITLE_HEIGHT, "Hermes Quota Tray", "text");

    let mut shown = 0usize;
    for provider in input.providers {
        if !provider.authenticated {
            continue;
        }
        let gap = if shown == 0 { SPACE_TITLE } else { SPACE_PROVIDERS };
        shown += 1;

        let badge = provider_badge(&provider.slug, &provider.display_name);
        let header = sheet.push(gap, RowKind::Provider, PROVIDER_HEIGHT, provider.display_name.clone(), "text");
        header.detail = badge.initial;
        header.badge = badge.key.to_string();

        if !provider.has_usage() {
            sheet.push(SPACE_PROVIDER, RowKind::Note, NOTE_HEIGHT, "quota non exposé par Hermes", "faint");
            continue;
        }

        if !provider.accounts.is_empty() {
            let mut first_account = true;
            for account in &provider.accounts {
                let mut name = account.label.clone();
                if name.trim().is_empty() {
                    name = account.id.clone();
                }
                if name.trim().is_empty() {
                    name = "compte".to_string();
                }
                let gap = if first_account { SPACE_ACCOUNT_TOP } else { SPACE_QUOTA };
                first_account = false;
                sheet.push(gap, RowKind::Account, ACCOUNT_HEIGHT, format!("Compte {name}"), "faint");
                let mut first_window = true;
                for window in &account.windows {
                    let gap = if first_window { SPACE_ACCOUNT_QUOTA } else { SPACE_QUOTA };
                    first_window = false;
                    push_window(&mut sheet, window, input.mode, now, input.local_offset_seconds, gap);
                }
            }
        } else {
            // Toutes les fenetres du fournisseur, dans l'ordre du serveur : les
            // fenetres de portee `model` restent visibles meme si elles ne
            // comptent pas dans le minimum, comme en 1.3.0.
            let mut first_window = true;
            for window in &provider.windows {
                let gap = if first_window { SPACE_PROVIDER } else { SPACE_QUOTA };
                first_window = false;
                push_window(&mut sheet, window, input.mode, now, input.local_offset_seconds, gap);
            }
        }
    }

    if shown == 0 {
        let empty_text = if input.auth_state == "needs-login" {
            "Session Hermes absente ou expirée : menu puis Se reconnecter"
        } else {
            "Aucune donnée pour le moment"
        };
        sheet.push(SPACE_TITLE, RowKind::Empty, EMPTY_HEIGHT, empty_text, "muted");
    }

    sheet.push(SPACE_LAST_QUOTA, RowKind::Separator, 1, "", "separator");

    let mut updated_text = "Jamais actualisé".to_string();
    if let Some(stamp) = input.last_updated {
        updated_text = format!("Mis à jour à {}", format_hhmm(stamp, input.local_offset_seconds));
    }
    if !input.version.trim().is_empty() {
        updated_text = format!("{updated_text} · v{}", input.version);
    }
    sheet.push(SPACE_SEPARATOR_FOOTER, RowKind::Footer, FOOTER_HEIGHT, updated_text, "faint");

    if !input.error_message.trim().is_empty() {
        sheet.push(SPACE_ERROR, RowKind::Error, ERROR_HEIGHT, input.error_message, "error");
    }

    let height = sheet.y + PANEL_PAD_BOTTOM_LOGICAL;
    PopupLayout { rows: sheet.rows, provider_count: shown, height }
}

/// Metriques du panneau en pixels logiques, converties par `scaled_pixel`.
#[derive(Debug, Clone, Copy)]
pub struct PanelMetrics {
    pub width: i32,
    pub pad_x: i32,
    pub value_width: i32,
    pub radius: i32,
    pub bar_height: i32,
    pub pastille: i32,
    pub max_view_height: i32,
    pub min_view_height: i32,
    pub margin: i32,
    pub wheel_step: i32,
}

impl PanelMetrics {
    pub fn new(scale: f64) -> PanelMetrics {
        let px = |value: f64| crate::core::geometry::scaled_pixel(value, scale);
        PanelMetrics {
            width: px(PANEL_WIDTH_LOGICAL as f64),
            pad_x: px(PANEL_PAD_X_LOGICAL as f64),
            value_width: px(120.0),
            radius: px(PANEL_RADIUS_LOGICAL as f64),
            bar_height: px(BAR_HEIGHT as f64),
            pastille: px(16.0),
            max_view_height: px(620.0),
            min_view_height: px(200.0),
            margin: px(12.0),
            wheel_step: px(48.0),
        }
    }

    /// Hauteur du bitmap pour cette mise en page, echelle comprise.
    pub fn height_for(&self, layout: &PopupLayout, scale: f64) -> i32 {
        crate::core::geometry::scaled_pixel(layout.height as f64, scale).max(1)
    }
}

/// Metriques du widget de barre des taches, en pixels logiques.
#[derive(Debug, Clone, Copy)]
pub struct WidgetMetrics {
    pub block_width: i32,
    pub pad: i32,
    pub row_height: i32,
    pub name_width: i32,
    pub value_width: i32,
    pub bar_width: i32,
    pub bar_height: i32,
    pub bar_gap: i32,
    pub bar_top: i32,
    pub content_height: i32,
    pub edge: i32,
}

impl WidgetMetrics {
    pub fn new(scale: f64) -> WidgetMetrics {
        let px = |value: f64| crate::core::geometry::scaled_pixel(value, scale);
        let block_width = px(90.0);
        let pad = px(6.0);
        WidgetMetrics {
            block_width,
            pad,
            row_height: px(14.0),
            name_width: px(46.0),
            value_width: px(34.0),
            bar_width: block_width - 2 * pad,
            bar_height: px(4.0).max(2),
            bar_gap: px(2.0).max(1),
            bar_top: px(17.0),
            content_height: px(29.0),
            edge: px(5.0),
        }
    }
}

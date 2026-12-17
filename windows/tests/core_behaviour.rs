//! Tests de comportement : reprise des cas de `tests/QuotaCore.Tests.ps1` qui
//! relevent de la logique pure, sur la fixture reelle `/api/model/options`.

use hermes_quota_tray::core::auth::*;
use hermes_quota_tray::core::config::Config;
use hermes_quota_tray::core::geometry::*;
use hermes_quota_tray::core::install::*;
use hermes_quota_tray::core::layout::*;
use hermes_quota_tray::core::model::*;
use hermes_quota_tray::core::text::*;
use hermes_quota_tray::core::theme::*;
use hermes_quota_tray::core::time::*;

const FIXTURE: &str = include_str!("fixtures/model-options-sample.json");

fn fixture_providers() -> Vec<QuotaProvider> {
    let payload: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    providers_from_payload(&payload)
}

fn providers_of(json: &str) -> Vec<QuotaProvider> {
    let payload: serde_json::Value = serde_json::from_str(json).unwrap();
    providers_from_payload(&payload)
}

fn now(iso: &str) -> Timestamp {
    parse_iso8601(iso).unwrap()
}

// ---------------------------------------------------------------------------
// Fixture reelle
// ---------------------------------------------------------------------------

#[test]
fn fixture_quatre_fournisseurs_moa_exclu() {
    let providers = fixture_providers();
    assert_eq!(providers.len(), 4, "la fixture expose 4 fournisseurs (moa exclu)");
    assert_eq!(providers[0].slug, "nous");
    assert_eq!(providers[1].slug, "anthropic");
    assert_eq!(providers[2].slug, "openai-codex");
    assert_eq!(providers[3].slug, "ollama-cloud");
    assert!(!providers.iter().any(|p| p.slug == "moa"));
}

#[test]
fn fixture_fenetres_anthropic() {
    let providers = fixture_providers();
    let anthropic = &providers[1];
    assert_eq!(anthropic.display_name, "Claude");
    assert_eq!(anthropic.windows.len(), 2);
    assert_eq!(anthropic.windows[0].scope, "account");
    assert_eq!(anthropic.windows[0].remaining_percent, Some(93.0));
    assert_eq!(anthropic.windows[1].remaining_percent, Some(0.0));
    assert_eq!(anthropic.windows[0].label_fr, "Session · 5 h");
    assert_eq!(anthropic.windows[1].label_fr, "Semaine");
    assert!(anthropic.windows[0].resets_at.is_some(), "resets_at Anthropic est parse");
    assert_eq!(anthropic.status(), "ok");
}

#[test]
fn fixture_fenetres_codex() {
    let providers = fixture_providers();
    let codex = &providers[2];
    assert_eq!(codex.display_name, "ChatGPT / Codex");
    assert_eq!(codex.windows[0].remaining_percent, Some(47.0));
    assert_eq!(codex.windows[1].remaining_percent, Some(40.0));
}

#[test]
fn fixture_nous_sans_usage() {
    let providers = fixture_providers();
    let nous = &providers[0];
    assert_eq!(nous.status(), "no-usage");
    assert!(!nous.has_usage());
    assert_eq!(nous.display_name, "Nous Portal");
}

#[test]
fn fixture_minimum_infobulle_icone() {
    let providers = fixture_providers();
    assert_eq!(min_remaining_percent(&providers), Some(0));

    let tooltip = tray_tooltip(&providers, "ok", "", 63, DisplayMode::Restant);
    assert_eq!(tooltip, "Claude 93%/0% | ChatGPT / Codex 47%/40%");
    assert!(tooltip.chars().count() <= 63);

    let state = tray_state(&providers, "ok", "", DisplayMode::Restant);
    assert_eq!(state.text, "0");
    assert_eq!(state.band, Band::Red);
    assert_eq!(state.remaining, Some(0));

    let used = tray_tooltip(&providers, "ok", "", 63, DisplayMode::Consomme);
    assert_eq!(used, "Claude 7%/100% | ChatGPT / Codex 53%/60%");

    let used_state = tray_state(&providers, "ok", "", DisplayMode::Consomme);
    assert_eq!(used_state.text, "100");
    assert_eq!(used_state.band, Band::Red, "la couleur reste basee sur le restant");
}

// ---------------------------------------------------------------------------
// Valeurs manquantes ou nulles
// ---------------------------------------------------------------------------

#[test]
fn valeurs_nulles_conservees() {
    let providers = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,
        "usage":{"windows":[
         {"label":"Current session","used_percent":null,"resets_at":null,"scope":"account"},
         {"label":"Current week","used_percent":40.0,"resets_at":null,"scope":"account"}]}}]}"#,
    );
    let windows = &providers[0].windows;
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].remaining_percent, None);
    assert_eq!(windows[0].used_percent, None);
    assert_eq!(windows[0].resets_at, None);
    assert_eq!(windows[1].remaining_percent, Some(60.0));
    assert_eq!(min_remaining_percent(&providers), Some(60));
    assert_eq!(format_reset_label(windows[0].resets_at, 0), "Réinitialisation inconnue");
}

#[test]
fn proprietes_absentes_ou_invalides() {
    let missing = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","scope":"account"}]}}]}"#,
    );
    assert_eq!(missing[0].windows[0].remaining_percent, None);
    assert_eq!(min_remaining_percent(&missing), None);

    let weird = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":"beaucoup","scope":"account"}]}}]}"#,
    );
    assert_eq!(weird[0].windows[0].remaining_percent, None, "used_percent non numerique ignore");
    assert_eq!(weird[0].windows[0].used_percent, None);

    let numeric_text = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":"12.5","scope":"account"}]}}]}"#,
    );
    assert_eq!(numeric_text[0].windows[0].remaining_percent, Some(87.5));
}

// ---------------------------------------------------------------------------
// Multi-comptes
// ---------------------------------------------------------------------------

const POOL: &str = r#"{"providers":[
 {"slug":"anthropic","name":"Anthropic","authenticated":true,
  "usage":{"accounts":[
   {"id":"a1","label":"perso","state":"ready","resets_at":"2026-11-24T10:00:00+00:00",
    "windows":[{"label":"Session","used_percent":10.0,"resets_at":"2026-11-17T22:00:00+00:00","scope":"account"},
               {"label":"Weekly","used_percent":90.0,"resets_at":"2026-11-24T10:00:00+00:00","scope":"account"}]},
   {"id":"a2","label":"pro","state":"limited","resets_at":"2026-11-18T08:00:00+00:00","windows":[]},
   {"id":"a3","label":"vieux","state":"unavailable","resets_at":null,"windows":[]}]}},
 {"slug":"openai-codex","name":"Codex","authenticated":true,
  "usage":{"accounts":[{"id":"c1","label":"compte 1","state":"unknown","windows":[],"resets_at":null}]}}]}"#;

#[test]
fn comptes_multiples() {
    let pool = providers_of(POOL);
    let accounts = &pool[0].accounts;
    assert_eq!(accounts.len(), 2, "les comptes unavailable sont ecartes");
    assert_eq!(accounts[0].label, "perso");
    assert_eq!(accounts[1].state, "limited");
    assert_eq!(accounts[0].windows.len(), 2);
    assert_eq!(accounts[1].windows.len(), 1, "compte limited sans fenetre : fenetre synthetique");
    assert_eq!(accounts[1].windows[0].remaining_percent, Some(0.0));
    assert_eq!(accounts[1].windows[0].label_fr, "Limite atteinte");
    assert_eq!(min_remaining_percent(&pool), Some(0));
    assert_eq!(tray_state(&pool, "ok", "", DisplayMode::Restant).text, "0");
}

#[test]
fn compte_unique() {
    let only = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"accounts":[{"id":"a1","label":"perso","state":"ready","windows":[{"label":"Session","used_percent":10.0,"scope":"account"}]}]}}]}"#,
    );
    assert_eq!(min_remaining_percent(&only), Some(90));
    assert_eq!(tray_tooltip(&only, "ok", "", 63, DisplayMode::Restant), "Claude 90%");
}

// ---------------------------------------------------------------------------
// moa, payloads vides
// ---------------------------------------------------------------------------

#[test]
fn moa_ignore_meme_avec_usage() {
    let list = providers_of(
        r#"{"providers":[
        {"slug":"moa","name":"Mixture of Agents","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":99.0,"scope":"account"}]}},
        {"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":1.0,"scope":"account"}]}}]}"#,
    );
    assert_eq!(list.len(), 1);
    assert_eq!(min_remaining_percent(&list), Some(99));
}

#[test]
fn payloads_vides() {
    assert!(providers_of("{}").is_empty());
    let null_payload = providers_from_payload(&serde_json::Value::Null);
    assert!(null_payload.is_empty());
    assert_eq!(min_remaining_percent(&[]), None);

    let empty_state = tray_state(&[], "ok", "", DisplayMode::Restant);
    assert_eq!(empty_state.text, "?");
    assert_eq!(empty_state.band, Band::Grey);
    assert!(empty_state.tooltip.chars().count() <= 63);
    assert_eq!(empty_state.tooltip, "Hermes Quota : aucune donnée de quota");

    let error_state = tray_state(&[], "ok", "Réseau indisponible", DisplayMode::Restant);
    assert_eq!(error_state.tooltip, "Hermes Quota : Réseau indisponible");
}

#[test]
fn fournisseur_non_authentifie() {
    let none = providers_of(
        r#"{"providers":[{"slug":"nous","name":"Nous Portal","authenticated":false,"usage":{"windows":[]}}]}"#,
    );
    assert_eq!(none[0].status(), "not-authenticated");
    assert_eq!(tray_tooltip(&none, "ok", "", 63, DisplayMode::Restant), "Hermes Quota : aucune donnée de quota");
}

// ---------------------------------------------------------------------------
// Bandes, etats, troncature
// ---------------------------------------------------------------------------

#[test]
fn bandes() {
    assert_eq!(Band::from_remaining(Some(51.0)), Band::Green);
    assert_eq!(Band::from_remaining(Some(50.0)), Band::Orange);
    assert_eq!(Band::from_remaining(Some(20.0)), Band::Orange);
    assert_eq!(Band::from_remaining(Some(19.0)), Band::Red);
    assert_eq!(Band::from_remaining(None), Band::Grey);

    let cases = [(49.0, "51", Band::Green), (50.0, "50", Band::Orange), (80.0, "20", Band::Orange), (81.0, "19", Band::Red)];
    for (used, text, band) in cases {
        let list = providers_of(&format!(
            r#"{{"providers":[{{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{{"windows":[{{"label":"Session","used_percent":{used},"scope":"account"}}]}}}}]}}"#
        ));
        let state = tray_state(&list, "ok", "", DisplayMode::Restant);
        assert_eq!(state.text, text);
        assert_eq!(state.band, band);
    }
}

#[test]
fn etat_deconnecte() {
    let providers = fixture_providers();
    let state = tray_state(&providers, "needs-login", "", DisplayMode::Restant);
    assert_eq!(state.text, "!");
    assert_eq!(state.band, Band::Grey);
    assert_eq!(state.tooltip, "Hermes Quota : déconnecté, menu puis Se reconnecter");
    assert!(state.tooltip.chars().count() <= 63);
}

#[test]
fn troncature_infobulle() {
    let long = providers_of(
        r#"{"providers":[{"slug":"x","name":"Fournisseur au nom absolument interminable qui depasse vraiment toute limite raisonnable","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":5.0,"scope":"account"},{"label":"Weekly","used_percent":7.0,"scope":"account"}]}}]}"#,
    );
    let tip = tray_tooltip(&long, "ok", "", 63, DisplayMode::Restant);
    assert!(tip.chars().count() <= 63);
    assert!(tip.ends_with("..."));
    assert_eq!(tip.chars().count(), 63);

    let tip127 = tray_tooltip(&long, "ok", "", 127, DisplayMode::Restant);
    assert!(tip127.chars().count() <= 127);
    assert_eq!(tip127.chars().count(), 96, "sous 127 caracteres, rien n'est tronque");
    assert!(tip127.ends_with("95%/93%"));

    // Une limite trop petite est ramenee a 4.
    let tiny = tray_tooltip(&long, "ok", "", 1, DisplayMode::Restant);
    assert!(tiny.chars().count() <= 4);
    assert!(tiny.ends_with("..."));
}

#[test]
fn portee_model_ignoree() {
    let model = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":10.0,"scope":"account"},{"label":"Sonnet week","used_percent":100.0,"scope":"model"}]}}]}"#,
    );
    assert_eq!(min_remaining_percent(&model), Some(90));
    assert_eq!(tray_tooltip(&model, "ok", "", 63, DisplayMode::Restant), "Claude 90%");
    assert_eq!(provider_account_windows(&model[0]).len(), 1);
    // Le panneau, lui, montre les deux fenetres.
    let layout = popup_layout(&PopupInput { providers: &model, ..Default::default() });
    assert_eq!(layout.rows.iter().filter(|row| row.kind == RowKind::Window).count(), 2);
}

// ---------------------------------------------------------------------------
// Panneau detaille
// ---------------------------------------------------------------------------

const LAYOUT_PAYLOAD: &str = r#"{"providers":[
 {"slug":"anthropic","name":"Anthropic","authenticated":true,
  "usage":{"windows":[
   {"label":"Current session","used_percent":7.0,"scope":"account"},
   {"label":"Current week","used_percent":100.0,"scope":"account"}]}},
 {"slug":"nous","name":"Nous","authenticated":true,"usage":{"windows":[]}},
 {"slug":"inconnu","name":"Inconnu","authenticated":false,"usage":{"windows":[]}}]}"#;

#[test]
fn panneau_deux_fournisseurs() {
    let providers = providers_of(LAYOUT_PAYLOAD);
    let layout = popup_layout(&PopupInput {
        providers: &providers,
        last_updated: Some(now("2026-11-17T21:04:00Z")),
        ..Default::default()
    });
    let rows = &layout.rows;
    assert_eq!(rows.len(), 12, "titre, 2 fournisseurs, 2 quotas avec date, separateur, pied");
    assert_eq!(rows[0].kind, RowKind::Title);
    assert_eq!(rows[0].text, "Hermes Quota Tray");
    assert_eq!(rows[1].kind, RowKind::Provider);
    assert_eq!(rows[1].text, "Claude");
    assert_eq!(rows[1].detail, "C", "initiale de pastille");
    assert_eq!(rows[1].badge, "claude");
    assert_eq!(rows[2].kind, RowKind::Window);
    assert_eq!(rows[2].text, "Session · 5 h");
    assert!(rows[2].text.contains('\u{00B7}'), "point median, pas de tiret");
    assert_eq!(rows[2].detail, "93 % restant");
    assert_eq!(rows[2].color, "secondary", "libelle secondaire");
    assert_eq!(rows[2].detail_color, "green");
    assert_eq!(rows[2].percent, Some(93.0));
    assert_eq!(rows[3].kind, RowKind::Bar);
    assert_eq!(rows[3].percent, Some(93.0));
    assert_eq!(rows[3].color, "green");
    assert_eq!(rows[4].kind, RowKind::Reset);
    assert_eq!(rows[4].text, "Réinitialisation inconnue");
    assert_eq!(rows[4].color, "faint");
    assert_eq!(rows[5].text, "Semaine");
    assert_eq!(rows[5].detail, "0 % restant");
    assert_eq!(rows[5].detail_color, "red");
    assert_eq!(rows[6].kind, RowKind::Bar);
    assert_eq!(rows[7].kind, RowKind::Reset);
    assert_eq!(rows[8].text, "Nous");
    assert_eq!(rows[8].badge, "other");
    assert_eq!(rows[9].kind, RowKind::Note);
    assert_eq!(rows[9].text, "quota non exposé par Hermes");
    assert_eq!(rows[10].kind, RowKind::Separator);
    assert_eq!(rows[11].kind, RowKind::Footer);
    assert_eq!(rows[11].text, "Mis à jour à 21:04");
    assert_eq!(layout.provider_count, 2, "fournisseurs non authentifies ecartes");
}

#[test]
fn panneau_mode_consomme() {
    let providers = providers_of(LAYOUT_PAYLOAD);
    let layout = popup_layout(&PopupInput {
        providers: &providers,
        mode: DisplayMode::Consomme,
        last_updated: Some(now("2026-11-17T21:04:00Z")),
        ..Default::default()
    });
    assert_eq!(layout.rows[2].detail, "7 % consommé");
    assert_eq!(layout.rows[2].percent, Some(7.0));
    assert_eq!(layout.rows[2].detail_color, "green", "couleur toujours basee sur le restant");
    assert_eq!(layout.rows[5].detail, "100 % consommé");
    assert_eq!(layout.rows[5].detail_color, "red");
}

#[test]
fn panneau_erreur_et_vide() {
    let providers = providers_of(LAYOUT_PAYLOAD);
    let error = popup_layout(&PopupInput {
        providers: &providers,
        error_message: "Réseau indisponible",
        ..Default::default()
    });
    assert_eq!(error.rows.len(), 13, "la ligne d'erreur s'ajoute sous le pied");
    assert_eq!(error.rows[12].kind, RowKind::Error);
    assert_eq!(error.rows[12].text, "Réseau indisponible");
    assert_eq!(error.rows[11].text, "Jamais actualisé");

    let empty = popup_layout(&PopupInput::default());
    assert_eq!(empty.rows.len(), 4, "titre, mention, separateur, pied");
    assert_eq!(empty.rows[1].kind, RowKind::Empty);
    assert_eq!(empty.rows[1].text, "Aucune donnée pour le moment");
    assert_eq!(empty.provider_count, 0);

    let login = popup_layout(&PopupInput { auth_state: "needs-login", ..Default::default() });
    assert!(login.rows[1].text.starts_with("Session Hermes"));
}

#[test]
fn panneau_comptes_et_version() {
    let pool = providers_of(POOL);
    let layout = popup_layout(&PopupInput { providers: &pool, ..Default::default() });
    let index = layout.rows.iter().position(|row| row.kind == RowKind::Account).expect("ligne de compte");
    assert_eq!(layout.rows[index].text, "Compte perso");
    assert_eq!(layout.rows[index + 1].kind, RowKind::Window, "les quotas suivent leur compte");

    let providers = providers_of(LAYOUT_PAYLOAD);
    let version = popup_layout(&PopupInput {
        providers: &providers,
        last_updated: Some(now("2026-11-17T21:04:00Z")),
        version: "2.2.0",
        ..Default::default()
    });
    assert_eq!(version.rows[11].text, "Mis à jour à 21:04 · v2.2.0");

    let version_empty = popup_layout(&PopupInput { version: "2.2.0", ..Default::default() });
    assert_eq!(version_empty.rows[3].text, "Jamais actualisé · v2.2.0");
}

#[test]
fn panneau_lignes_de_fermeture() {
    // Une fenetre epuisee avant son reset : le rythme est un suffixe de la date.
    let providers = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,
        "usage":{"windows":[{"label":"Session","used_percent":80.0,"resets_at":"2026-11-17T14:30:00Z","scope":"account"}]}}]}"#,
    );
    let layout = popup_layout_at(
        &PopupInput { providers: &providers, ..Default::default() },
        now("2026-11-17T12:00:00Z"),
    );
    let kinds: Vec<RowKind> = layout.rows.iter().map(|row| row.kind).collect();
    assert_eq!(
        kinds,
        vec![
            RowKind::Title,
            RowKind::Provider,
            RowKind::Window,
            RowKind::Bar,
            RowKind::Reset,
            RowKind::Separator,
            RowKind::Footer
        ],
        "plus de ligne de rythme separee, plus de Gap"
    );
    assert_eq!(layout.rows[4].text, "Réinitialisation le 17/11 à 14:30");
    assert_eq!(layout.rows[4].detail, " · épuisé dans ~38 min");
    assert_eq!(layout.rows[4].detail_color, "orange");
}

#[test]
fn panneau_rythme_seulement_si_epuisement_avant_reset() {
    let providers = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,
        "usage":{"windows":[{"label":"Session","used_percent":50.0,"resets_at":"2026-11-17T14:30:00Z","scope":"account"}]}}]}"#,
    );
    let layout = popup_layout_at(
        &PopupInput { providers: &providers, ..Default::default() },
        now("2026-11-17T12:00:00Z"),
    );
    let reset = layout.rows.iter().find(|row| row.kind == RowKind::Reset).expect("date");
    assert_eq!(reset.text, "Réinitialisation le 17/11 à 14:30");
    assert_eq!(reset.detail, "", "tient jusqu'au reset : rien a afficher");
    assert_eq!(reset.detail_color, "");
}

#[test]
fn panneau_geometrie_logique() {
    let providers = providers_of(LAYOUT_PAYLOAD);
    let layout = popup_layout(&PopupInput { providers: &providers, ..Default::default() });
    let y = |kind: RowKind| layout.rows.iter().find(|row| row.kind == kind).unwrap().y;

    // Padding haut 24 puis titre 26, espace 24 : premier fournisseur a 74.
    assert_eq!(layout.rows[0].y, 24);
    assert_eq!(layout.rows[0].height, 26);
    assert_eq!(y(RowKind::Provider), 74);
    // En-tete 20 puis espace 14 : premier quota a 108.
    let windows: Vec<&Row> = layout.rows.iter().filter(|row| row.kind == RowKind::Window).collect();
    assert_eq!(windows[0].y, 108);
    // Libelle 17, espace 6, barre 6, espace 6, date 15, puis 16 entre quotas.
    assert_eq!(layout.rows[3].y, 131);
    assert_eq!(layout.rows[4].y, 143);
    assert_eq!(windows[1].y, 174);
    // Entre fournisseurs : 22 apres la derniere date (224 + 22).
    let providers: Vec<&Row> = layout.rows.iter().filter(|row| row.kind == RowKind::Provider).collect();
    assert_eq!(providers[1].y, 246);
    // Dernier quota, puis 18, separateur 1, 10, pied 15, padding bas 18.
    assert_eq!(y(RowKind::Separator), 314);
    assert_eq!(y(RowKind::Footer), 325);
    assert_eq!(layout.height, 358);

    // A l'echelle 1.5, chaque position est multipliee et arrondie.
    assert_eq!(scaled_pixel(74.0, 1.5), 111);
    assert_eq!(scaled_pixel(108.0, 1.5), 162);
    assert_eq!(scaled_pixel(358.0, 1.5), 537);
    let metrics = PanelMetrics::new(1.5);
    assert_eq!(metrics.height_for(&layout, 1.5), 537);
    assert_eq!(PanelMetrics::new(1.0).height_for(&layout, 1.0), 358);
}

#[test]
fn metriques_du_panneau() {
    let metrics = PanelMetrics::new(1.0);
    assert_eq!(metrics.width, 380);
    assert_eq!(metrics.pad_x, 26);
    assert_eq!(metrics.value_width, 120);
    assert_eq!(metrics.radius, 16);
    assert_eq!(metrics.bar_height, 6);
    assert_eq!(metrics.pastille, 16);

    let placeholders = vec![Row::placeholder(RowKind::Title), Row::placeholder(RowKind::Bar)];
    let layout = PopupLayout { rows: placeholders, provider_count: 0, height: 100 };
    assert_eq!(metrics.height_for(&layout, 1.0), 100);
    assert_eq!(PanelMetrics::new(1.5).height_for(&layout, 1.5), 150);
    assert_eq!(PanelMetrics::new(1.25).width, 475);
    assert_eq!(PanelMetrics::new(1.5).pad_x, 39, "26 * 1.5 arrondi");
    assert!(PanelMetrics::new(2.0).max_view_height <= 1240);
}

// ---------------------------------------------------------------------------
// Widget
// ---------------------------------------------------------------------------

#[test]
fn widget_deux_blocs() {
    let providers = fixture_providers();
    let blocks = build_widget_data(&providers, DisplayMode::Restant);
    assert_eq!(blocks.len(), 2, "Nous et Ollama sans usage : pas de bloc");
    assert_eq!(blocks[0].name, "Claude");
    assert_eq!(blocks[0].percent_text, "0 %");
    assert_eq!(blocks[0].bars.len(), 2);
    assert_eq!(blocks[0].bars[0].value, 93.0);
    assert_eq!(blocks[0].bars[0].band, Band::Green);
    assert_eq!(blocks[0].bars[1].value, 0.0);
    assert_eq!(blocks[0].bars[1].band, Band::Red);
    assert_eq!(blocks[1].name, "Codex");
    assert_eq!(blocks[1].percent_text, "40 %");

    let consumed = build_widget_data(&providers, DisplayMode::Consomme);
    assert_eq!(consumed[0].percent_text, "100 %", "mode consomme sur le bloc le plus contraint");
    assert_eq!(consumed[1].percent_text, "60 %");
    assert_eq!(consumed[0].bars[0].value, 7.0);
    assert_eq!(consumed[0].bars[0].band, Band::Green, "la barre garde la couleur du restant");
}

#[test]
fn widget_paire_session_semaine() {
    let providers = fixture_providers();
    let (session, week) = provider_widget_windows(&providers[1]);
    assert_eq!(session.unwrap().label_fr, "Session · 5 h");
    assert_eq!(week.unwrap().label_fr, "Semaine");

    let (session, week) = provider_widget_windows(&providers[2]);
    assert_eq!(session.unwrap().label_fr, "Session · 5 h");
    assert_eq!(week.unwrap().label_fr, "Semaine");

    let one = providers_of(
        r#"{"providers":[{"slug":"anthropic","name":"Anthropic","authenticated":true,"usage":{"windows":[{"label":"Session","used_percent":10.0,"scope":"account"}]}}]}"#,
    );
    let (session, week) = provider_widget_windows(&one[0]);
    assert_eq!(session.unwrap().label_fr, "Session · 5 h");
    assert!(week.is_none());

    let unknown = providers_of(
        r#"{"providers":[{"slug":"x","name":"X","authenticated":true,"usage":{"windows":[{"label":"Alpha","used_percent":10.0,"scope":"account"},{"label":"Beta","used_percent":20.0,"scope":"account"}]}}]}"#,
    );
    let (session, week) = provider_widget_windows(&unknown[0]);
    assert_eq!(session.unwrap().label, "Alpha");
    assert_eq!(week.unwrap().label, "Beta");
}

#[test]
fn widget_ollama_credits_du_mois() {
    let ollama = providers_of(
        r#"{"providers":[{"slug":"ollama-cloud","name":"Ollama Cloud","authenticated":true,"usage":{"windows":[{"label":"Monthly credits","used_percent":36.1218,"resets_at":"2026-11-22T20:49:06+00:00","scope":"account"}]}}]}"#,
    );
    assert_eq!(ollama.len(), 1);
    assert_eq!(ollama[0].windows[0].label_fr, "Crédits du mois");
    let (session, week) = provider_widget_windows(&ollama[0]);
    assert!(session.is_none());
    assert_eq!(week.unwrap().label_fr, "Crédits du mois");
    assert_eq!(tray_state(&ollama, "ok", "", DisplayMode::Restant).text, "64");
    let blocks = build_widget_data(&ollama, DisplayMode::Restant);
    assert_eq!(blocks[0].name, "Ollama");
    assert_eq!(blocks[0].bars.len(), 1);
    assert_eq!(blocks[0].bars[0].value, 64.0);
}

#[test]
fn filtre_des_fournisseurs_affiches() {
    let providers = fixture_providers();
    // Par defaut : seuls les fournisseurs avec des donnees de quota.
    let visible = visible_providers(&providers, &[], &[]);
    let slugs: Vec<&str> = visible.iter().map(|provider| provider.slug.as_str()).collect();
    assert_eq!(slugs, vec!["anthropic", "openai-codex"]);

    // Masquer un fournisseur avec donnees.
    let hidden = vec!["anthropic".to_string()];
    let visible = visible_providers(&providers, &[], &hidden);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].slug, "openai-codex");

    // Afficher explicitement un fournisseur sans donnees.
    let shown = vec!["nous".to_string()];
    let visible = visible_providers(&providers, &shown, &[]);
    let slugs: Vec<&str> = visible.iter().map(|provider| provider.slug.as_str()).collect();
    assert_eq!(slugs, vec!["nous", "anthropic", "openai-codex"]);

    // Une entree dans les deux listes : le masquage gagne.
    let visible = visible_providers(&providers, &shown, &shown);
    assert!(!visible.iter().any(|provider| provider.slug == "nous"));
}

// ---------------------------------------------------------------------------
// Echelle, ancrage, visibilite (cas de la version 1.3.0)
// ---------------------------------------------------------------------------

#[test]
fn ancrage_et_repli() {
    let notify = Some(Rect::new(1700.0, 1040.0, 1920.0, 1080.0));
    let place = widget_placement(&PlacementParams {
        bar_right: 1920.0,
        widget_width: 100.0,
        notify_rect: notify,
        ..Default::default()
    });
    assert_eq!(place.x, 1594);
    assert!(place.anchored && !place.used_fallback);

    let fallback = widget_placement(&PlacementParams {
        bar_right: 1920.0,
        widget_width: 100.0,
        ..Default::default()
    });
    assert_eq!(fallback.x, 1600);
    assert!(fallback.used_fallback && !fallback.anchored);
}

#[test]
fn repli_de_visibilite() {
    let (count, fallback) = visibility_failure_state(1, false, 2);
    assert_eq!(count, 2);
    assert!(fallback);
    let (count, fallback) = visibility_failure_state(2, true, 2);
    assert_eq!(count, 0);
    assert!(!fallback);

    let screen = Some(Rect::new(0.0, 0.0, 2560.0, 1440.0));
    let bar = Some(Rect::new(0.0, 1400.0, 2560.0, 1440.0));
    assert!(!taskbar_hidden(bar, screen, 2.0));
    assert!(taskbar_hidden(Some(Rect::new(0.0, 1440.0, 2560.0, 1480.0)), screen, 2.0));
}

#[test]
fn couleurs_de_bande() {
    assert_eq!(band_color(Band::Green), Rgb::new(104, 200, 110));
    assert_eq!(badge_color(Band::Red), Rgb::new(209, 79, 79));
    assert_eq!(palette(false).name, "sombre");
    assert_eq!(palette(true).bar_track, Rgb::new(212, 212, 216));
}

// ---------------------------------------------------------------------------
// Connexion : PKCE, URL, callback (bout en bout, sans reseau)
// ---------------------------------------------------------------------------

#[test]
fn pkce_et_url_de_connexion() {
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(code_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

    let pair = pkce_pair();
    assert_eq!(pair.challenge, code_challenge(&pair.verifier));
    assert_eq!(pair.challenge.chars().count(), 43);

    let url = authorize_url("https://hermes.example.com", &pair.challenge, &pair.state, "http://127.0.0.1:5000/callback", Some("basic"));
    assert!(url.starts_with("https://hermes.example.com/auth/native/authorize?code_challenge="));
    assert!(url.contains("&code_challenge_method=S256&"));
    assert!(url.contains("&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback&"));
    assert!(url.ends_with("&provider=basic"));
}

#[test]
fn callback_complet() {
    let pair = pkce_pair();
    let target = format!("/callback?code=le-code&state={}", pair.state);
    let head = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    let request = parse_http_request(head.as_bytes()).unwrap();
    let outcome = evaluate_callback(&request, &pair.state);
    assert_eq!(outcome, CallbackOutcome::Accepted { code: "le-code".to_string() });
    let page = callback_page(&outcome);
    assert_eq!(page.status, 200);
    let response = http_response(&page);
    assert!(response.contains("Connexion réussie"));
    assert!(response.contains("Content-Length: "));

    let forged = format!("GET /callback?code=le-code&state=autre HTTP/1.1\r\n\r\n");
    let request = parse_http_request(forged.as_bytes()).unwrap();
    assert_eq!(evaluate_callback(&request, &pair.state), CallbackOutcome::InvalidState);
}

// ---------------------------------------------------------------------------
// Configuration : compatibilite 1.3.0
// ---------------------------------------------------------------------------

#[test]
fn config_compatible_1_3_0() {
    let config = Config::from_text(
        r#"{"BaseUrl":"https://hermes.example.com","RefreshMinutes":5,"WidgetEnabled":true,
        "WidgetX":null,"WidgetAttach":true,"DisplayMode":"restant"}"#,
    );
    assert_eq!(config.base_url, "https://hermes.example.com");
    assert_eq!(config.refresh_minutes, 5);
    assert_eq!(config.widget_x, None);
    assert_eq!(config.display_mode, DisplayMode::Restant);
    assert!(config.shown_providers.is_empty());
    assert!(config.hidden_providers.is_empty());

    // Une BaseUrl non https est refusee : pas de serveur (aucune valeur par defaut).
    let plain = Config::from_text(r#"{"BaseUrl":"http://hermes.example.com"}"#);
    assert_eq!(plain.base_url, "");
}

// ---------------------------------------------------------------------------
// Installation propre (2.2.0)
// ---------------------------------------------------------------------------

#[test]
fn installation_depuis_le_zip() {
    let install = r"C:\Users\Alice\AppData\Local\Programs\HermesQuotaTray\HermesQuotaTray.exe";
    let zipped = r"C:\Users\Alice\Downloads\HermesQuotaTray-2.2.0\HermesQuotaTray.exe";
    assert!(should_install(zipped, install), "le dossier extrait doit se copier");
    assert!(!should_install(install, install), "pas de recopie en boucle");
    assert!(!should_install(
        r"c:/users/alice/appdata/local/programs/hermesquotatray/hermesquotatray.exe",
        install
    ));
    assert_eq!(normalize_windows_path(" C:/Temp/X.EXE "), r"c:\temp\x.exe");
}

#[test]
fn panneau_date_en_heure_locale() {
    let providers = providers_of(
        r#"{"providers":[{"slug":"ollama-cloud","name":"Ollama Cloud","authenticated":true,
        "usage":{"windows":[{"label":"Monthly credits","used_percent":36.1218,"resets_at":"2026-11-18T04:10:00Z","scope":"account"}]}}]}"#,
    );
    let layout = popup_layout_at(
        &PopupInput { providers: &providers, local_offset_seconds: 3600, ..Default::default() },
        now("2026-11-17T12:00:00Z"),
    );
    let reset = layout.rows.iter().find(|row| row.kind == RowKind::Reset).expect("date");
    assert_eq!(reset.text, "Réinitialisation le 18/11 à 05:10", "fuseau local fixe");
    assert!(layout.rows.iter().any(|row| row.text == "Crédits du mois"));
    assert!(layout.rows.iter().any(|row| row.badge == "ollama"));
}

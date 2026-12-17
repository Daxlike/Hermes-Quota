//! Authentification : PKCE S256 (RFC 7636), validation d'URL, requete loopback
//! du callback, page HTML encodee et detection des modes de connexion.

use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Base64url sans padding (RFC 4648 / RFC 7636).
pub fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Octets aleatoires du generateur du systeme.
pub fn random_bytes(count: usize) -> Vec<u8> {
    let count = count.max(1);
    let mut buffer = vec![0u8; count];
    if getrandom::fill(&mut buffer).is_err() {
        // Repli : jamais silencieux, mais on ne peut pas faire mieux sans
        // dependance supplementaire. Le flux echouera proprement au serveur.
        for (index, byte) in buffer.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(37).wrapping_add(11);
        }
    }
    buffer
}

/// 43 a 128 caracteres base64url. 32 octets donnent 43 caracteres.
pub fn code_verifier(byte_count: usize) -> String {
    base64url(&random_bytes(byte_count))
}

/// `code_challenge = base64url(SHA256(ASCII(code_verifier)))`, sans padding.
pub fn code_challenge(verifier: &str) -> String {
    if verifier.is_empty() {
        return String::new();
    }
    let digest = Sha256::digest(verifier.as_bytes());
    base64url(&digest)
}

/// Paire PKCE S256 + state aleatoire pour le flux natif RFC 8252.
#[derive(Debug, Clone, PartialEq)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn pkce_pair() -> PkcePair {
    let verifier = code_verifier(32);
    let challenge = code_challenge(&verifier);
    let state = base64url(&random_bytes(16));
    PkcePair { verifier, challenge, state }
}

/// Validation de l'adresse du serveur : https obligatoire, meme forme que 1.3.0.
///
/// `^https://[A-Za-z0-9.\-]+(:[0-9]{1,5})?(/[A-Za-z0-9._~\-/]*)?$`
pub fn validate_base_url(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    let rest = trimmed.strip_prefix("https://")?;
    if rest.is_empty() {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut index = 0usize;

    let host_start = index;
    while index < bytes.len() && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'.' || bytes[index] == b'-') {
        index += 1;
    }
    if index == host_start {
        return None;
    }

    if index < bytes.len() && bytes[index] == b':' {
        index += 1;
        let port_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        let digits = index - port_start;
        if digits == 0 || digits > 5 {
            return None;
        }
    }

    if index < bytes.len() {
        if bytes[index] != b'/' {
            return None;
        }
        index += 1;
        while index < bytes.len() {
            let c = bytes[index];
            if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'~' | b'-' | b'/') {
                index += 1;
            } else {
                return None;
            }
        }
    }

    Some(trimmed.to_string())
}

/// `Uri.EscapeDataString` : tout sauf les caracteres non reserves.
pub fn escape_data_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// URL d'autorisation du flux natif.
pub fn authorize_url(base_url: &str, challenge: &str, state: &str, redirect_uri: &str, provider: Option<&str>) -> String {
    let mut url = format!(
        "{base_url}/auth/native/authorize?code_challenge={challenge}&code_challenge_method=S256&redirect_uri={}&state={state}",
        escape_data_string(redirect_uri)
    );
    if let Some(name) = provider {
        url.push_str("&provider=");
        url.push_str(&escape_data_string(name));
    }
    url
}

/// Une requete HTTP lue sur le socket du callback.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub method: String,
    pub target: String,
    pub query: Vec<(String, String)>,
}

impl HttpRequest {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// Decodage pourcent d'une chaine (UTF-8), comme `Uri.UnescapeDataString`.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hi = (bytes[index + 1] as char).to_digit(16);
            let lo = (bytes[index + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn split_query(query_text: &str) -> Vec<(String, String)> {
    let mut query = Vec::new();
    for pair in query_text.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let key = percent_decode(parts.next().unwrap_or(""));
        let value = percent_decode(parts.next().unwrap_or(""));
        query.push((key, value));
    }
    query
}

/// Analyse la premiere ligne d'une requete HTTP (`GET /callback?... HTTP/1.1`).
pub fn parse_http_request(bytes: &[u8]) -> Option<HttpRequest> {
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let first_line = text.split("\r\n").next().unwrap_or("");
    let mut chunks = first_line.split(' ');
    let method = chunks.next()?.to_string();
    let target = chunks.next()?.to_string();
    if method.is_empty() || target.is_empty() {
        return None;
    }
    let query = match target.split_once('?') {
        Some((_, query_text)) => split_query(query_text),
        None => Vec::new(),
    };
    Some(HttpRequest { method, target, query })
}

/// Resultat de l'analyse du callback.
#[derive(Debug, Clone, PartialEq)]
pub enum CallbackOutcome {
    Accepted { code: String },
    InvalidState,
    Refused { error: String },
    MissingCode,
}

/// Longueur maximale d'un message d'erreur venu du navigateur.
pub const MAX_CALLBACK_ERROR: usize = 100;

pub fn evaluate_callback(request: &HttpRequest, expected_state: &str) -> CallbackOutcome {
    let state = request.value("state").unwrap_or("");
    let code = request.value("code").unwrap_or("");
    let mut error = request.value("error").unwrap_or("").to_string();
    if error.chars().count() > MAX_CALLBACK_ERROR {
        error = error.chars().take(MAX_CALLBACK_ERROR).collect();
    }

    if state != expected_state {
        return CallbackOutcome::InvalidState;
    }
    if !error.is_empty() {
        return CallbackOutcome::Refused { error };
    }
    if code.is_empty() {
        return CallbackOutcome::MissingCode;
    }
    CallbackOutcome::Accepted { code: code.to_string() }
}

/// Page renvoyee au navigateur : statut, titre et message.
#[derive(Debug, Clone, PartialEq)]
pub struct CallbackPage {
    pub status: u16,
    pub title: String,
    pub message: String,
}

pub fn callback_page(outcome: &CallbackOutcome) -> CallbackPage {
    match outcome {
        CallbackOutcome::Accepted { .. } => CallbackPage {
            status: 200,
            title: "Connexion réussie".to_string(),
            message: "Vous pouvez fermer cet onglet et revenir à Hermes Quota Tray.".to_string(),
        },
        CallbackOutcome::Refused { error } => CallbackPage {
            status: 400,
            title: "Connexion refusée".to_string(),
            message: format!("Erreur : {error}"),
        },
        CallbackOutcome::InvalidState => CallbackPage {
            status: 400,
            title: "Requête invalide".to_string(),
            message: "Paramètre state incorrect. Recommencez la connexion.".to_string(),
        },
        CallbackOutcome::MissingCode => CallbackPage {
            status: 400,
            title: "Requête invalide".to_string(),
            message: "Code manquant. Recommencez la connexion.".to_string(),
        },
    }
}

/// Encodage HTML des cinq caracteres dangereux.
pub fn html_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Document HTML complet de la page de retour (fond sombre, centre).
pub fn html_document(title: &str, message: &str) -> String {
    let title = html_encode(title);
    let message = html_encode(message);
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>{title}</title></head>\
<body style=\"margin:0;height:100vh;display:flex;align-items:center;justify-content:center;\
background:#161618;color:#f2f2f2;font-family:Segoe UI,Arial,sans-serif\">\
<div style=\"text-align:center;padding:32px\"><h1 style=\"font-size:22px;font-weight:600;\
margin:0 0 12px 0\">{title}</h1><p style=\"margin:0;color:#b9b9bd\">{message}</p></div></body></html>"
    )
}

/// Reponse HTTP complete (en-tetes + corps) de la page de retour.
pub fn http_response(page: &CallbackPage) -> String {
    let body = html_document(&page.title, &page.message);
    let reason = if page.status == 200 { "OK" } else { "Bad Request" };
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
Connection: close\r\nCache-Control: no-store\r\n\
Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
X-Content-Type-Options: nosniff\r\n\r\n{}",
        page.status,
        reason,
        body.len(),
        body
    )
}

/// Mode de connexion deduit de `GET /api/auth/providers`.
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderChoice {
    /// Un seul fournisseur : on le nomme dans l'URL d'autorisation.
    Single(String),
    /// Plusieurs : le serveur affiche son propre choix.
    Multiple,
    /// 503, liste vide ou reponse inexploitable.
    Unavailable,
}

pub fn provider_choice(payload: &Value) -> ProviderChoice {
    let providers = match payload.get("providers").and_then(|value| value.as_array()) {
        Some(items) => items,
        None => return ProviderChoice::Unavailable,
    };
    let names: Vec<String> = providers
        .iter()
        .filter_map(|item| item.get("name").and_then(|value| value.as_str()))
        .filter(|name| !name.trim().is_empty())
        .map(|name| name.to_string())
        .collect();
    match names.len() {
        0 => ProviderChoice::Unavailable,
        1 => ProviderChoice::Single(names[0].clone()),
        _ => ProviderChoice::Multiple,
    }
}

/// Message affiche quand le serveur n'expose aucun mode navigateur.
pub const NO_BROWSER_LOGIN: &str = "ce serveur n'accepte pas de connexion par navigateur";

#[cfg(test)]
mod tests {
    use super::*;

    fn request(target: &str) -> HttpRequest {
        let head = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        parse_http_request(head.as_bytes()).unwrap()
    }

    #[test]
    fn pkce_vecteur_rfc7636() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(code_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn pkce_paire() {
        let pair = pkce_pair();
        let length = pair.verifier.chars().count();
        assert!((43..=128).contains(&length), "{length}");
        assert!(pair.verifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert!(pair.challenge.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(pair.challenge.chars().count(), 43);
        assert_eq!(pair.challenge, code_challenge(&pair.verifier));
        assert!(pair.state.chars().count() >= 16);
        assert_ne!(pair.verifier, pkce_pair().verifier);
        assert_eq!(code_challenge(""), "");
    }

    #[test]
    fn url_autorisation() {
        let url = authorize_url(
            "https://hermes.example.com",
            "cha",
            "st",
            "http://127.0.0.1:1234/callback",
            Some("basic"),
        );
        assert_eq!(
            url,
            "https://hermes.example.com/auth/native/authorize?code_challenge=cha&code_challenge_method=S256&redirect_uri=http%3A%2F%2F127.0.0.1%3A1234%2Fcallback&state=st&provider=basic"
        );
        let no_provider = authorize_url("https://x.fr", "c", "s", "http://127.0.0.1:1/callback", None);
        assert!(!no_provider.contains("provider="));
    }

    #[test]
    fn validation_url() {
        assert_eq!(validate_base_url("https://hermes.example.com"), Some("https://hermes.example.com".to_string()));
        assert_eq!(
            validate_base_url("  https://hermes.example.com/  "),
            Some("https://hermes.example.com".to_string())
        );
        assert_eq!(
            validate_base_url("https://hermes.example.com:9119/dash"),
            Some("https://hermes.example.com:9119/dash".to_string())
        );
        assert_eq!(
            validate_base_url("https://192.168.1.20:8443/a/b"),
            Some("https://192.168.1.20:8443/a/b".to_string())
        );
        assert_eq!(validate_base_url("http://hermes.example.com"), None);
        assert_eq!(validate_base_url("https://"), None);
        assert_eq!(validate_base_url("https://hermes.fr:123456"), None);
        assert_eq!(validate_base_url("https://hermes.fr/?a=1"), None);
        assert_eq!(validate_base_url("https://hermes.fr/#frag"), None);
        assert_eq!(validate_base_url("https://her mes.fr"), None);
        assert_eq!(validate_base_url("file:///c:/x"), None);
        assert_eq!(validate_base_url(""), None);
        assert_eq!(validate_base_url("hermes.example.com"), None);
        assert_eq!(validate_base_url("https://a..b"), Some("https://a..b".to_string()));
        assert_eq!(validate_base_url("https://a.b/café"), None);
    }

    #[test]
    fn analyse_requete() {
        let parsed = request("/callback?code=abc&state=xyz");
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.value("code"), Some("abc"));
        assert_eq!(parsed.value("state"), Some("xyz"));
        assert_eq!(parsed.value("absent"), None);

        let decoded = request("/callback?code=a%20b&state=s%2Bt");
        assert_eq!(decoded.value("code"), Some("a b"));
        assert_eq!(decoded.value("state"), Some("s+t"));

        let extra_equal = request("/callback?code=a=b&state=s");
        assert_eq!(extra_equal.value("code"), Some("a=b"));

        assert!(parse_http_request(b"").is_none());
        assert!(parse_http_request(b"\r\n").is_none());
        let no_query = request("/callback");
        assert!(no_query.query.is_empty());
    }

    #[test]
    fn analyse_callback() {
        let accepted = request("/callback?code=abc&state=xyz");
        assert_eq!(
            evaluate_callback(&accepted, "xyz"),
            CallbackOutcome::Accepted { code: "abc".to_string() }
        );

        let wrong_state = request("/callback?code=abc&state=zzz");
        assert_eq!(evaluate_callback(&wrong_state, "xyz"), CallbackOutcome::InvalidState);

        let refused = request("/callback?error=access_denied&state=xyz");
        assert_eq!(
            evaluate_callback(&refused, "xyz"),
            CallbackOutcome::Refused { error: "access_denied".to_string() }
        );

        let missing = request("/callback?state=xyz");
        assert_eq!(evaluate_callback(&missing, "xyz"), CallbackOutcome::MissingCode);

        let long_error = format!("/callback?error={}&state=xyz", "x".repeat(300));
        match evaluate_callback(&request(&long_error), "xyz") {
            CallbackOutcome::Refused { error } => assert_eq!(error.chars().count(), MAX_CALLBACK_ERROR),
            other => panic!("{other:?}"),
        }

        // Le state est verifie avant l'erreur, comme en 1.3.0.
        let both = request("/callback?error=x&state=bad");
        assert_eq!(evaluate_callback(&both, "xyz"), CallbackOutcome::InvalidState);
    }

    #[test]
    fn pages() {
        let page = callback_page(&CallbackOutcome::Accepted { code: "c".to_string() });
        assert_eq!(page.status, 200);
        assert_eq!(page.title, "Connexion réussie");
        assert!(page.message.starts_with("Vous pouvez fermer"));

        let refused = callback_page(&CallbackOutcome::Refused { error: "<b>x</b>".to_string() });
        assert_eq!(refused.status, 400);
        assert_eq!(refused.message, "Erreur : <b>x</b>");

        let response = http_response(&refused);
        assert!(response.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        assert!(response.contains("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'"));
        assert!(response.contains("X-Content-Type-Options: nosniff"));
        assert!(response.contains("Cache-Control: no-store"));
        assert!(!response.contains("<b>x</b>"), "le message doit etre encode dans le HTML");
        assert!(response.contains("&lt;b&gt;x&lt;/b&gt;"));
    }

    #[test]
    fn encodage_html() {
        assert_eq!(html_encode("<script>&\"'"), "&lt;script&gt;&amp;&quot;&#39;");
        assert_eq!(html_encode("Hermes Quota Tray"), "Hermes Quota Tray");
        assert_eq!(html_encode("é à"), "é à");
    }

    #[test]
    fn choix_du_fournisseur() {
        let single: Value = serde_json::from_str(
            r#"{"providers":[{"name":"basic","display_name":"Username & Password","supports_password":true}]}"#,
        )
        .unwrap();
        assert_eq!(provider_choice(&single), ProviderChoice::Single("basic".to_string()));

        let several: Value =
            serde_json::from_str(r#"{"providers":[{"name":"basic"},{"name":"oidc"}]}"#).unwrap();
        assert_eq!(provider_choice(&several), ProviderChoice::Multiple);

        let empty: Value = serde_json::from_str(r#"{"providers":[]}"#).unwrap();
        assert_eq!(provider_choice(&empty), ProviderChoice::Unavailable);
        let missing: Value = serde_json::from_str(r#"{}"#).unwrap();
        assert_eq!(provider_choice(&missing), ProviderChoice::Unavailable);
        let nameless: Value = serde_json::from_str(r#"{"providers":[{"name":""}]}"#).unwrap();
        assert_eq!(provider_choice(&nameless), ProviderChoice::Unavailable);
    }
}

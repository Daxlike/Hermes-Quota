//! Thread reseau : detection du mode de connexion, rafraichissement du jeton,
//! flux natif RFC 8252 et lecture de `/api/model/options`. Jamais sur le thread
//! de l'interface : le resultat revient par canal et `PostMessageW`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use hermes_quota_tray::core::auth::{
    authorize_url, callback_page, evaluate_callback, http_response, parse_http_request, pkce_pair,
    provider_choice, CallbackOutcome, ProviderChoice,
};

use crate::win::api;

/// Demande de rafraichissement adressee au thread reseau.
pub struct RefreshRequest {
    pub base_url: String,
    pub token_path: PathBuf,
    pub access_token: String,
    pub expires_at: f64,
    pub allow_login: bool,
    pub force_login: bool,
    pub provider: String,
}

/// Resultat renvoye a l'interface (aucun jeton dans le journal).
pub struct RefreshOutcome {
    pub ok: bool,
    pub payload: String,
    pub error: String,
    pub auth: String,
    pub access_token: String,
    pub expires_at: f64,
    pub provider: String,
    pub log: Vec<String>,
}

enum HttpOutcome {
    Ok(String),
    Status(u16),
    Network,
}

fn agent() -> ureq::Agent {
    // TLS Windows (Schannel) avec le magasin de certificats du systeme. Sans ces deux
    // reglages, ureq choisit Rustls (non compile) et les racines WebPki (non compilees) :
    // il panique au premier appel https, ce qui arrete tout le processus (panic = abort).
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .build();
    config.into()
}

fn call(agent: &ureq::Agent, method: &str, url: &str, token: Option<&str>, body: Option<&str>) -> HttpOutcome {
    let bearer = token.filter(|value| !value.is_empty()).map(|value| format!("Bearer {value}"));
    let result = match body {
        Some(payload) => {
            let mut request = agent
                .post(url)
                .header("Content-Type", "application/json")
                .header("Accept", "application/json");
            if let Some(bearer) = &bearer {
                request = request.header("Authorization", bearer);
            }
            request.send(payload)
        }
        None => {
            let mut request = agent.get(url).header("Accept", "application/json");
            if let Some(bearer) = &bearer {
                request = request.header("Authorization", bearer);
            }
            let _ = method;
            request.call()
        }
    };
    match result {
        Ok(mut response) => match response.body_mut().read_to_string() {
            Ok(text) => HttpOutcome::Ok(text),
            Err(_) => HttpOutcome::Network,
        },
        Err(ureq::Error::StatusCode(code)) => HttpOutcome::Status(code),
        Err(_) => HttpOutcome::Network,
    }
}

fn read_token(path: &PathBuf) -> Option<String> {
    let encrypted = std::fs::read(path).ok()?;
    let plain = api::unprotect(&encrypted)?;
    String::from_utf8(plain).ok()
}

fn write_token(path: &PathBuf, token: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match api::protect(token.as_bytes()) {
        Some(encrypted) => std::fs::write(path, encrypted).is_ok(),
        None => false,
    }
}

/// `POST /auth/native/refresh` : jeton, expiration, nouveau refresh, provider.
struct Refreshed {
    access_token: String,
    expires_at: f64,
    provider: String,
    /// -1 : aucun jeton enregistre, 0 : reseau, sinon statut HTTP.
    status: i32,
}

fn refresh_tokens(agent: &ureq::Agent, base_url: &str, token_path: &PathBuf, provider: &str) -> Refreshed {
    let mut result = Refreshed {
        access_token: String::new(),
        expires_at: 0.0,
        provider: provider.to_string(),
        status: -1,
    };
    let refresh = match read_token(token_path) {
        Some(value) if !value.is_empty() => value,
        _ => return result,
    };
    let body = serde_json::json!({ "refresh_token": refresh, "provider": provider }).to_string();
    match call(agent, "POST", &format!("{base_url}/auth/native/refresh"), None, Some(&body)) {
        HttpOutcome::Ok(text) => {
            result.status = 200;
            if let Ok(payload) = serde_json::from_str::<serde_json::Value>(&text) {
                result.access_token = payload
                    .get("access_token")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                result.expires_at = payload.get("expires_at").and_then(|value| value.as_f64()).unwrap_or(0.0);
                if let Some(new_token) = payload.get("refresh_token").and_then(|value| value.as_str()) {
                    if !new_token.is_empty() {
                        write_token(token_path, new_token);
                    }
                }
                if let Some(name) = payload.get("provider").and_then(|value| value.as_str()) {
                    if !name.is_empty() {
                        result.provider = name.to_string();
                    }
                }
            }
        }
        HttpOutcome::Status(code) => result.status = code as i32,
        HttpOutcome::Network => result.status = 0,
    }
    result
}

struct LoginResult {
    access_token: String,
    expires_at: f64,
    provider: String,
    error: String,
}

/// Flux natif RFC 8252 : PKCE S256, callback loopback, jeton, refresh token DPAPI.
fn login(agent: &ureq::Agent, base_url: &str, token_path: &PathBuf, provider_hint: &str) -> LoginResult {
    let mut result = LoginResult {
        access_token: String::new(),
        expires_at: 0.0,
        provider: provider_hint.to_string(),
        error: "login-error".to_string(),
    };

    // Mode de connexion : un seul fournisseur -> on le nomme, plusieurs -> le
    // serveur affiche son choix, aucun -> pas de connexion navigateur.
    let provider = match call(agent, "GET", &format!("{base_url}/api/auth/providers"), None, None) {
        HttpOutcome::Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(payload) => match provider_choice(&payload) {
                ProviderChoice::Single(name) => Some(name),
                ProviderChoice::Multiple => None,
                ProviderChoice::Unavailable => {
                    result.error = "login-unavailable".to_string();
                    return result;
                }
            },
            Err(_) => {
                result.error = "login-unavailable".to_string();
                return result;
            }
        },
        HttpOutcome::Status(_) | HttpOutcome::Network => {
            result.error = "login-unavailable".to_string();
            return result;
        }
    };
    if let Some(name) = &provider {
        result.provider = name.clone();
    }

    let pair = pkce_pair();
    let listener = match TcpListener::bind(("127.0.0.1", 0)) {
        Ok(listener) => listener,
        Err(_) => return result,
    };
    let port = match listener.local_addr() {
        Ok(address) => address.port(),
        Err(_) => return result,
    };
    let _ = listener.set_nonblocking(true);
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let url = authorize_url(base_url, &pair.challenge, &pair.state, &redirect, provider.as_deref());
    if !api::open_target(&url) {
        result.error = "login-error".to_string();
        return result;
    }

    let deadline = Instant::now() + Duration::from_secs(300);
    let mut code = String::new();
    while Instant::now() < deadline && code.is_empty() {
        match listener.accept() {
            Ok((mut client, _address)) => {
                let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buffer = [0u8; 8192];
                let read = client.read(&mut buffer).unwrap_or(0);
                if read == 0 {
                    continue;
                }
                let request = match parse_http_request(&buffer[..read]) {
                    Some(request) => request,
                    None => continue,
                };
                let outcome = evaluate_callback(&request, &pair.state);
                let page = callback_page(&outcome);
                let response = http_response(&page);
                let _ = client.write_all(response.as_bytes());
                let _ = client.flush();
                if let CallbackOutcome::Accepted { code: value } = outcome {
                    code = value;
                }
            }
            Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    if code.is_empty() {
        result.error = "login-timeout".to_string();
        return result;
    }

    let body = serde_json::json!({ "code": code, "code_verifier": pair.verifier }).to_string();
    match call(agent, "POST", &format!("{base_url}/auth/native/token"), None, Some(&body)) {
        HttpOutcome::Ok(text) => {
            let payload: serde_json::Value = match serde_json::from_str(&text) {
                Ok(payload) => payload,
                Err(_) => {
                    result.error = "login-token".to_string();
                    return result;
                }
            };
            result.access_token = payload
                .get("access_token")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            result.expires_at = payload.get("expires_at").and_then(|value| value.as_f64()).unwrap_or(0.0);
            if let Some(name) = payload.get("provider").and_then(|value| value.as_str()) {
                if !name.is_empty() {
                    result.provider = name.to_string();
                }
            }
            if let Some(refresh) = payload.get("refresh_token").and_then(|value| value.as_str()) {
                if !refresh.is_empty() {
                    write_token(token_path, refresh);
                }
            }
            if result.access_token.is_empty() {
                result.error = "login-token".to_string();
            } else {
                result.error.clear();
            }
        }
        HttpOutcome::Status(_) | HttpOutcome::Network => result.error = "login-token".to_string(),
    }
    result
}

/// Corps du thread : meme enchainement que le runspace de la version 1.3.0.
pub fn run_job(request: RefreshRequest) -> RefreshOutcome {
    let mut outcome = RefreshOutcome {
        ok: false,
        payload: String::new(),
        error: String::new(),
        auth: "ok".to_string(),
        access_token: String::new(),
        expires_at: 0.0,
        provider: request.provider.clone(),
        log: Vec::new(),
    };
    let agent = agent();
    let mut token = request.access_token.clone();
    let mut expires = request.expires_at;

    if request.force_login {
        token.clear();
        expires = 0.0;
    }
    if !token.is_empty() {
        let now = api::now_epoch();
        if expires > 0.0 && expires <= now + 60.0 {
            token.clear();
        }
    }

    // Une reconnexion demandee explicitement va directement au navigateur :
    // « Se reconnecter » doit rouvrir la page de connexion, pas reutiliser le
    // jeton enregistre.
    let mut refresh_status: i32 = -1;
    if token.is_empty() && !request.force_login {
        let refreshed = refresh_tokens(&agent, &request.base_url, &request.token_path, &outcome.provider);
        outcome.provider = refreshed.provider.clone();
        refresh_status = refreshed.status;
        if !refreshed.access_token.is_empty() {
            token = refreshed.access_token.clone();
            expires = refreshed.expires_at;
            outcome.log.push("jeton rafraichi".to_string());
        } else if refreshed.status == 401 {
            outcome.error = "session-expired".to_string();
        } else if refreshed.status == 0 {
            outcome.error = "network".to_string();
        } else if refreshed.status >= 500 {
            outcome.error = format!("http-{}", refreshed.status);
        }
    }

    // Navigateur seulement si la session est vraiment absente ou refusee : une panne
    // reseau ou serveur (demarrage de Windows avant le Wi-Fi) se reessaie sans
    // ouvrir de page de connexion.
    let login_allowed = request.allow_login
        && (request.force_login || hermes_quota_tray::core::retry::refresh_failure_needs_login(refresh_status));
    if token.is_empty() && login_allowed {
        let login_result = login(&agent, &request.base_url, &request.token_path, &outcome.provider);
        if !login_result.access_token.is_empty() {
            token = login_result.access_token.clone();
            expires = login_result.expires_at;
            outcome.provider = login_result.provider.clone();
            outcome.log.push("connexion navigateur reussie".to_string());
        } else {
            outcome.auth = "needs-login".to_string();
            outcome.error = login_result.error;
        }
    }

    if token.is_empty() {
        if outcome.error == "network" || outcome.error.starts_with("http-5") {
            outcome.auth = "error".to_string();
        } else {
            outcome.auth = "needs-login".to_string();
            if outcome.error.is_empty() {
                outcome.error = "not-signed-in".to_string();
            }
        }
        return outcome;
    }

    let options_url = format!("{}/api/model/options", request.base_url);
    let mut response = call(&agent, "GET", &options_url, Some(&token), None);

    if let HttpOutcome::Status(401) = response {
        let refreshed = refresh_tokens(&agent, &request.base_url, &request.token_path, &outcome.provider);
        outcome.provider = refreshed.provider.clone();
        if !refreshed.access_token.is_empty() {
            token = refreshed.access_token.clone();
            expires = refreshed.expires_at;
            response = call(&agent, "GET", &options_url, Some(&token), None);
        }
    }

    if let HttpOutcome::Status(401) = response {
        if request.allow_login {
            let login_result = login(&agent, &request.base_url, &request.token_path, &outcome.provider);
            if !login_result.access_token.is_empty() {
                token = login_result.access_token.clone();
                expires = login_result.expires_at;
                outcome.provider = login_result.provider.clone();
                response = call(&agent, "GET", &options_url, Some(&token), None);
            } else {
                outcome.error = login_result.error;
            }
        }
    }

    match response {
        HttpOutcome::Ok(payload) => {
            outcome.ok = true;
            outcome.payload = payload;
        }
        HttpOutcome::Status(401) => {
            outcome.auth = "needs-login".to_string();
            outcome.error = "session-expired".to_string();
        }
        HttpOutcome::Status(404) => outcome.error = "http-404".to_string(),
        HttpOutcome::Status(code) => outcome.error = format!("http-{code}"),
        HttpOutcome::Network => outcome.error = "network".to_string(),
    }

    outcome.access_token = token;
    outcome.expires_at = expires;
    outcome
}

/// Lance un rafraichissement dans un thread dedie et previent l'interface.
pub fn start(hwnd: isize, request: RefreshRequest, sender: Sender<RefreshOutcome>) {
    std::thread::spawn(move || {
        let provider = request.provider.clone();
        // Un incident dans ce thread ne doit jamais arreter l'application : il devient
        // une erreur affichee (profil release en panic = "unwind" pour le permettre).
        let outcome = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_job(request))) {
            Ok(outcome) => outcome,
            Err(_) => RefreshOutcome {
                ok: false,
                payload: String::new(),
                error: "internal".to_string(),
                auth: "ok".to_string(),
                access_token: String::new(),
                expires_at: 0.0,
                provider,
                log: vec!["incident interne du thread reseau (voir ligne INCIDENT INTERNE)".to_string()],
            },
        };
        let _ = sender.send(outcome);
        // SAFETY : handle de fenetre principal, message prive sans charge utile.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd as windows_sys::Win32::Foundation::HWND,
                crate::win::WM_APP_REFRESH_DONE,
                0,
                0,
            );
        }
    });
}


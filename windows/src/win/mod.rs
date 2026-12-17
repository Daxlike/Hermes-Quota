//! Application Windows : fenetre cachee, icone de notification, menu, panneau,
//! widget de barre des taches, dialogue serveur et minuteries. Le thread de
//! l'interface ne fait jamais d'appel bloquant : le reseau vit dans `net.rs`.

pub mod api;
pub mod gdi;
pub mod logging;
pub mod menu;
pub mod panel;
pub mod settings;
pub mod taskbar;
pub mod tray;
pub mod widget;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::Value;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowLongPtrW,
    KillTimer, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, MSG, SW_HIDE, WM_ACTIVATE, WM_APP,
    WM_COMMAND, WM_CONTEXTMENU, WM_CREATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DRAWITEM, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MEASUREITEM, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_OVERLAPPED, WS_POPUP,
};

use hermes_quota_tray::core::config::Config;
use hermes_quota_tray::core::geometry::scaled_pixel;
use hermes_quota_tray::core::layout::{popup_layout, PopupInput};
use hermes_quota_tray::core::model::{
    build_widget_data, is_provider_shown, providers_from_payload, tray_state, visible_providers, Band,
    QuotaProvider,
};
use hermes_quota_tray::core::text::{friendly_error, DisplayMode};
use hermes_quota_tray::core::theme::{palette, panel_palette, Palette, PanelPalette};
use hermes_quota_tray::core::time::Timestamp;

use crate::net::{RefreshOutcome, RefreshRequest};
use crate::win::gdi::{render_tray_icon, Bitmap, Fonts, GdiPlus};
use crate::win::widget::WidgetContext;

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_REFRESH_DONE: u32 = WM_APP + 2;
const TIMER_UI: usize = 1;
const TIMER_WIDGET: usize = 2;
const CLASS_MAIN: &str = "HermesQuotaTrayMain";
const CLASS_PANEL: &str = "HermesQuotaTrayPanel";
const CLASS_WIDGET: &str = "HermesQuotaTrayWidget";
const WA_INACTIVE: u32 = 0;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
/// GWLP_USERDATA.
const GWLP_USERDATA: i32 = -21;

pub struct App {
    hwnd: HWND,
    fonts: Fonts,
    config: Config,
    config_path: PathBuf,
    token_path: PathBuf,
    providers: Vec<QuotaProvider>,
    auth_state: String,
    last_error: String,
    last_updated: Option<Timestamp>,
    access_token: String,
    access_expires_at: f64,
    provider: String,
    next_refresh: Instant,
    warm_retry_at: Option<Instant>,
    warm_retry_done: bool,
    auto_relogin_done: bool,
    /// Echecs consecutifs reseau/serveur : tentatives rapprochees (core::retry).
    quick_failures: u32,
    refreshing: bool,
    receiver: Option<Receiver<RefreshOutcome>>,
    tray: Option<tray::Tray>,
    icon_text: String,
    icon_band: Band,
    panel: panel::Panel,
    widget: widget::Widget,
    scale: f64,
    light: bool,
    palette: Palette,
    panel_palette: PanelPalette,
    theme_check_at: Instant,
    taskbar_created: u32,
    header: String,
    quitting: bool,
    /// Doit etre detruit en dernier : GDI+ doit rester demarre pendant que les
    /// polices et les bitmaps sont liberes.
    _gdi: GdiPlus,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Enregistre une classe de fenetre et renvoie vrai en cas de succes.
fn register_class(name: &str, proc_: windows_sys::Win32::UI::WindowsAndMessaging::WNDPROC) -> bool {
    let name = wide(name);
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc_,
        cbClsExtra: 0,
        cbWndExtra: 0,
        // SAFETY : handle du module courant.
        hInstance: unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) },
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    // SAFETY : structure complete, pointeur de nom valable pendant l'appel.
    unsafe { RegisterClassExW(&class) != 0 }
}

fn create_window(class: &str, ex_style: u32, style: u32, param: *mut App) -> HWND {
    let class = wide(class);
    let title = wide(api::APP_TITLE);
    // SAFETY : classe enregistree, parametre transmis tel quel a WM_CREATE.
    unsafe {
        CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            10,
            10,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()),
            param as *const core::ffi::c_void,
        )
    }
}

impl App {
    fn new(hwnd: HWND, gdi: GdiPlus, fonts: Fonts) -> App {
        let config_path = api::config_path();
        let config = std::fs::read_to_string(&config_path)
            .map(|text| Config::from_text(&text))
            .unwrap_or_default();
        let light = api::system_uses_light_theme();
        api::set_menu_theme(light);
        // Message diffuse par l'Explorateur quand la barre est recreee.
        let taskbar_name = wide("TaskbarCreated");
        // SAFETY : nom de message valide.
        let taskbar_created = unsafe { RegisterWindowMessageW(taskbar_name.as_ptr()) };
        App {
            hwnd,
            fonts,
            config,
            config_path,
            token_path: api::token_path(),
            providers: Vec::new(),
            auth_state: "ok".to_string(),
            last_error: String::new(),
            last_updated: None,
            access_token: String::new(),
            access_expires_at: 0.0,
            provider: "basic".to_string(),
            next_refresh: Instant::now(),
            warm_retry_at: None,
            warm_retry_done: false,
            auto_relogin_done: false,
            quick_failures: 0,
            refreshing: false,
            receiver: None,
            tray: None,
            icon_text: String::new(),
            icon_band: Band::Grey,
            panel: panel::Panel::new(std::ptr::null_mut()),
            widget: widget::Widget::new(std::ptr::null_mut()),
            scale: api::dpi_scale(),
            light,
            palette: palette(light),
            panel_palette: panel_palette(light),
            theme_check_at: Instant::now() + Duration::from_secs(60),
            taskbar_created,
            header: format!("{} {}", api::APP_TITLE, api::APP_VERSION),
            quitting: false,
            _gdi: gdi,
        }
    }

    fn save_config(&self) {
        if let Some(parent) = self.config_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&self.config_path, self.config.to_text()).is_err() {
            logging::write("ecriture de config.json impossible");
        }
    }

    /// Fournisseurs retenus par la regle d'affichage (et les choix explicites).
    fn shown_providers(&self) -> Vec<QuotaProvider> {
        visible_providers(&self.providers, &self.config.shown_providers, &self.config.hidden_providers)
            .into_iter()
            .cloned()
            .collect()
    }

    fn local_offset(&self) -> i64 {
        api::local_offset_seconds(Timestamp::from_secs(api::now_epoch()))
    }

    /// Icone de notification : re-creee seulement si le contenu change.
    fn update_tray_icon(&mut self, text: &str, band: Band) {
        if text == self.icon_text && band == self.icon_band && self.tray.is_some() {
            return;
        }
        // SAFETY : metrique systeme, sans pointeur.
        let size = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSMICON,
            )
        };
        let size = if size < 8 { scaled_pixel(16.0, self.scale) } else { size.min(128) };
        let bitmap: Option<Bitmap> = render_tray_icon(text, band, size, &mut self.fonts);
        let icon = bitmap.as_ref().and_then(|bitmap| bitmap.to_hicon());
        if let (Some(icon), Some(tray)) = (icon, self.tray.as_mut()) {
            tray.set_icon(icon);
            self.icon_text = text.to_string();
            self.icon_band = band;
        }
    }

    /// Recalcule icone, infobulle, panneau et widget depuis l'etat courant.
    fn update_all(&mut self) {
        let owned = self.shown_providers();
        let state = tray_state(&owned, &self.auth_state, &self.last_error, self.config.display_mode);

        self.update_tray_icon(&state.text, state.band);
        if let Some(tray) = self.tray.as_mut() {
            let tooltip = if state.tooltip.is_empty() { api::APP_TITLE.to_string() } else { state.tooltip.clone() };
            tray.set_tooltip(&tooltip);
        }

        // Panneau : bitmap prerendu, reconstruit a chaque changement.
        let input = PopupInput {
            providers: &owned,
            mode: self.config.display_mode,
            last_updated: self.last_updated,
            local_offset_seconds: self.local_offset(),
            error_message: &self.last_error,
            auth_state: &self.auth_state,
            version: api::APP_VERSION,
        };
        let layout = popup_layout(&input);
        self.panel.render(&layout, &self.panel_palette, self.scale, &mut self.fonts);
        if self.panel.visible {
            self.panel.hide();
        }

        self.widget_update_only();
    }

    /// Widget : donnees + placement (sans toucher au reste).
    fn widget_update_only(&mut self) {
        let owned = self.shown_providers();
        let blocks = build_widget_data(&owned, self.config.display_mode);
        let context = WidgetContext {
            blocks: &blocks,
            palette: self.palette,
            scale: self.scale,
            enabled: self.config.widget_enabled,
            attach: self.config.widget_attach,
            manual_x: self.config.widget_x.map(f64::from),
        };
        let widget = &mut self.widget;
        let fonts = &mut self.fonts;
        widget.update(&context, fonts, None);
    }

    fn start_refresh(&mut self, allow_login: bool, force_login: bool, reason: &str) {
        if self.refreshing {
            return;
        }
        // Pas encore de serveur : rien a lire, l'adresse se saisit par « Serveur Hermes… ».
        if self.config.base_url.is_empty() {
            self.last_error = "Aucun serveur Hermes configuré (menu Serveur Hermes…)".to_string();
            self.update_all();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.refreshing = true;
        logging::write(&format!("rafraichissement demarre ({reason})"));
        crate::net::start(
            self.hwnd as isize,
            RefreshRequest {
                base_url: self.config.base_url.clone(),
                token_path: self.token_path.clone(),
                access_token: self.access_token.clone(),
                expires_at: self.access_expires_at,
                allow_login,
                force_login,
                provider: self.provider.clone(),
            },
            sender,
        );
    }

    fn complete_refresh(&mut self) {
        if !self.refreshing {
            return;
        }
        let outcome = match self.receiver.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
            Some(outcome) => outcome,
            None => return,
        };
        self.receiver = None;
        self.refreshing = false;

        for line in &outcome.log {
            logging::write(line);
        }
        if !outcome.access_token.is_empty() {
            self.access_token = outcome.access_token.clone();
            self.access_expires_at = outcome.expires_at;
        }
        if !outcome.provider.is_empty() {
            self.provider = outcome.provider.clone();
        }

        if outcome.ok {
            match serde_json::from_str::<Value>(&outcome.payload) {
                Ok(payload) => {
                    self.providers = providers_from_payload(&payload);
                    self.last_updated = Some(Timestamp::from_secs(api::now_epoch()));
                    self.last_error.clear();
                    self.auth_state = "ok".to_string();
                    self.auto_relogin_done = false;
                    self.quick_failures = 0;
                    logging::write(&format!("quota recu : {} fournisseurs", self.providers.len()));

                    if !self.warm_retry_done {
                        let needs_warm =
                            self.providers.iter().any(|provider| provider.authenticated && !provider.has_usage());
                        if needs_warm {
                            self.warm_retry_done = true;
                            self.warm_retry_at = Some(Instant::now() + Duration::from_secs(20));
                            logging::write("fournisseur sans usage : second appel dans 20 s");
                        }
                    }
                }
                Err(_) => {
                    self.last_error = "Réponse inattendue du serveur".to_string();
                    logging::write("payload JSON illisible");
                }
            }
        } else {
            logging::write(&format!("rafraichissement en echec : {}", outcome.error));
            self.last_error = friendly_error(&outcome.error);
            if outcome.auth == "needs-login" {
                self.auth_state = "needs-login".to_string();
                if outcome.error == "session-expired" && !self.auto_relogin_done {
                    self.auto_relogin_done = true;
                    self.update_all();
                    if let Some(tray) = self.tray.as_mut() {
                        tray.balloon("Hermes Quota", "Session expirée : reconnexion dans le navigateur");
                    }
                    self.start_refresh(true, true, "session-expiree");
                    return;
                }
                if outcome.error == "not-signed-in" || outcome.error == "session-expired" {
                    if let Some(tray) = self.tray.as_mut() {
                        tray.balloon("Hermes Quota", "Connexion Hermes requise : menu puis Se reconnecter");
                    }
                }
            } else {
                self.auth_state = "ok".to_string();
            }
        }

        // Reseau ou serveur indisponible (ex. demarrage de Windows avant le Wi-Fi) :
        // tentatives rapprochees ; session refusee : rythme normal, l'utilisateur
        // doit se reconnecter.
        if outcome.ok || self.auth_state == "needs-login" {
            self.quick_failures = 0;
        } else {
            self.quick_failures = self.quick_failures.saturating_add(1);
        }
        let normal = u64::from(self.config.refresh_minutes) * 60;
        let delay = hermes_quota_tray::core::retry::next_delay_seconds(self.quick_failures, normal);
        if self.quick_failures > 0 && delay < normal {
            logging::write(&format!("nouvelle tentative dans {delay} s"));
        }
        self.next_refresh = Instant::now() + Duration::from_secs(delay);
        self.update_all();
    }

    fn refresh_theme_if_needed(&mut self) {
        let now = Instant::now();
        if now < self.theme_check_at {
            return;
        }
        self.theme_check_at = now + Duration::from_secs(60);
        let light = api::system_uses_light_theme();
        if light == self.light {
            return;
        }
        self.light = light;
        self.palette = palette(light);
        self.panel_palette = panel_palette(light);
        api::set_menu_theme(light);
        logging::write(&format!("theme Windows : {}", self.palette.name));
        self.icon_text.clear();
        self.icon_band = Band::Grey;
        self.update_all();
    }

    fn on_command(&mut self, command: usize) {
        match command {
            menu::ID_REFRESH => self.start_refresh(false, false, "menu"),
            menu::ID_OPEN => {
                if !api::open_target(&self.config.base_url) {
                    logging::write("ouverture de l URL impossible");
                }
            }
            menu::ID_SERVER => self.open_settings(),
            menu::ID_LOGIN => {
                if let Some(tray) = self.tray.as_mut() {
                    tray.balloon("Hermes Quota", "Un onglet va s'ouvrir pour la connexion Hermes");
                }
                self.start_refresh(true, true, "menu-connexion");
            }
            menu::ID_MODE_RESTANT => self.set_mode(DisplayMode::Restant),
            menu::ID_MODE_CONSOMME => self.set_mode(DisplayMode::Consomme),
            menu::ID_WIDGET => {
                self.config.widget_enabled = !self.config.widget_enabled;
                self.save_config();
                self.widget_update_only();
            }
            menu::ID_WIDGET_ATTACH => {
                self.config.widget_attach = !self.config.widget_attach;
                if self.config.widget_attach {
                    self.widget.attach_disabled = false;
                    self.widget.attach_mode = None;
                    self.widget.placement_key.clear();
                    self.widget.visibility_fails = 0;
                    logging::write("reglage : rattachement du widget demande");
                } else {
                    self.widget.overlay_mode("config", "aucune");
                }
                self.save_config();
                self.widget_update_only();
            }
            menu::ID_WIDGET_RESET => {
                self.config.widget_x = None;
                self.save_config();
                self.widget.placement_key.clear();
                logging::write("position du widget reinitialisee");
                self.widget_update_only();
            }
            menu::ID_STARTUP => {
                let enabled = api::startup_command().is_none();
                if enabled && api::remove_legacy_startup_shortcut() {
                    logging::write("ancien raccourci de demarrage supprime");
                }
                if api::set_startup(enabled) {
                    logging::write(if enabled {
                        "demarrage automatique active"
                    } else {
                        "demarrage automatique desactive"
                    });
                } else {
                    logging::write("demarrage automatique : ecriture du registre impossible");
                }
            }
            menu::ID_QUIT => self.quit(),
            other if other >= menu::ID_PROVIDER_BASE => {
                let index = other - menu::ID_PROVIDER_BASE;
                if let Some(provider) = self.providers.get(index) {
                    let slug = provider.slug.clone();
                    let currently =
                        is_provider_shown(provider, &self.config.shown_providers, &self.config.hidden_providers);
                    self.config.toggle_provider(&slug, currently);
                    self.save_config();
                    logging::write(&format!("fournisseur {slug} : affiche={}", !currently));
                    self.update_all();
                }
            }
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: DisplayMode) {
        self.config.display_mode = mode;
        self.save_config();
        self.update_all();
    }

    fn open_settings(&mut self) {
        if let Some(result) = settings::show(self.hwnd, &self.config.base_url) {
            if result.url != self.config.base_url {
                self.config.base_url = result.url;
                self.save_config();
                self.access_token.clear();
                self.access_expires_at = 0.0;
                // Le jeton enregistre appartient a l'ancien serveur : il ne doit
                // jamais etre envoye a une autre adresse.
                if std::fs::remove_file(&self.token_path).is_ok() {
                    logging::write("changement de serveur : jeton enregistre efface");
                }
                logging::write("serveur Hermes mis a jour");
                self.start_refresh(true, true, "serveur-modifie");
            }
        }
    }

    /// Affiche le menu du clic droit a la position du curseur.
    fn show_menu(&mut self) {
        let mut providers = Vec::new();
        for provider in &self.providers {
            providers.push(menu::ProviderItem {
                label: provider.display_name.clone(),
                checked: is_provider_shown(provider, &self.config.shown_providers, &self.config.hidden_providers),
            });
        }
        let model = menu::MenuModel {
            header: self.header.clone(),
            providers,
            mode_restant: self.config.display_mode == DisplayMode::Restant,
            widget_enabled: self.config.widget_enabled,
            widget_attach: self.config.widget_attach,
            startup: api::startup_command().is_some(),
        };
        let built = match menu::build(&model) {
            Some(built) => built,
            None => return,
        };
        let command = menu::show(self.hwnd, &built);
        menu::destroy(built);
        if let Some(command) = command {
            self.on_command(command);
        }
    }

    fn on_timer_ui(&mut self) {
        self.complete_refresh();
        self.refresh_theme_if_needed();
        let now = Instant::now();
        if let Some(warm) = self.warm_retry_at {
            if now >= warm {
                self.warm_retry_at = None;
                self.start_refresh(false, false, "second-appel");
                return;
            }
        }
        if now >= self.next_refresh {
            self.start_refresh(false, false, "minuteur");
        }
    }

    fn on_timer_widget(&mut self) {
        if self.widget.hwnd.is_null() {
            return;
        }
        if !self.widget.alive() {
            if self.widget.recreate() {
                let window = create_window(CLASS_WIDGET, WS_EX_TOOLWINDOW, WS_POPUP, self);
                self.widget.hwnd = window;
                self.widget.visibility_fails = 0;
                self.widget_update_only();
            }
            return;
        }
        if !self.config.widget_enabled {
            if self.widget.shown {
                self.widget.hide_widget();
            }
            return;
        }

        let snapshot = taskbar::snapshot();
        if self.widget.attached {
            self.widget.ensure_attachment(&snapshot);
        }
        if !self.panel.visible {
            let owned = self.shown_providers();
            let blocks = build_widget_data(&owned, self.config.display_mode);
            let context = WidgetContext {
                blocks: &blocks,
                palette: self.palette,
                scale: self.scale,
                enabled: self.config.widget_enabled,
                attach: self.config.widget_attach,
                manual_x: self.config.widget_x.map(f64::from),
            };
            let widget = &mut self.widget;
            let fonts = &mut self.fonts;
            widget.update(&context, fonts, Some(snapshot));
        }
        self.widget.test_visibility(&snapshot);
        self.widget.test_never_visible();
    }

    fn quit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        // SAFETY : handles de la fenetre principale.
        unsafe {
            KillTimer(self.hwnd, TIMER_UI);
            KillTimer(self.hwnd, TIMER_WIDGET);
        }
        self.widget.detach();
        if !self.widget.hwnd.is_null() {
            // SAFETY : fenetre du widget encore vivante.
            unsafe {
                DestroyWindow(self.widget.hwnd);
            }
            self.widget.hwnd = std::ptr::null_mut();
        }
        self.panel.hide();
        if !self.panel.hwnd.is_null() {
            // SAFETY : fenetre du panneau encore vivante.
            unsafe {
                DestroyWindow(self.panel.hwnd);
            }
            self.panel.hwnd = std::ptr::null_mut();
        }
        logging::write("arret demande par le menu");
        // SAFETY : fenetre principale ; la boucle se termine sur WM_DESTROY.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }

    fn on_display_change(&mut self) {
        self.scale = api::dpi_scale();
        self.light = api::system_uses_light_theme();
        self.palette = palette(self.light);
        self.panel_palette = panel_palette(self.light);
        api::set_menu_theme(self.light);
        self.theme_check_at = Instant::now() + Duration::from_secs(60);
        self.icon_text.clear();
        self.icon_band = Band::Grey;
        self.panel.bitmap = None;
        self.widget.placement_key.clear();
        self.widget.visibility_fails = 0;
        self.widget.hold_until = Instant::now() + Duration::from_secs(2);
        logging::write(&format!(
            "affichage modifie, echelle={:.2}, theme={}",
            self.scale, self.palette.name
        ));
        self.update_all();
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CREATE {
        let create = lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
        // SAFETY : WM_CREATE fournit un CREATESTRUCTW valide.
        let app = unsafe { (*create).lpCreateParams as *mut App };
        // SAFETY : pointeur de l'application, pose une seule fois.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize) };
        if !app.is_null() {
            // SAFETY : application vivante pendant toute la duree de la fenetre.
            unsafe { (*app).hwnd = hwnd };
        }
        return 0;
    }

    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if pointer.is_null() {
        // SAFETY : procedure par defaut pour les messages non traites.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    // SAFETY : pointeur pose en WM_CREATE, application vivante.
    let app = unsafe { &mut *pointer };

    if message == app.taskbar_created && app.taskbar_created != 0 {
        logging::write("barre des taches recreee : nouvelle icone");
        if let Some(tray) = app.tray.as_mut() {
            tray.re_add();
        }
        app.widget.attached = false;
        app.widget.shell = std::ptr::null_mut();
        app.widget.placement_key.clear();
        app.widget_update_only();
        return 0;
    }

    match message {
        WM_TIMER => {
            match wparam {
                TIMER_UI => app.on_timer_ui(),
                TIMER_WIDGET => app.on_timer_widget(),
                _ => {}
            }
            0
        }
        WM_APP_TRAY => {
            let event = (lparam as u32) & 0xFFFF;
            match event {
                WM_LBUTTONUP => app.panel.show(app.scale, &mut app.fonts),
                WM_RBUTTONUP | WM_CONTEXTMENU => app.show_menu(),
                _ => {}
            }
            0
        }
        WM_APP_REFRESH_DONE => {
            app.complete_refresh();
            0
        }
        WM_COMMAND => {
            let command = wparam & 0xFFFF;
            app.on_command(command);
            0
        }
        WM_MEASUREITEM => {
            let measure = lparam as *mut windows_sys::Win32::UI::Controls::MEASUREITEMSTRUCT;
            // SAFETY : structure fournie par le systeme pendant l'appel.
            unsafe {
                if !measure.is_null() && (*measure).itemID == menu::ID_HEADER as u32 {
                    menu::measure_header(&mut *measure, &app.header);
                    return 1;
                }
            }
            0
        }
        WM_DRAWITEM => {
            let draw = lparam as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
            // SAFETY : structure fournie par le systeme pendant l'appel.
            unsafe {
                if !draw.is_null() && (*draw).itemID == menu::ID_HEADER as u32 {
                    menu::draw_header(&*draw, &app.header, app.palette.text, app.palette.background);
                    return 1;
                }
            }
            0
        }
        WM_DISPLAYCHANGE => {
            app.on_display_change();
            0
        }
        WM_SETTINGCHANGE => {
            // Seul un changement de zone de travail (barre des taches) ou de
            // resolution nous interesse : les autres notifications sont ignorees.
            if wparam == windows_sys::Win32::UI::WindowsAndMessaging::SPI_SETWORKAREA as usize {
                app.on_display_change();
            }
            0
        }
        WM_DESTROY => {
            // Nettoyage des fenetres secondaires (fin de session Windows aussi).
            app.widget.detach();
            if !app.widget.hwnd.is_null() {
                // SAFETY : fenetre du widget encore vivante.
                unsafe { DestroyWindow(app.widget.hwnd) };
                app.widget.hwnd = std::ptr::null_mut();
            }
            if !app.panel.hwnd.is_null() {
                // SAFETY : fenetre du panneau encore vivante.
                unsafe { DestroyWindow(app.panel.hwnd) };
                app.panel.hwnd = std::ptr::null_mut();
            }
            // SAFETY : fin de la boucle de messages.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CREATE {
        let create = lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
        // SAFETY : WM_CREATE fournit un CREATESTRUCTW valide.
        let app = unsafe { (*create).lpCreateParams as *mut App };
        // SAFETY : pointeur de l'application, pose une seule fois.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize) };
        return 0;
    }
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    // SAFETY : application vivante pendant toute la duree de la fenetre.
    let app = unsafe { &mut *pointer };
    match message {
        WM_PAINT => {
            app.panel.paint();
            0
        }
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            let state = (wparam & 0xFFFF) as u32;
            if state == WA_INACTIVE && app.panel.visible {
                let recent = app
                    .panel
                    .shown_at
                    .map(|instant| instant.elapsed().as_millis() < 250)
                    .unwrap_or(false);
                if !recent {
                    app.panel.hide();
                }
            }
            0
        }
        WM_KILLFOCUS => {
            // Meme garde que WM_ACTIVATE : le clic sur l'icone retire le focus
            // juste apres l'ouverture, sans que le panneau doive se fermer.
            let recent = app
                .panel
                .shown_at
                .map(|instant| instant.elapsed().as_millis() < 250)
                .unwrap_or(false);
            if app.panel.visible && !recent {
                app.panel.hide();
            }
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as usize {
                app.panel.hide();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
            app.panel.scroll(delta, app.scale);
            0
        }
        WM_LBUTTONDOWN => {
            // Un clic dans le panneau lui rend le focus.
            // SAFETY : handle de la fenetre du panneau.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe extern "system" fn widget_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CREATE {
        let create = lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
        // SAFETY : WM_CREATE fournit un CREATESTRUCTW valide.
        let app = unsafe { (*create).lpCreateParams as *mut App };
        // SAFETY : pointeur de l'application, pose une seule fois.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize) };
        return 0;
    }
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    // SAFETY : application vivante pendant toute la duree de la fenetre.
    let app = unsafe { &mut *pointer };
    match message {
        WM_PAINT => {
            if let Some(bitmap) = &app.widget.bitmap {
                gdi::paint_bitmap(hwnd, bitmap, 0);
            } else {
                let mut paint = windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT {
                    hdc: std::ptr::null_mut(),
                    fErase: 0,
                    rcPaint: windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 },
                    fRestore: 0,
                    fIncUpdate: 0,
                    rgbReserved: [0; 32],
                };
                // SAFETY : peinture vide, la fenetre reste valide.
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut paint);
                    windows_sys::Win32::Graphics::Gdi::EndPaint(hwnd, &paint);
                }
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            app.widget.begin_drag();
            0
        }
        WM_MOUSEMOVE => {
            if app.widget.dragging {
                let scale = app.scale;
                if app.widget.drag_move(scale).is_some() {
                    // SAFETY : handle du widget.
                    unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
            }
            0
        }
        WM_LBUTTONUP => {
            match app.widget.end_drag() {
                Some(x) => {
                    app.config.widget_x = Some(x);
                    app.save_config();
                }
                None => app.panel.show(app.scale, &mut app.fonts),
            }
            0
        }
        WM_RBUTTONUP => {
            app.show_menu();
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Point d'entree du binaire Windows.
pub fn run() {
    // Diagnostic : toute panique est ecrite au journal (thread reseau : rattrapee et
    // transformee en erreur affichee ; thread UI : arret de l'outil).
    std::panic::set_hook(Box::new(|info| {
        logging::write(&format!("INCIDENT INTERNE : {info}"));
    }));
    logging::write(&format!("lancement de l'exe, version={}", api::APP_VERSION));

    // Le repertoire courant quitte le dossier extrait du ZIP : seuls les
    // fichiers de donnees de %APPDATA% sont ensuite ouverts par chemin relatif.
    if api::ensure_working_directory() {
        logging::write("repertoire courant : dossier de donnees HermesQuotaTray");
    } else {
        logging::write("dossier de donnees inaccessible : repertoire courant inchange");
    }

    // Conscience DPI avant toute creation de fenetre (le manifeste le fait deja).
    // SAFETY : contexte documente, echec sans consequence.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as _) };

    let mutex = match api::acquire_single_instance() {
        Some(handle) => handle,
        None => {
            logging::write("une autre instance tourne deja (mutex Local\\HermesQuotaTray) : arret");
            api::message_box(
                "Hermes Quota Tray tourne déjà (peut-être l'ancienne version PowerShell).\n\n\
                 Quittez l'autre instance (clic droit sur son icône près de l'horloge, Quitter), \
                 puis relancez HermesQuotaTray.exe.",
                api::APP_TITLE,
            );
            return;
        }
    };

    // Installation propre : copie dans %LOCALAPPDATA%\Programs\HermesQuotaTray
    // puis relance depuis cet emplacement, pour ne plus verrouiller le dossier
    // extrait du ZIP. Le mutex est libere juste avant CreateProcessW ; la copie
    // lancee est deja a l'emplacement d'installation et ne se recopie donc pas.
    if api::install_required() {
        match api::prepare_install() {
            Ok(target) => {
                api::release_single_instance(mutex);
                match api::launch_installed() {
                    Ok(()) => return,
                    Err(error) => {
                        logging::write(&format!("relance depuis {} impossible : {error}", target.display()));
                        api::message_box(
                            "L'installation a été copiée mais sa relance a échoué.\n\n\
                             Lancez HermesQuotaTray.exe depuis %LOCALAPPDATA%\\Programs\\HermesQuotaTray.",
                            api::APP_TITLE,
                        );
                        return;
                    }
                }
            }
            Err(error) => {
                logging::write(&format!(
                    "installation impossible ({error}) : poursuite depuis {}",
                    api::exe_path()
                ));
            }
        }
    }

    let gdi = match GdiPlus::start() {
        Some(gdi) => gdi,
        None => {
            logging::write("GDI+ indisponible : arret");
            api::message_box("GDI+ indisponible : l'outil ne peut pas demarrer.", api::APP_TITLE);
            return;
        }
    };
    let fonts = match Fonts::new() {
        Some(fonts) => fonts,
        None => {
            logging::write("police Segoe UI indisponible : arret");
            api::message_box("Police Segoe UI indisponible.", api::APP_TITLE);
            return;
        }
    };

    register_class(CLASS_MAIN, Some(main_proc));
    register_class(CLASS_PANEL, Some(panel_proc));
    register_class(CLASS_WIDGET, Some(widget_proc));

    let hwnd = create_window(CLASS_MAIN, 0, WS_OVERLAPPED, std::ptr::null_mut());
    if hwnd.is_null() {
        api::message_box("Creation de la fenetre principale impossible.", api::APP_TITLE);
        return;
    }

    let mut app = Box::new(App::new(hwnd, gdi, fonts));
    // SAFETY : pointeur stable (Box), pose dans la fenetre principale.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *app as *mut App as isize) };

    // Fenetres secondaires : panneau en couches puis widget, creees cachees.
    let panel = create_window(CLASS_PANEL, WS_EX_TOOLWINDOW | WS_EX_LAYERED, WS_POPUP, &mut *app);
    let widget = create_window(CLASS_WIDGET, WS_EX_TOOLWINDOW, WS_POPUP, &mut *app);
    app.panel.hwnd = panel;
    app.widget.hwnd = widget;
    // SAFETY : fenetres creees cachees, jamais activees.
    unsafe {
        ShowWindow(panel, SW_HIDE);
        ShowWindow(widget, SW_HIDE);
    }

    // Icone initiale puis icone de notification.
    let initial = render_tray_icon("?", Band::Grey, scaled_pixel(16.0, app.scale), &mut app.fonts);
    let icon = initial.as_ref().and_then(|bitmap| bitmap.to_hicon());
    if let Some(icon) = icon {
        app.tray = Some(tray::Tray::new(hwnd, WM_APP_TRAY, icon, api::APP_TITLE));
        app.icon_text = "?".to_string();
        app.icon_band = Band::Grey;
    } else {
        logging::write("icone initiale impossible a dessiner : pas d'icone de notification");
    }

    // Premier lancement, ou configuration sans adresse de serveur valable.
    let first_run = !app.config_path.exists() || app.config.base_url.is_empty();
    if first_run {
        app.save_config();
    }
    // Migration : l'ancien raccourci du dossier Demarrage est retire.
    if api::remove_legacy_startup_shortcut() {
        logging::write("ancien raccourci de demarrage supprime");
    }
    if api::normalize_startup() {
        logging::write("valeur de demarrage automatique mise a jour");
    }

    let widget_line = if !app.config.widget_enabled {
        ", widget : desactive".to_string()
    } else if !app.config.widget_attach {
        ", widget : au dessus de la barre".to_string()
    } else {
        String::new()
    };
    logging::startup_line(
        &app.config.base_url,
        app.config.refresh_minutes,
        app.scale,
        app.palette.name,
        &widget_line,
    );

    app.update_all();
    app.start_refresh(true, false, "demarrage");

    // Premier lancement sans configuration : on demande l'adresse du serveur.
    if first_run {
        app.open_settings();
        app.start_refresh(true, false, "configuration");
    }

    // SAFETY : fenetre principale valide, minuteries du thread UI.
    unsafe {
        SetTimer(hwnd, TIMER_UI, 1000, None);
        SetTimer(hwnd, TIMER_WIDGET, 2000, None);
    }

    let mut message = MSG {
        hwnd: std::ptr::null_mut(),
        message: 0,
        wParam: 0,
        lParam: 0,
        time: 0,
        pt: POINT { x: 0, y: 0 },
    };
    loop {
        // SAFETY : boucle de messages standard, sans filtre.
        let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        // SAFETY : messages traduits puis distribues aux procedures.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    // SAFETY : plus aucune fenetre vivante ; les ressources sont liberees ici.
    drop(unsafe { Box::from_raw(&mut *app as *mut App) });
}

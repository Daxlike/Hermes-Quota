//! Menu du clic droit : entete en gras non cliquable (owner-draw), commandes,
//! sous-menu des fournisseurs affiches et choix Restant/Consomme.

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, SelectObject, SetBkMode, SetTextColor,
    DT_LEFT, DT_SINGLELINE, DT_VCENTER, HFONT,
};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, DrawMenuBar, GetCursorPos, SetForegroundWindow,
    TrackPopupMenuEx, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use hermes_quota_tray::core::theme::Rgb;

use crate::win::api::wide;

/// Entete owner-draw : identifiant propre pour WM_MEASUREITEM/WM_DRAWITEM.
pub const ID_HEADER: usize = 10;
pub const ID_REFRESH: usize = 100;
pub const ID_OPEN: usize = 101;
pub const ID_SERVER: usize = 102;
pub const ID_LOGIN: usize = 103;
pub const ID_MODE_RESTANT: usize = 110;
pub const ID_MODE_CONSOMME: usize = 111;
pub const ID_WIDGET: usize = 120;
pub const ID_WIDGET_ATTACH: usize = 121;
pub const ID_WIDGET_RESET: usize = 122;
pub const ID_STARTUP: usize = 130;
pub const ID_QUIT: usize = 140;
/// Premier identifiant des entrees du sous-menu des fournisseurs.
pub const ID_PROVIDER_BASE: usize = 200;

/// Une entree du sous-menu « Fournisseurs affiches ».
pub struct ProviderItem {
    pub label: String,
    pub checked: bool,
}

/// Modele du menu : tout ce qui depend de l'etat courant.
pub struct MenuModel {
    pub header: String,
    pub providers: Vec<ProviderItem>,
    pub mode_restant: bool,
    pub widget_enabled: bool,
    pub widget_attach: bool,
    pub startup: bool,
}

pub struct Menu {
    /// Menu principal ; les sous-menus sont detruits avec lui.
    pub handle: windows_sys::Win32::UI::WindowsAndMessaging::HMENU,
}

fn append(menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU, flags: u32, id: usize, text: &str) {
    let text = wide(text);
    // SAFETY : menu valide, chaine terminee par zero valable pendant l'appel.
    unsafe { AppendMenuW(menu, flags, id, text.as_ptr()) };
}

/// Construit le menu complet. L'appelant le detruit avec `destroy`.
pub fn build(model: &MenuModel) -> Option<Menu> {
    // SAFETY : creation d'un menu popup vide.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    // SAFETY : menu valide.
    let sub_providers = unsafe { CreatePopupMenu() };
    let sub_mode = unsafe { CreatePopupMenu() };
    if sub_providers.is_null() || sub_mode.is_null() {
        unsafe {
            DestroyMenu(menu);
        }
        return None;
    }

    // Entete : element natif (garde le style Windows 11), en gras via SetMenuDefaultItem,
    // sans action quand on clique dessus.
    append(menu, MF_STRING, ID_HEADER, &model.header);
    // SAFETY : menu valide, identifiant present.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetMenuDefaultItem(menu, ID_HEADER as u32, 0) };
    append(menu, MF_SEPARATOR, 0, "");
    append(menu, MF_STRING, ID_REFRESH, "Actualiser");
    append(menu, MF_STRING, ID_OPEN, "Ouvrir Hermes");
    append(menu, MF_STRING, ID_SERVER, "Serveur Hermes…");
    append(menu, MF_STRING, ID_LOGIN, "Se reconnecter");
    append(menu, MF_POPUP, sub_providers as usize, "Fournisseurs affichés");
    for (index, provider) in model.providers.iter().enumerate() {
        let flags = MF_STRING | if provider.checked { MF_CHECKED } else { 0 };
        append(sub_providers, flags, ID_PROVIDER_BASE + index, &provider.label);
    }
    if model.providers.is_empty() {
        append(sub_providers, MF_STRING | MF_DISABLED | MF_GRAYED, 0, "Aucun fournisseur connu");
    }

    append(menu, MF_POPUP, sub_mode as usize, "Afficher");
    let restant_flags = MF_STRING | if model.mode_restant { MF_CHECKED } else { 0 };
    let consomme_flags = MF_STRING | if model.mode_restant { 0 } else { MF_CHECKED };
    append(sub_mode, restant_flags, ID_MODE_RESTANT, "Restant");
    append(sub_mode, consomme_flags, ID_MODE_CONSOMME, "Consommé");

    append(menu, MF_SEPARATOR, 0, "");
    let widget_flags = MF_STRING | if model.widget_enabled { MF_CHECKED } else { 0 };
    let attach_flags = MF_STRING | if model.widget_attach { MF_CHECKED } else { 0 };
    append(menu, widget_flags, ID_WIDGET, "Afficher le widget dans la barre des tâches");
    append(menu, attach_flags, ID_WIDGET_ATTACH, "Rattacher le widget à la barre");
    append(menu, MF_STRING, ID_WIDGET_RESET, "Réinitialiser la position du widget");
    append(menu, MF_SEPARATOR, 0, "");
    let startup_flags = MF_STRING | if model.startup { MF_CHECKED } else { 0 };
    append(menu, startup_flags, ID_STARTUP, "Lancer au démarrage de Windows");
    append(menu, MF_SEPARATOR, 0, "");
    append(menu, MF_STRING, ID_QUIT, "Quitter");

    Some(Menu { handle: menu })
}

pub fn destroy(menu: Menu) {
    // SAFETY : menu cree par `build`, detruit une seule fois (les sous-menus
    // sont detruits avec leur parent).
    unsafe {
        DestroyMenu(menu.handle);
    }
}

/// Affiche le menu au curseur et renvoie la commande choisie.
pub fn show(hwnd: HWND, menu: &Menu) -> Option<usize> {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY : structure de sortie valide.
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        // Le menu doit pouvoir prendre le focus : sans cela il reste ouvert.
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenuEx(
            menu.handle,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            hwnd,
            std::ptr::null(),
        );
        // Message classique apres un menu de zone de notification.
        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_NULL, 0, 0);
        DrawMenuBar(hwnd);
        if command == 0 {
            None
        } else {
            Some(command as usize)
        }
    }
}

/// Mesure de l'entete owner-draw : hauteur d'une ligne de menu, largeur du texte.
pub fn measure_header(measure: &mut MEASUREITEMSTRUCT, header: &str) {
    // Largeur approchee : 7 px par caractere a 12 px de haut, plus les marges.
    measure.itemWidth = (header.chars().count() as u32) * 7 + 48;
    measure.itemHeight = 26;
}

fn header_font() -> HFONT {
    let face = wide("Segoe UI");
    // SAFETY : hauteur negative = hauteur de caractere, gras, chaine valide.
    unsafe {
        CreateFontW(
            -12,
            0,
            0,
            0,
            700, // FW_BOLD
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            face.as_ptr(),
        )
    }
}

/// Dessine l'entete en gras avec les couleurs du theme courant : le menu de
/// Windows 11 suit le mode sombre, `GetSysColor` ne le reflete pas toujours.
pub fn draw_header(draw: &DRAWITEMSTRUCT, header: &str, text: Rgb, background: Rgb) {
    let font = header_font();
    let text_wide = wide(header);
    let color_ref = |value: Rgb| value.r as u32 | ((value.g as u32) << 8) | ((value.b as u32) << 16);
    // SAFETY : HDC fourni par le systeme, police, pinceau et chaine valides.
    unsafe {
        // Fond de la ligne : pour un element owner-draw, tout est a notre charge.
        let brush = CreateSolidBrush(color_ref(background));
        if !brush.is_null() {
            FillRect(draw.hDC, &draw.rcItem, brush);
            DeleteObject(brush as _);
        }
        let previous = if font.is_null() { std::ptr::null_mut() } else { SelectObject(draw.hDC, font as _) };
        SetBkMode(draw.hDC, 1); // TRANSPARENT
        SetTextColor(draw.hDC, color_ref(text));
        let mut rect = draw.rcItem;
        DrawTextW(
            draw.hDC,
            text_wide.as_ptr(),
            -1,
            &mut rect,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if !font.is_null() {
            SelectObject(draw.hDC, previous);
            DeleteObject(font as _);
        }
    }
}

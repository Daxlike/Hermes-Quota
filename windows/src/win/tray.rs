//! Icone de la zone de notification : ajout, mise a jour, retrait, infobulle.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

pub const TRAY_ID: u32 = 1;

pub struct Tray {
    data: NOTIFYICONDATAW,
    icon: HICON,
    tooltip: String,
    added: bool,
}

/// Remplit `szTip` (127 caracteres + fin de chaine, champ `szTip` de 128 u16).
fn set_tip(data: &mut NOTIFYICONDATAW, text: &str) {
    data.szTip = [0; 128];
    let units: Vec<u16> = text.encode_utf16().take(127).collect();
    for (index, unit) in units.iter().enumerate() {
        data.szTip[index] = *unit;
    }
}

impl Tray {
    pub fn new(hwnd: HWND, callback_message: u32, icon: HICON, tooltip: &str) -> Tray {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = callback_message;
        data.hIcon = icon;
        set_tip(&mut data, tooltip);

        let mut tray = Tray { data, icon, tooltip: tooltip.to_string(), added: false };
        tray.add();
        tray
    }

    pub fn add(&mut self) {
        // SAFETY : structure NOTIFYICONDATAW complete, handle de fenetre valide.
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data) };
        self.added = ok != 0;
        if self.added {
            crate::win::logging::write("icone de notification ajoutee");
        } else {
            crate::win::logging::write("ajout de l'icone de notification refuse par Windows");
        }
    }

    /// Re-ajout apres `TaskbarCreated` (redemarrage de l'Explorateur).
    pub fn re_add(&mut self) {
        self.added = false;
        self.add();
    }

    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        // SAFETY : structure valide ; l'icone n'est plus affichee.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data) };
        self.added = false;
    }

    pub fn set_icon(&mut self, icon: HICON) {
        if icon == self.icon {
            return;
        }
        self.data.hIcon = icon;
        self.data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        // SAFETY : structure valide ; l'ancienne icone est detruite apres l'echange.
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
        self.icon = icon;
    }

    pub fn set_tooltip(&mut self, text: &str) {
        if text == self.tooltip {
            return;
        }
        self.tooltip = text.to_string();
        set_tip(&mut self.data, text);
        self.data.uFlags = NIF_TIP;
        // SAFETY : structure valide.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.data) };
        self.data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        if !self.icon.is_null() {
            self.data.hIcon = self.icon;
        }
    }

    /// Infobulle systeme (notification) : titre + texte, 6 secondes.
    pub fn balloon(&mut self, title: &str, text: &str) {
        self.data.uFlags = NIF_INFO;
        self.data.szInfo = [0; 256];
        self.data.szInfoTitle = [0; 64];
        for (index, unit) in text.encode_utf16().take(255).enumerate() {
            self.data.szInfo[index] = unit;
        }
        for (index, unit) in title.encode_utf16().take(63).enumerate() {
            self.data.szInfoTitle[index] = unit;
        }
        self.data.dwInfoFlags = NIIF_INFO;
        // SAFETY : structure valide ; la variante uTimeout existe dans l'union.
        unsafe {
            self.data.Anonymous.uTimeout = 6000;
            Shell_NotifyIconW(NIM_MODIFY, &self.data);
        }
        self.data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        if !self.icon.is_null() {
            // SAFETY : icone creee par GDI+ pour cette icone de notification.
            unsafe { DestroyIcon(self.icon) };
            self.icon = std::ptr::null_mut();
        }
    }
}

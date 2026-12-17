//! Dialogue « Serveur Hermes… » : champ texte + OK/Annuler, validation https
//! et message d'erreur clair. Le modele vient de la ressource IDD_SERVER.

use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DialogBoxParamW, EndDialog, GetDlgItemTextW, MessageBoxW, SendDlgItemMessageW, SetDlgItemTextW,
    IDCANCEL, IDOK, MB_ICONWARNING, MB_OK, WM_COMMAND, WM_INITDIALOG,
};

use hermes_quota_tray::core::auth::validate_base_url;

use crate::win::api::{self, wide};

pub const IDD_SERVER: usize = 101;
pub const IDC_SERVER_URL: i32 = 1002;
pub const IDC_SERVER_LABEL: i32 = 1001;

/// Etat du dialogue en cours (un seul dialogue a la fois, thread UI).
static DIALOG_STATE: AtomicUsize = AtomicUsize::new(0);

/// Adresse validee par l'utilisateur.
pub struct DialogResult {
    pub url: String,
}

/// Ouvre le dialogue en mode modal. La boucle est locale mais traite les
/// messages en continu : rien n'est bloque, les minuteries continuent.
pub fn show(owner: HWND, current: &str) -> Option<DialogResult> {
    let mut state = DialogResult { url: current.to_string() };
    DIALOG_STATE.store(&mut state as *mut DialogResult as usize, Ordering::SeqCst);
    // SAFETY : handle de module valide ; modele de dialogue present dans les
    // ressources ; l'etat est un pointeur local valide pendant tout l'appel.
    let code = unsafe {
        DialogBoxParamW(
            instance_handle(),
            IDD_SERVER as *const u16,
            owner,
            Some(dialog_proc),
            0,
        )
    };
    DIALOG_STATE.store(0, Ordering::SeqCst);
    if code == 1 {
        Some(state)
    } else {
        None
    }
}

fn instance_handle() -> windows_sys::Win32::Foundation::HINSTANCE {
    // SAFETY : handle du module courant (parametre nul = exe principal).
    unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) }
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, message: u32, wparam: WPARAM, _lparam: LPARAM) -> isize {
    match message {
        WM_INITDIALOG => {
            let address = DIALOG_STATE.load(Ordering::SeqCst) as *const DialogResult;
            let current = if address.is_null() { String::new() } else { unsafe { (*address).url.clone() } };
            let label = wide("Adresse du serveur Hermes (https obligatoire) :");
            let url = wide(&current);
            // SAFETY : controles du modele charges, chaines valides.
            unsafe {
                SetDlgItemTextW(hwnd, IDC_SERVER_LABEL, label.as_ptr());
                SetDlgItemTextW(hwnd, IDC_SERVER_URL, url.as_ptr());
                SendDlgItemMessageW(hwnd, IDC_SERVER_URL, 0x00B1, 0, -1); // EM_SETSEL : tout selectionner
            }
            1
        }
        WM_COMMAND => {
            let command = (wparam & 0xFFFF) as i32;
            if command == IDOK {
                let mut buffer = [0u16; 512];
                // SAFETY : tampon de taille annoncee, controle existant.
                let length =
                    unsafe { GetDlgItemTextW(hwnd, IDC_SERVER_URL, buffer.as_mut_ptr(), buffer.len() as i32) };
                let text = String::from_utf16_lossy(&buffer[..length as usize]);
                match validate_base_url(&text) {
                    Some(url) => {
                        let address = DIALOG_STATE.load(Ordering::SeqCst) as *mut DialogResult;
                        // SAFETY : pointeur pose par `show`, encore valide ici.
                        unsafe {
                            if !address.is_null() {
                                (*address).url = url;
                            }
                            EndDialog(hwnd, 1);
                        }
                        1
                    }
                    None => {
                        let text = wide(
                            "Adresse invalide : elle doit commencer par https:// et ne contenir ni espace ni paramètre.",
                        );
                        let title = wide(api::APP_TITLE);
                        // SAFETY : chaines valides, dialogue parent valide.
                        unsafe {
                            MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
                        }
                        1
                    }
                }
            } else if command == IDCANCEL {
                // SAFETY : fin du dialogue, code 0 = annulation.
                unsafe { EndDialog(hwnd, 0) };
                1
            } else {
                0
            }
        }
        _ => 0,
    }
}

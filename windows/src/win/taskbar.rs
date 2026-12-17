//! Instantane de la barre des taches : Shell_TrayWnd, son rectangle et la vraie
//! zone de notification (TrayNotifyWnd union des enfants d'horloge).

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetClassNameW, GetWindowRect, IsWindow, IsWindowVisible,
};

use hermes_quota_tray::core::geometry::{rect_union, Rect};

use crate::win::api::{rect_from_win32, wide};

#[derive(Debug, Clone, Copy)]
pub struct TaskbarSnapshot {
    pub shell: HWND,
    pub bar_rect: Option<Rect>,
    pub notify_rect: Option<Rect>,
    pub notify_handle: HWND,
}

impl TaskbarSnapshot {
    pub fn empty() -> TaskbarSnapshot {
        TaskbarSnapshot {
            shell: std::ptr::null_mut(),
            bar_rect: None,
            notify_rect: None,
            notify_handle: std::ptr::null_mut(),
        }
    }
}

/// Rectangle ecran d'une fenetre, ou `None` si le handle est invalide ou vide.
pub fn window_rect(hwnd: HWND) -> Option<Rect> {
    if hwnd.is_null() {
        return None;
    }
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY : structure de sortie valide.
    let ok = unsafe { GetWindowRect(hwnd, &mut rect) };
    if ok == 0 {
        return None;
    }
    let rect = rect_from_win32(rect);
    if rect.is_empty() {
        return None;
    }
    Some(rect)
}

pub fn class_name(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return "aucune".to_string();
    }
    let mut buffer = [0u16; 256];
    // SAFETY : tampon de taille annoncee.
    let length = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 0 {
        return "inconnue".to_string();
    }
    String::from_utf16_lossy(&buffer[..length as usize])
}

/// Etat de la barre des taches a cet instant.
pub fn snapshot() -> TaskbarSnapshot {
    let class = wide("Shell_TrayWnd");
    // SAFETY : nom de classe valide ; aucun nom de fenetre recherche.
    let shell = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if shell.is_null() {
        return TaskbarSnapshot::empty();
    }
    // SAFETY : handle teste avant usage.
    if unsafe { IsWindow(shell) } == 0 {
        return TaskbarSnapshot::empty();
    }
    let bar = match window_rect(shell) {
        Some(rect) => rect,
        None => return TaskbarSnapshot::empty(),
    };

    let mut result = TaskbarSnapshot {
        shell,
        bar_rect: Some(bar),
        notify_rect: None,
        notify_handle: std::ptr::null_mut(),
    };

    let notify_class = wide("TrayNotifyWnd");
    // SAFETY : handle parent valide, nom de classe valide.
    let notify = unsafe { FindWindowExW(shell, std::ptr::null_mut(), notify_class.as_ptr(), std::ptr::null()) };
    if notify.is_null() {
        return result;
    }
    let notify_rect = match window_rect(notify) {
        Some(rect) => rect,
        None => return result,
    };
    result.notify_handle = notify;

    let mut rects: Vec<Option<Rect>> = vec![Some(notify_rect)];
    // Horloge et bouton Afficher le bureau : enfants directs de la barre. Seuls
    // ceux qui intersectent la barre comptent (autre ecran, fenetre fantome).
    for class in ["ClockButton", "TrayClockWClass", "TrayShowDesktopButtonWClass"] {
        let class = wide(class);
        let mut child: HWND = std::ptr::null_mut();
        loop {
            // SAFETY : handle parent valide ; iteration sur les freres.
            child = unsafe { FindWindowExW(shell, child, class.as_ptr(), std::ptr::null()) };
            if child.is_null() {
                break;
            }
            rects.push(window_rect(child));
        }
    }
    result.notify_rect = rect_union(&rects, Some(bar));
    result
}

/// Rectangle de la fenetre en coordonnees ecran, ou `None`.
pub fn is_alive(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // SAFETY : handle teste, aucune precondition.
    unsafe { IsWindow(hwnd) != 0 }
}

pub fn is_visible(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // SAFETY : handle teste.
    unsafe { IsWindowVisible(hwnd) != 0 }
}

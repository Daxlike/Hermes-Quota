//! Widget pose sur la barre des taches : etat, rattachement a `Shell_TrayWnd`,
//! detection du repere de coordonnees, verification de visibilite et glisser.
//! Reprend les regles de la version 1.3.0 (inspirees de TaskbarQuota, MIT).

use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, MapWindowPoints};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetParent, GetWindowLongPtrW, SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WindowFromPoint,
};

use hermes_quota_tray::core::geometry::{
    rect_center, resolve_attach_coordinate_mode, scaled_pixel, taskbar_hidden, visibility_failure_state,
    widget_placement, AttachMode, PlacementParams, Rect,
};
use hermes_quota_tray::core::layout::WidgetMetrics;
use hermes_quota_tray::core::model::WidgetBlock;
use hermes_quota_tray::core::theme::Palette;

use crate::win::gdi::{render_widget, Bitmap, Fonts};
use crate::win::logging;
use crate::win::taskbar::{class_name, is_alive, is_visible, snapshot, window_rect, TaskbarSnapshot};

const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;
const WS_POPUP: isize = 0x8000_0000u32 as isize;
const WS_CHILD: isize = 0x4000_0000;
const WS_EX_LAYERED: isize = 0x0008_0000;
const LWA_ALPHA: u32 = 0x0000_0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SW_SHOWNA: i32 = 8;
const SW_HIDE: i32 = 0;
const GA_ROOT: u32 = 2;
const HWND_TOPMOST: HWND = -1isize as HWND;
const HWND_TOP: HWND = std::ptr::null_mut();

/// Geometrie visee du widget, en pixels ecran.
#[derive(Debug, Clone, Copy)]
pub struct WidgetGeometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub anchored: bool,
    pub used_fallback: bool,
}

/// Contexte de mise a jour : ce que l'application fournit au widget.
pub struct WidgetContext<'a> {
    pub blocks: &'a [WidgetBlock],
    pub palette: Palette,
    pub scale: f64,
    pub enabled: bool,
    pub attach: bool,
    pub manual_x: Option<f64>,
}

pub struct Widget {
    pub hwnd: HWND,
    pub bitmap: Option<Bitmap>,
    pub data_key: String,
    pub shown: bool,
    pub attached: bool,
    pub shell: HWND,
    pub attach_mode: Option<AttachMode>,
    pub placement_key: String,
    pub want_rect: Option<Rect>,
    pub last_bar_rect: Option<Rect>,
    pub attach_disabled: bool,
    pub visibility_fails: i32,
    pub hold_until: Instant,
    pub visible_confirmed: bool,
    pub first_shown_at: Option<Instant>,
    pub never_visible_logged: bool,
    pub overlay_warned: bool,
    pub mode_log: String,
    pub found_class: String,
    pub recreate_count: i32,
    pub dragging: bool,
    pub drag_moved: bool,
    pub drag_start_x: i32,
    pub drag_origin_x: i32,
    pub drag_rect: Option<Rect>,
    pub drag_bar: Option<TaskbarSnapshot>,
    pub last_size: (i32, i32),
}

fn get_style(hwnd: HWND) -> isize {
    // SAFETY : handle valide, index de style standard.
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) }
}

fn set_style(hwnd: HWND, value: isize) {
    // SAFETY : handle valide.
    unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, value) };
}

fn get_ex_style(hwnd: HWND) -> isize {
    // SAFETY : handle valide.
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

fn set_ex_style(hwnd: HWND, value: isize) {
    // SAFETY : handle valide.
    unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, value) };
}

/// Style popup conserve (jamais WS_CHILD) : sur Windows 11 la barre contient une
/// surface XAML/DComp qui recouvre ses enfants ; une fenetre popup layered
/// reparentee reste au dessus de ses freres.
pub fn make_popup(hwnd: HWND) -> bool {
    let style = (get_style(hwnd) | WS_POPUP) & !WS_CHILD;
    set_style(hwnd, style);
    get_style(hwnd) & WS_POPUP != 0
}

/// WS_EX_LAYERED avec alpha 255 : opaque, ClearType reste net.
pub fn make_layered(hwnd: HWND) -> bool {
    set_ex_style(hwnd, get_ex_style(hwnd) | WS_EX_LAYERED);
    // SAFETY : handle valide ; alpha opaque.
    let applied = unsafe { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) };
    applied != 0 && get_ex_style(hwnd) & WS_EX_LAYERED != 0
}

pub fn remove_layered(hwnd: HWND) -> bool {
    set_ex_style(hwnd, get_ex_style(hwnd) & !WS_EX_LAYERED);
    get_ex_style(hwnd) & WS_EX_LAYERED == 0
}

fn set_pos(hwnd: HWND, insert_after: HWND, x: i32, y: i32, width: i32, height: i32, flags: u32) -> bool {
    // SAFETY : handle valide, coordonnees entieres.
    unsafe { SetWindowPos(hwnd, insert_after, x, y, width, height, flags) != 0 }
}

impl Widget {
    pub fn new(hwnd: HWND) -> Widget {
        Widget {
            hwnd,
            bitmap: None,
            data_key: String::new(),
            shown: false,
            attached: false,
            shell: std::ptr::null_mut(),
            attach_mode: None,
            placement_key: String::new(),
            want_rect: None,
            last_bar_rect: None,
            attach_disabled: false,
            visibility_fails: 0,
            hold_until: Instant::now(),
            visible_confirmed: false,
            first_shown_at: None,
            never_visible_logged: false,
            overlay_warned: false,
            mode_log: String::new(),
            found_class: "aucune".to_string(),
            recreate_count: 0,
            dragging: false,
            drag_moved: false,
            drag_start_x: 0,
            drag_origin_x: 0,
            drag_rect: None,
            drag_bar: None,
            last_size: (0, 0),
        }
    }

    pub fn alive(&self) -> bool {
        is_alive(self.hwnd)
    }

    /// Rectangle reel de la fenetre, en coordonnees ecran.
    pub fn screen_rect(&self) -> Option<Rect> {
        window_rect(self.hwnd)
    }

    fn write_mode(&mut self, mode: &str) {
        let line = match mode {
            "rattache-ecran" => "widget : rattache (coordonnees ecran)",
            "rattache-client" => "widget : rattache (coordonnees client)",
            _ => "widget : au dessus de la barre",
        };
        if line == self.mode_log {
            return;
        }
        self.mode_log = line.to_string();
        logging::write(line);
    }

    /// Repli : detache la fenetre, retire WS_EX_LAYERED, repasse en overlay
    /// TopMost reaffirme toutes les 2 s. Apres un echec automatique, plus aucune
    /// tentative de rattachement pendant cette execution.
    pub fn overlay_mode(&mut self, reason: &str, detail: &str) {
        let hwnd = self.hwnd;
        if !hwnd.is_null() {
            // SAFETY : handles valides ; operations ignorees en cas d'echec.
            unsafe {
                SetParent(hwnd, std::ptr::null_mut());
            }
            make_popup(hwnd);
            remove_layered(hwnd);
            set_pos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.attached = false;
        self.shell = std::ptr::null_mut();
        self.attach_mode = None;
        self.placement_key.clear();
        self.visibility_fails = 0;
        self.hold_until = Instant::now() + std::time::Duration::from_millis(900);
        if reason != "config" {
            self.attach_disabled = true;
        }
        match reason {
            "impossible" => logging::write("rattachement a la barre impossible : repli au dessus de la barre"),
            "invisible" => logging::write(&format!(
                "rattachement invisible (fenetre au point : {detail}) : repli au dessus de la barre"
            )),
            "coordonnees" => logging::write("coordonnees du widget non reconnues : repli au dessus de la barre"),
            _ => {}
        }
        self.write_mode("au-dessus");
        if let Some(want) = self.want_rect {
            self.set_bounds(want.left as i32, want.top as i32, want.width() as i32, want.height() as i32);
        }
    }

    /// Rattache la fenetre a Shell_TrayWnd : popup conserve, layered opaque,
    /// SetParent, verification par GetParent (3 essais).
    pub fn attach_to_taskbar(&mut self, shell: HWND) -> bool {
        let hwnd = self.hwnd;
        if hwnd.is_null() || shell.is_null() {
            return false;
        }
        for _attempt in 1..=3 {
            make_popup(hwnd);
            make_layered(hwnd);
            // SAFETY : handles valides.
            unsafe { SetParent(hwnd, shell) };
            // SAFETY : lecture du parent effectif.
            let parent = unsafe { GetParent(hwnd) };
            if parent == shell {
                self.attached = true;
                self.shell = shell;
                self.attach_mode = None;
                self.placement_key.clear();
                self.visibility_fails = 0;
                self.hold_until = Instant::now() + std::time::Duration::from_millis(900);
                // Nouveau parent : repaint complet du contenu.
                // SAFETY : handle valide.
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return true;
            }
        }
        self.overlay_mode("impossible", "aucune");
        false
    }

    /// Sort la fenetre de la barre avant de la cacher ou de la detruire.
    pub fn detach(&mut self) {
        let hwnd = self.hwnd;
        if !hwnd.is_null() {
            // SAFETY : handles valides.
            let parent = unsafe { GetParent(hwnd) };
            if !parent.is_null() {
                unsafe { SetParent(hwnd, std::ptr::null_mut()) };
            }
            if self.attached || !parent.is_null() {
                make_popup(hwnd);
                remove_layered(hwnd);
            }
        }
        self.attached = false;
        self.shell = std::ptr::null_mut();
        self.attach_mode = None;
        self.placement_key.clear();
        self.visibility_fails = 0;
    }

    /// Surveillance a chaque tick : Explorateur redemarre, barre recreee.
    pub fn ensure_attachment(&mut self, snapshot_data: &TaskbarSnapshot) {
        if !self.attached || self.attach_disabled {
            return;
        }
        if self.hwnd.is_null() || snapshot_data.shell.is_null() {
            return;
        }
        // SAFETY : handles valides.
        let parent = unsafe { GetParent(self.hwnd) };
        let shell_alive = is_alive(self.shell);
        if !shell_alive || snapshot_data.shell != self.shell || parent != self.shell {
            logging::write("barre des taches changee : nouveau rattachement du widget");
            self.attached = false;
            self.shell = std::ptr::null_mut();
            self.attach_mode = None;
            self.placement_key.clear();
            self.attach_to_taskbar(snapshot_data.shell);
        }
    }

    pub fn show_widget(&mut self) {
        if self.hwnd.is_null() || self.shown {
            return;
        }
        if !self.attached {
            set_pos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        // SAFETY : handle valide.
        unsafe { ShowWindow(self.hwnd, SW_SHOWNA) };
        self.shown = true;
        self.hold_until = Instant::now() + std::time::Duration::from_millis(900);
        if self.first_shown_at.is_none() {
            self.first_shown_at = Some(Instant::now());
        }
    }

    pub fn hide_widget(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        // Detacher AVANT de cacher : aucune fenetre orpheline dans l'Explorateur.
        self.detach();
        self.visibility_fails = 0;
        if !self.shown {
            return;
        }
        // SAFETY : handle valide.
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.shown = false;
    }

    /// Rectangle ecran vise, ou `None` si la barre n'est pas en bas de l'ecran.
    pub fn geometry(&self, snapshot_data: &TaskbarSnapshot, width: i32, scale: f64, manual_x: Option<f64>) -> Option<WidgetGeometry> {
        let mut work_area = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY : structure de sortie valide ; zone de travail du moniteur principal.
        let ok = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
                0,
                &mut work_area as *mut _ as *mut core::ffi::c_void,
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        // SAFETY : metriques d'ecran, sans pointeur.
        let (screen_width, screen_height) = unsafe {
            (
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
                ) as f64,
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
                ) as f64,
            )
        };
        let bounds = Rect::new(0.0, 0.0, screen_width, screen_height);

        let bar = if let Some(rect) = snapshot_data.bar_rect {
            rect
        } else if bounds.bottom > work_area.bottom as f64 {
            Rect::new(
                work_area.left as f64,
                work_area.bottom as f64,
                work_area.right as f64,
                bounds.bottom,
            )
        } else {
            return None;
        };

        let taskbar_height = bar.height();
        let min_taskbar = f64::from(scaled_pixel(20.0, scale));
        let max_taskbar = f64::from(scaled_pixel(160.0, scale));
        if taskbar_height < min_taskbar || taskbar_height > max_taskbar {
            return None;
        }
        let screen_width = bounds.right - bounds.left;
        let bar_width = bar.width();
        if bar_width < screen_width / 2.0 {
            return None;
        }
        if bar.top < bounds.top + (bounds.bottom - bounds.top) / 2.0 {
            return None;
        }

        let inset = scaled_pixel(4.0, scale);
        let mut height = taskbar_height as i32 - 2 * inset;
        let min_height = scaled_pixel(28.0, scale);
        if height < min_height {
            height = min_height;
        }
        if height > taskbar_height as i32 {
            height = taskbar_height as i32;
        }

        let placement = widget_placement(&PlacementParams {
            bar_left: bar.left,
            bar_right: bar.right,
            widget_width: width as f64,
            scale,
            notify_rect: snapshot_data.notify_rect,
            manual_x,
            ..Default::default()
        });

        Some(WidgetGeometry {
            x: placement.x,
            y: bar.top as i32 + inset,
            width,
            height,
            anchored: placement.anchored,
            used_fallback: placement.used_fallback,
        })
    }

    fn place_attached(&self, wanted: Rect, mode: AttachMode) -> bool {
        let hwnd = self.hwnd;
        if hwnd.is_null() {
            return false;
        }
        let mut x = wanted.left as i32;
        let mut y = wanted.top as i32;
        if mode == AttachMode::Client {
            if self.shell.is_null() {
                return false;
            }
            let mut point = POINT { x, y };
            // SAFETY : conversion ecran vers client de la barre.
            let result = unsafe { MapWindowPoints(std::ptr::null_mut(), self.shell, &mut point, 1) };
            let _ = result;
            x = point.x;
            y = point.y;
        }
        set_pos(
            hwnd,
            HWND_TOP,
            x,
            y,
            wanted.width() as i32,
            wanted.height() as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }

    /// Detecte le repere de coordonnees une seule fois apres le rattachement.
    fn set_attach_geometry(&mut self, wanted: Rect) {
        if self.hwnd.is_null() {
            return;
        }
        self.place_attached(wanted, AttachMode::Screen);
        let screen_rect = self.screen_rect();
        self.place_attached(wanted, AttachMode::Client);
        let client_rect = self.screen_rect();

        let mode = resolve_attach_coordinate_mode(Some(wanted), screen_rect, client_rect, 2.0);
        let mode = match mode {
            Some(mode) => mode,
            None => {
                logging::write(&format!(
                    "placement du widget incertain : voulu={} ecran={} client={}",
                    format_rect(Some(wanted)),
                    format_rect(screen_rect),
                    format_rect(client_rect)
                ));
                self.overlay_mode("coordonnees", "aucune");
                return;
            }
        };
        self.attach_mode = Some(mode);
        if mode == AttachMode::Screen {
            // Le dernier essai etait en coordonnees client : remettre en ecran.
            self.place_attached(wanted, AttachMode::Screen);
        }
        self.placement_key = format!(
            "{},{},{},{},{}",
            mode.key(),
            wanted.left as i32,
            wanted.top as i32,
            wanted.width() as i32,
            wanted.height() as i32
        );
        self.visibility_fails = 0;
        self.hold_until = Instant::now() + std::time::Duration::from_millis(900);
        let key = format!("rattache-{}", mode.key());
        self.write_mode(&key);
    }

    /// Applique une position exprimee en pixels ecran.
    pub fn set_bounds(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if self.hwnd.is_null() {
            return;
        }
        let width = width.max(1);
        let height = height.max(1);
        let wanted = Rect::new(x as f64, y as f64, (x + width) as f64, (y + height) as f64);
        self.want_rect = Some(wanted);

        if !(self.attached && !self.shell.is_null()) {
            let key = format!("overlay,{x},{y},{width},{height}");
            if key == self.placement_key {
                return;
            }
            if !set_pos(self.hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW) {
                return;
            }
            self.placement_key = key;
            return;
        }

        if self.attach_mode.is_none() {
            self.set_attach_geometry(wanted);
            return;
        }
        let mode = self.attach_mode.unwrap_or(AttachMode::Screen);
        let key = format!("{},{x},{y},{width},{height}", mode.key());
        if key == self.placement_key {
            return;
        }
        if self.place_attached(wanted, mode) {
            self.placement_key = key;
        }
    }

    /// 'visible', 'hidden' ou 'unknown'. Point central passe a WindowFromPoint.
    pub fn visibility_state(&mut self, snapshot_data: &TaskbarSnapshot) -> &'static str {
        if self.hwnd.is_null() || !self.shown || self.dragging {
            return "unknown";
        }
        if Instant::now() < self.hold_until {
            return "unknown";
        }
        // SAFETY : metriques d'ecran, sans pointeur.
        let screen = Rect::new(
            0.0,
            0.0,
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
                ) as f64
            },
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
                ) as f64
            },
        );
        // Masquage automatique : la barre n'est plus dans l'ecran, on ne conclut rien.
        if taskbar_hidden(snapshot_data.bar_rect, Some(screen), 2.0) {
            return "unknown";
        }
        if !is_visible(self.hwnd) {
            return "hidden";
        }
        let rect = match self.screen_rect() {
            Some(rect) => rect,
            None => return "unknown",
        };
        let center = match rect_center(Some(rect)) {
            Some(center) => center,
            None => return "unknown",
        };
        let point = POINT { x: center.0, y: center.1 };
        // SAFETY : structure POINT valide.
        let found = unsafe { WindowFromPoint(point) };
        if found.is_null() {
            self.found_class = "aucune".to_string();
            return "hidden";
        }
        if found == self.hwnd {
            return "visible";
        }
        // SAFETY : handle renvoye par WindowFromPoint.
        if unsafe { GetAncestor(found, GA_ROOT) } == self.hwnd {
            return "visible";
        }
        self.found_class = class_name(found);
        "hidden"
    }

    /// Auto-verification toutes les 2 secondes : deux echecs consecutifs en mode
    /// rattache declenchent le repli overlay.
    pub fn test_visibility(&mut self, snapshot_data: &TaskbarSnapshot) {
        if self.hwnd.is_null() {
            return;
        }
        if !self.shown {
            self.visibility_fails = 0;
            return;
        }
        if self.dragging {
            return;
        }
        let state = self.visibility_state(snapshot_data);
        if state == "unknown" {
            return;
        }
        let (count, fallback) = visibility_failure_state(self.visibility_fails, state == "visible", 2);
        self.visibility_fails = count;
        if state == "visible" {
            self.visible_confirmed = true;
            return;
        }
        if self.attached {
            if fallback {
                let detail = self.found_class.clone();
                self.overlay_mode("invisible", &detail);
            }
            return;
        }
        if !self.overlay_warned {
            self.overlay_warned = true;
            logging::write(&format!(
                "widget au dessus de la barre non confirme (fenetre au point : {})",
                self.found_class
            ));
        }
    }

    /// Filet de securite : 10 s apres la premiere apparition, si le widget n'a
    /// jamais ete vu visible, une ligne de journal donne les rectangles.
    pub fn test_never_visible(&mut self) {
        if self.never_visible_logged || !self.shown {
            return;
        }
        let first = match self.first_shown_at {
            Some(value) => value,
            None => return,
        };
        if self.visible_confirmed {
            return;
        }
        if first.elapsed().as_secs() < 10 {
            return;
        }
        self.never_visible_logged = true;
        logging::write(&format!(
            "widget jamais visible : voulu={} reel={} barre={}",
            format_rect(self.want_rect),
            format_rect(self.screen_rect()),
            format_rect(self.last_bar_rect)
        ));
    }

    /// Mise a jour complete : donnees, taille, position, visibilite.
    pub fn update(&mut self, context: &WidgetContext, fonts: &mut Fonts, snapshot_data: Option<TaskbarSnapshot>) {
        if self.hwnd.is_null() {
            return;
        }
        if !context.enabled {
            self.hide_widget();
            return;
        }
        if context.blocks.is_empty() {
            self.hide_widget();
            return;
        }

        let snapshot_data = snapshot_data.unwrap_or_else(snapshot);
        let metrics = WidgetMetrics::new(context.scale);
        let width = metrics.block_width * context.blocks.len() as i32;
        let geometry = match self.geometry(&snapshot_data, width, context.scale, context.manual_x) {
            Some(geometry) => geometry,
            None => {
                self.hide_widget();
                return;
            }
        };

        self.last_bar_rect = snapshot_data.bar_rect;
        let can_attach = context.attach && !self.attach_disabled;
        if !self.attached && !snapshot_data.shell.is_null() && can_attach {
            self.attach_to_taskbar(snapshot_data.shell);
        }

        let key = data_key(context.blocks);
        let size_changed = self.last_size != (geometry.width, geometry.height);
        if key != self.data_key || size_changed || self.bitmap.is_none() {
            self.data_key = key;
            self.last_size = (geometry.width, geometry.height);
            self.bitmap = render_widget(
                context.blocks,
                &context.palette,
                context.scale,
                geometry.width,
                geometry.height,
                fonts,
            );
            // SAFETY : handle valide, repaint complet apres changement de contenu.
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 0);
            }
        }

        self.set_bounds(geometry.x, geometry.y, geometry.width, geometry.height);
        let _ = (geometry.anchored, geometry.used_fallback);
        self.show_widget();

        // En overlay, reaffirmer le premier plan a chaque tick (ancien comportement).
        if self.shown && !self.attached {
            set_pos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// L'Explorateur a detruit la barre : on recree le widget une fois.
    pub fn recreate(&mut self) -> bool {
        if self.recreate_count > 200 {
            return false;
        }
        self.recreate_count += 1;
        logging::write("fenetre du widget perdue : recreation");
        self.bitmap = None;
        self.data_key.clear();
        self.shown = false;
        self.attached = false;
        self.shell = std::ptr::null_mut();
        self.attach_mode = None;
        self.placement_key.clear();
        self.visibility_fails = 0;
        self.last_size = (0, 0);
        true
    }

    pub fn begin_drag(&mut self) {
        self.dragging = true;
        self.drag_moved = false;
        // SAFETY : curseur, aucune precondition.
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point);
        }
        self.drag_start_x = point.x;
        self.drag_rect = self.screen_rect();
        self.drag_bar = Some(snapshot());
        if let Some(rect) = self.drag_rect {
            self.drag_origin_x = rect.left as i32;
        }
    }

    /// Renvoie `Some(nouvelle_position)` si le glisser a deplace le widget.
    pub fn drag_move(&mut self, scale: f64) -> Option<(i32, i32, i32, i32)> {
        if !self.dragging {
            return None;
        }
        // SAFETY : etat des boutons de souris.
        let left_down = unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(
                windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON as i32,
            ) as u16
                & 0x8000
        } != 0;
        if !left_down {
            self.dragging = false;
            self.drag_moved = false;
            self.drag_rect = None;
            self.drag_bar = None;
            return None;
        }
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY : structure de sortie valide.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point);
        }
        let delta = point.x - self.drag_start_x;
        if (delta as f64).abs() > f64::from(scaled_pixel(3.0, scale)) {
            self.drag_moved = true;
        }
        if !self.drag_moved {
            return None;
        }
        let rect = self.drag_rect?;
        let bar = self.drag_bar?;
        let bar_rect = bar.bar_rect?;
        let want = f64::from(self.drag_origin_x) + f64::from(delta);
        let placement = widget_placement(&PlacementParams {
            bar_left: bar_rect.left,
            bar_right: bar_rect.right,
            widget_width: rect.width(),
            scale,
            notify_rect: bar.notify_rect,
            manual_x: Some(want),
            ..Default::default()
        });
        self.set_bounds(placement.x, rect.top as i32, rect.width() as i32, rect.height() as i32);
        Some((placement.x, rect.top as i32, rect.width() as i32, rect.height() as i32))
    }

    /// Fin du glisser : renvoie la position finale si le widget a bouge.
    pub fn end_drag(&mut self) -> Option<i32> {
        if !self.dragging {
            return None;
        }
        self.dragging = false;
        let moved = self.drag_moved;
        self.drag_moved = false;
        self.drag_rect = None;
        self.drag_bar = None;
        if !moved {
            return None;
        }
        self.screen_rect().map(|rect| rect.left as i32)
    }
}

fn data_key(blocks: &[WidgetBlock]) -> String {
    let mut key = String::new();
    for block in blocks {
        key.push_str(&block.name);
        key.push('|');
        key.push_str(&block.percent_text);
        key.push('|');
        for bar in &block.bars {
            key.push_str(&format!("{}:{:?};", bar.value, bar.band));
        }
        key.push('#');
    }
    key
}

/// Rectangle en quatre nombres separes par des virgules, pour le journal.
pub fn format_rect(rect: Option<Rect>) -> String {
    match rect {
        Some(rect) => format!(
            "{},{},{},{}",
            rect.left as i32, rect.top as i32, rect.right as i32, rect.bottom as i32
        ),
        None => "0,0,0,0".to_string(),
    }
}

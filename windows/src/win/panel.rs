//! Panneau detaille : une seule fenetre en couches (WS_EX_LAYERED), prerendue
//! en un bitmap 32 bits a alpha premultiplie et presentee par
//! `UpdateLayeredWindow` (carte arrondie, reste transparent). Repli opaque si
//! la composition echoue. Ferme sur perte de focus ou Echap, molette si trop long.

use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, SystemParametersInfoW,
    LWA_ALPHA, SPI_GETWORKAREA, SW_HIDE, SW_SHOW,
};

use hermes_quota_tray::core::geometry::scaled_pixel;
use hermes_quota_tray::core::layout::{PanelMetrics, PopupLayout};
use hermes_quota_tray::core::theme::{panel_palette, PanelPalette};

use crate::win::gdi::{paint_bitmap, render_panel, Fonts, PanelBitmap};
use crate::win::logging;

pub struct Panel {
    pub hwnd: HWND,
    pub bitmap: Option<PanelBitmap>,
    pub visible: bool,
    pub offset: i32,
    pub view_height: i32,
    pub shown_at: Option<Instant>,
    pub closed_at: Option<Instant>,
    left: i32,
    top: i32,
    /// Faux apres un echec de composition : rendu opaque classique.
    layered: bool,
    fallback_logged: bool,
    layout: Option<PopupLayout>,
    palette: PanelPalette,
    scale: f64,
}

impl Panel {
    pub fn new(hwnd: HWND) -> Panel {
        Panel {
            hwnd,
            bitmap: None,
            visible: false,
            offset: 0,
            view_height: 0,
            shown_at: None,
            closed_at: None,
            left: 0,
            top: 0,
            layered: true,
            fallback_logged: false,
            layout: None,
            palette: panel_palette(false),
            scale: 1.0,
        }
    }

    /// Preconstruit le bitmap a chaque changement de donnees, de theme,
    /// d'echelle ou de mode : le clic ne fait ensuite que l'afficher.
    pub fn render(&mut self, layout: &PopupLayout, palette: &PanelPalette, scale: f64, fonts: &mut Fonts) {
        self.layout = Some(layout.clone());
        self.palette = *palette;
        self.scale = scale;
        let want_layered = self.layered;
        match render_panel(layout, palette, scale, fonts, want_layered) {
            Some(surface) => {
                if want_layered && !surface.is_layered() && !self.fallback_logged {
                    logging::write("panneau : surface en couches indisponible, rendu opaque");
                    self.fallback_logged = true;
                }
                self.layered = surface.is_layered();
                self.bitmap = Some(surface);
            }
            None => logging::write("panneau : bitmap impossible"),
        }
    }

    pub fn hide(&mut self) {
        if self.hwnd.is_null() || !self.visible {
            return;
        }
        // L'etat passe avant Hide() : un deactivation reentrant ne rappelle pas Hide.
        self.visible = false;
        self.closed_at = Some(Instant::now());
        // SAFETY : handle valide.
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    /// Affiche le panneau au dessus de la zone de notification.
    pub fn show(&mut self, scale: f64, fonts: &mut Fonts) {
        // Anti-rebond : un clic juste apres une fermeture ne rouvre pas.
        if let Some(closed) = self.closed_at.take() {
            if closed.elapsed().as_millis() < 350 {
                return;
            }
        }
        if self.visible {
            self.hide();
            return;
        }
        let (width, height) = match &self.bitmap {
            Some(surface) => (surface.bitmap.width, surface.bitmap.height),
            None => return,
        };

        let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY : zone de travail du moniteur principal.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                &mut area as *mut _ as *mut core::ffi::c_void,
                0,
            )
        };
        if ok == 0 {
            return;
        }
        let metrics = PanelMetrics::new(scale);
        let mut max_height = metrics.max_view_height;
        let screen_limit = (area.bottom - area.top) - scaled_pixel(48.0, scale);
        if max_height > screen_limit {
            max_height = screen_limit;
        }
        let min_height = metrics.min_view_height;
        if max_height < min_height {
            max_height = min_height;
        }

        let view_height = height.min(max_height).max(1);
        let margin = metrics.margin;
        let mut left = area.right - width - margin;
        let mut top = area.bottom - view_height - margin;
        if top < area.top {
            top = area.top;
        }
        if left < area.left {
            left = area.left;
        }

        self.offset = 0;
        self.view_height = view_height;
        self.left = left;
        self.top = top;
        self.shown_at = Some(Instant::now());
        self.visible = true;

        if self.layered {
            // SAFETY : handle valide ; position et taille calculees.
            unsafe {
                SetWindowPos(self.hwnd, -1isize as HWND, left, top, width, view_height, 0x0010);
            }
            let presented = self
                .bitmap
                .as_ref()
                .map(|surface| surface.present(self.hwnd, left, top, view_height, 0))
                .unwrap_or(false);
            if !presented {
                self.fallback_opaque(fonts);
                self.show_opaque(left, top, width, view_height);
            }
        } else {
            self.show_opaque(left, top, width, view_height);
        }

        // SAFETY : handle valide ; la fenetre vient d'etre composee.
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
    }

    /// Rendu opaque de repli : la fenetre reste visible malgre WS_EX_LAYERED
    /// (alpha 255) et reprend les coins arrondis DWM de Windows 11.
    fn fallback_opaque(&mut self, fonts: &mut Fonts) {
        if !self.fallback_logged {
            logging::write("UpdateLayeredWindow impossible : repli sur le rendu opaque");
            self.fallback_logged = true;
        }
        self.layered = false;
        if let Some(layout) = &self.layout {
            match render_panel(layout, &self.palette, self.scale, fonts, false) {
                Some(surface) => self.bitmap = Some(surface),
                None => logging::write("panneau : bitmap opaque impossible"),
            }
        }
        // SAFETY : handle valide ; alpha opaque pour une fenetre en couches.
        unsafe {
            SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
        }
    }

    fn show_opaque(&self, left: i32, top: i32, width: i32, view_height: i32) {
        // SAFETY : handle valide ; position et taille calculees.
        unsafe {
            SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
            SetWindowPos(self.hwnd, -1isize as HWND, left, top, width, view_height, 0x0010);
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
        self.round_corners();
    }

    /// Coins arrondis DWM, uniquement pour le repli opaque (le panneau en
    /// couches dessine lui-meme sa carte arrondie rayon 16).
    pub fn round_corners(&self) {
        let preference: i32 = 2;
        // SAFETY : attribut documente, echec ignore sur Windows 10.
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.hwnd,
                33,
                &preference as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub fn scroll(&mut self, delta: i32, scale: f64) {
        let bitmap_height = match &self.bitmap {
            Some(surface) => surface.bitmap.height,
            None => return,
        };
        let max_offset = bitmap_height - self.view_height;
        if max_offset <= 0 {
            return;
        }
        let step = scaled_pixel(48.0, scale);
        let notches = delta / 120;
        let mut offset = self.offset - notches * step;
        if offset < 0 {
            offset = 0;
        }
        if offset > max_offset {
            offset = max_offset;
        }
        self.offset = offset;
        if self.layered {
            if let Some(surface) = &self.bitmap {
                surface.present(self.hwnd, self.left, self.top, self.view_height, self.offset);
            }
        } else {
            // SAFETY : handle valide, repeint du contenu deplace.
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 0);
            }
        }
    }

    pub fn paint(&self) {
        if self.layered {
            // Le compositeur affiche deja le bitmap : la peinture ne fait que
            // valider la zone pour eviter un clignotement.
            let mut paint = PAINTSTRUCT {
                hdc: std::ptr::null_mut(),
                fErase: 0,
                rcPaint: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                fRestore: 0,
                fIncUpdate: 0,
                rgbReserved: [0; 32],
            };
            // SAFETY : structure de peinture remplie par BeginPaint, liberee par EndPaint.
            unsafe {
                BeginPaint(self.hwnd, &mut paint);
                EndPaint(self.hwnd, &paint);
            }
            return;
        }
        if let Some(surface) = &self.bitmap {
            paint_bitmap(self.hwnd, &surface.bitmap, self.offset);
        }
    }
}

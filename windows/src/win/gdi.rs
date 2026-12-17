//! Rendu GDI+ (API flat, comme WinForms) : bitmaps ARGB, coins arrondis,
//! barres de quota, textes et icone de notification. Double tampon : tout est
//! dessine dans un bitmap, puis recopie en un seul appel dans `WM_PAINT`.

use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, HICON, ULW_ALPHA};

use hermes_quota_tray::core::geometry::scaled_pixel;
use hermes_quota_tray::core::layout::{PanelMetrics, PopupLayout, RowKind, WidgetMetrics};
use hermes_quota_tray::core::model::{Band, WidgetBlock};
use hermes_quota_tray::core::theme::{
    badge_background, badge_color, badge_text, band_color, Rgb, PanelPalette,
};

/// PixelFormat32bppARGB (windows-sys ne definit pas ces constantes).
const PIXEL_FORMAT_ARGB: i32 = 0x0026_200A;
/// PixelFormat32bppPARGB : alpha premultiplie, requis par UpdateLayeredWindow.
const PIXEL_FORMAT_PARGB: i32 = 0x000E_200B;
/// AC_SRC_OVER (BlendOp) : composition source sur destination.
const AC_SRC_OVER: u8 = 0;
const STATUS_OK: i32 = 0;

/// Demarrage et arret de GDI+ pour la duree du processus.
pub struct GdiPlus {
    token: usize,
}

impl GdiPlus {
    pub fn start() -> Option<GdiPlus> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        let mut token: usize = 0;
        // SAFETY : structure d'entree complete, jeton de sortie valide.
        let status = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
        if status != STATUS_OK {
            return None;
        }
        Some(GdiPlus { token })
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        // SAFETY : jeton rendu par GdiplusStartup, une seule fois.
        unsafe { GdiplusShutdown(self.token) };
    }
}

/// Bitmap ARGB proprietaire.
pub struct Bitmap {
    pub ptr: *mut GpBitmap,
    pub width: i32,
    pub height: i32,
}

impl Bitmap {
    pub fn new(width: i32, height: i32, dpi: f32) -> Option<Bitmap> {
        let width = width.max(1);
        let height = height.max(1);
        let mut ptr: *mut GpBitmap = std::ptr::null_mut();
        // SAFETY : dimensions positives, aucun tampon fourni (alloue par GDI+).
        let status = unsafe {
            GdipCreateBitmapFromScan0(width, height, 0, PIXEL_FORMAT_ARGB, std::ptr::null(), &mut ptr)
        };
        if status != STATUS_OK || ptr.is_null() {
            return None;
        }
        // SAFETY : bitmap valide ; la resolution sert aux tailles de police en points.
        unsafe { GdipBitmapSetResolution(ptr, dpi, dpi) };
        Some(Bitmap { ptr, width, height })
    }

    /// Bitmap GDI+ adosse a une memoire fournie (section DIB pour le panneau
    /// en couches), au format demande.
    pub fn from_scan0(
        scan0: *mut u8,
        width: i32,
        height: i32,
        stride: i32,
        dpi: f32,
        format: i32,
    ) -> Option<Bitmap> {
        let width = width.max(1);
        let height = height.max(1);
        let mut ptr: *mut GpBitmap = std::ptr::null_mut();
        // SAFETY : memoire de `stride * height` octets au moins, format GDI+ valide.
        let status = unsafe {
            GdipCreateBitmapFromScan0(width, height, stride, format, scan0 as *const u8, &mut ptr)
        };
        if status != STATUS_OK || ptr.is_null() {
            return None;
        }
        // SAFETY : bitmap valide ; la resolution sert aux tailles de police en points.
        unsafe { GdipBitmapSetResolution(ptr, dpi, dpi) };
        Some(Bitmap { ptr, width, height })
    }

    pub fn graphics(&self) -> Option<Graphics<'_>> {
        let mut ptr: *mut GpGraphics = std::ptr::null_mut();
        // SAFETY : bitmap valide, contexte de dessin de sortie.
        let status = unsafe { GdipGetImageGraphicsContext(self.ptr as *mut GpImage, &mut ptr) };
        if status != STATUS_OK || ptr.is_null() {
            return None;
        }
        Some(Graphics { ptr, _bitmap: std::marker::PhantomData })
    }

    /// Recopie le bitmap dans un HDC en un seul appel (double tampon).
    pub fn blit(&self, hdc: HDC, x: i32, y: i32) {
        let mut graphics: *mut GpGraphics = std::ptr::null_mut();
        // SAFETY : HDC valide fourni par BeginPaint ; contexte libere juste apres.
        unsafe {
            if GdipCreateFromHDC(hdc, &mut graphics) == STATUS_OK && !graphics.is_null() {
                GdipDrawImageRectI(graphics, self.ptr as *mut GpImage, x, y, self.width, self.height);
                GdipDeleteGraphics(graphics);
            }
        }
    }

    /// Icone Windows a partir du bitmap (le bitmap reste la propriete de l'appelant).
    pub fn to_hicon(&self) -> Option<HICON> {
        let mut icon: HICON = std::ptr::null_mut();
        // SAFETY : bitmap ARGB valide ; l'icone appartient a l'appelant.
        let status = unsafe { GdipCreateHICONFromBitmap(self.ptr, &mut icon) };
        if status != STATUS_OK || icon.is_null() {
            return None;
        }
        Some(icon)
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY : image creee par GDI+, liberee une seule fois.
        unsafe { GdipDisposeImage(self.ptr as *mut GpImage) };
    }
}

/// Surface DIB 32 bits compatible avec `UpdateLayeredWindow`.
struct DibSurface {
    hdc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    stride: i32,
}

impl DibSurface {
    fn new(width: i32, height: i32) -> Option<DibSurface> {
        let width = width.max(1);
        let height = height.max(1);
        // SAFETY : DC ecran puis DC memoire compatible ; tous deux rendus ensuite.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let hdc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            if hdc.is_null() {
                return None;
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height; // haut en premier, comme GDI+
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(hdc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old = SelectObject(hdc, dib as HGDIOBJ);
            Some(DibSurface { hdc, dib, old, bits: bits as *mut u8, stride: width * 4 })
        }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        // SAFETY : objets crees par DibSurface::new, rendus une seule fois.
        unsafe {
            SelectObject(self.hdc, self.old);
            DeleteObject(self.dib as HGDIOBJ);
            DeleteDC(self.hdc);
        }
    }
}

/// Bitmap du panneau : adosse a une section DIB (modes en couches) ou alloue
/// par GDI+ (repli opaque). Le bitmap GDI+ est libere avant la section DIB.
pub struct PanelBitmap {
    pub bitmap: Bitmap,
    dib: Option<DibSurface>,
}

impl PanelBitmap {
    pub fn layered(width: i32, height: i32, dpi: f32) -> Option<PanelBitmap> {
        let dib = DibSurface::new(width, height)?;
        let bitmap = Bitmap::from_scan0(dib.bits, width, height, dib.stride, dpi, PIXEL_FORMAT_PARGB)?;
        Some(PanelBitmap { bitmap, dib: Some(dib) })
    }

    pub fn opaque(width: i32, height: i32, dpi: f32) -> Option<PanelBitmap> {
        Bitmap::new(width, height, dpi).map(|bitmap| PanelBitmap { bitmap, dib: None })
    }

    pub fn is_layered(&self) -> bool {
        self.dib.is_some()
    }

    pub fn graphics(&self) -> Option<Graphics<'_>> {
        self.bitmap.graphics()
    }

    /// Envoie le bitmap au compositeur Windows. `src_y` permet le defilement
    /// sans redessiner : la source demarre plus bas dans le bitmap.
    pub fn present(&self, hwnd: HWND, x: i32, y: i32, view_height: i32, src_y: i32) -> bool {
        let dib = match &self.dib {
            Some(dib) => dib,
            None => return false,
        };
        // SAFETY : DC ecran valide ; section DIB et bitmap vivants pendant l'appel.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return false;
            }
            let dst = POINT { x, y };
            let size = SIZE { cx: self.bitmap.width, cy: view_height.max(1) };
            let src = POINT { x: 0, y: src_y.max(0) };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1, // AC_SRC_ALPHA
            };
            let ok = UpdateLayeredWindow(hwnd, screen, &dst, &size, dib.hdc, &src, 0, &blend, ULW_ALPHA);
            ReleaseDC(std::ptr::null_mut(), screen);
            ok != 0
        }
    }
}

/// Contexte de dessin d'un bitmap.
pub struct Graphics<'a> {
    ptr: *mut GpGraphics,
    _bitmap: std::marker::PhantomData<&'a Bitmap>,
}

impl<'a> Graphics<'a> {
    pub fn raw(&self) -> *mut GpGraphics {
        self.ptr
    }

    /// Antialias + rendu de texte adapte au fond (ClearType exige un fond opaque).
    pub fn setup(&self, clear_type: bool) {
        let hint = if clear_type { TextRenderingHintClearTypeGridFit } else { TextRenderingHintAntiAliasGridFit };
        // SAFETY : contexte valide pendant toute la duree de vie de l'objet.
        unsafe {
            GdipSetSmoothingMode(self.ptr, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(self.ptr, PixelOffsetModeHighQuality);
            GdipSetTextRenderingHint(self.ptr, hint);
        }
    }

    pub fn clear(&self, color: u32) {
        // SAFETY : contexte valide.
        unsafe { GdipGraphicsClear(self.ptr, color) };
    }

    pub fn fill_rounded(&self, x: f32, y: f32, width: f32, height: f32, radius: f32, color: u32) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let mut path: *mut GpPath = std::ptr::null_mut();
        // SAFETY : chemin cree puis libere dans le meme bloc ; brush idem.
        unsafe {
            if GdipCreatePath(FillModeAlternate, &mut path) != STATUS_OK {
                return;
            }
            add_rounded_path(path, x, y, width, height, radius);
            let mut brush: *mut GpSolidFill = std::ptr::null_mut();
            if GdipCreateSolidFill(color, &mut brush) == STATUS_OK {
                GdipFillPath(self.ptr, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    pub fn stroke_rounded(&self, x: f32, y: f32, width: f32, height: f32, radius: f32, color: u32) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let mut path: *mut GpPath = std::ptr::null_mut();
        // SAFETY : objets GDI+ crees et liberes dans le meme bloc.
        unsafe {
            if GdipCreatePath(FillModeAlternate, &mut path) != STATUS_OK {
                return;
            }
            add_rounded_path(path, x, y, width, height, radius);
            let mut pen: *mut GpPen = std::ptr::null_mut();
            if GdipCreatePen1(color, 1.0, UnitPixel, &mut pen) == STATUS_OK {
                GdipDrawPath(self.ptr, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32) {
        let mut pen: *mut GpPen = std::ptr::null_mut();
        // SAFETY : plume creee puis liberee.
        unsafe {
            if GdipCreatePen1(color, 1.0, UnitPixel, &mut pen) == STATUS_OK {
                GdipDrawLine(self.ptr, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }
}

impl Drop for Graphics<'_> {
    fn drop(&mut self) {
        // SAFETY : contexte cree par GdipGetImageGraphicsContext ou GdipCreateFromHDC.
        unsafe { GdipDeleteGraphics(self.ptr) };
    }
}

/// Chemin d'un rectangle a coins arrondis, rayon borne a la moitie du plus petit cote.
fn add_rounded_path(path: *mut GpPath, x: f32, y: f32, width: f32, height: f32, radius: f32) {
    let limit = width.min(height) / 2.0;
    let mut r = radius;
    if r > limit {
        r = limit;
    }
    if r < 0.5 {
        // SAFETY : chemin valide.
        unsafe { GdipAddPathRectangle(path, x, y, width, height) };
        return;
    }
    let d = r * 2.0;
    let right = x + width;
    let bottom = y + height;
    // SAFETY : chemin valide ; arcs dans le sens horaire comme en 1.3.0.
    unsafe {
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, right - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, right - d, bottom - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, bottom - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
}

/// Formats de texte partages par un rendu (gauche, droite, centre).
pub struct TextFormats {
    left: *mut GpStringFormat,
    right: *mut GpStringFormat,
    center: *mut GpStringFormat,
}

impl TextFormats {
    pub fn new() -> TextFormats {
        // SAFETY : objets GDI+ ; liberes dans Drop.
        unsafe {
            let mut left: *mut GpStringFormat = std::ptr::null_mut();
            let mut right: *mut GpStringFormat = std::ptr::null_mut();
            let mut center: *mut GpStringFormat = std::ptr::null_mut();
            if GdipCreateStringFormat(0, 0, &mut left) == STATUS_OK {
                GdipSetStringFormatAlign(left, StringAlignmentNear);
                GdipSetStringFormatLineAlign(left, StringAlignmentCenter);
                GdipSetStringFormatTrimming(left, StringTrimmingEllipsisCharacter);
                GdipSetStringFormatFlags(left, StringFormatFlagsNoWrap);
            }
            if GdipCreateStringFormat(0, 0, &mut right) == STATUS_OK {
                GdipSetStringFormatAlign(right, StringAlignmentFar);
                GdipSetStringFormatLineAlign(right, StringAlignmentCenter);
                GdipSetStringFormatTrimming(right, StringTrimmingEllipsisCharacter);
                GdipSetStringFormatFlags(right, StringFormatFlagsNoWrap);
            }
            if GdipCreateStringFormat(0, 0, &mut center) == STATUS_OK {
                GdipSetStringFormatAlign(center, StringAlignmentCenter);
                GdipSetStringFormatLineAlign(center, StringAlignmentCenter);
                GdipSetStringFormatTrimming(center, StringTrimmingEllipsisCharacter);
                GdipSetStringFormatFlags(center, StringFormatFlagsNoWrap);
            }
            TextFormats { left, right, center }
        }
    }
}

impl Drop for TextFormats {
    fn drop(&mut self) {
        // SAFETY : formats crees par GdipCreateStringFormat.
        unsafe {
            if !self.left.is_null() {
                GdipDeleteStringFormat(self.left);
            }
            if !self.right.is_null() {
                GdipDeleteStringFormat(self.right);
            }
            if !self.center.is_null() {
                GdipDeleteStringFormat(self.center);
            }
        }
    }
}

/// Cache de polices par (taille, gras, unite) : creer une police par libelle
/// fuyait a chaque ouverture du panneau en 1.3.0.
pub struct Fonts {
    family: *mut GpFontFamily,
    cache: Vec<(i32, bool, bool, *mut GpFont)>,
}

impl Fonts {
    pub fn new() -> Option<Fonts> {
        let name = crate::win::api::wide("Segoe UI");
        let mut family: *mut GpFontFamily = std::ptr::null_mut();
        // SAFETY : nom valide ; famille liberee dans Drop.
        let status = unsafe { GdipCreateFontFamilyFromName(name.as_ptr(), std::ptr::null_mut(), &mut family) };
        if status != STATUS_OK || family.is_null() {
            return None;
        }
        Some(Fonts { family, cache: Vec::new() })
    }

    /// Police en points (suit la resolution du bitmap) ou en pixels.
    pub fn get(&mut self, size: f32, bold: bool, pixels: bool) -> *mut GpFont {
        let key = ((size * 10.0) as i32, bold, pixels);
        if let Some((_, _, _, font)) = self.cache.iter().find(|(s, b, p, _)| (*s, *b, *p) == key) {
            return *font;
        }
        let style = if bold { 1 } else { 0 }; // FontStyleBold = 1
        let unit = if pixels { UnitPixel } else { UnitPoint };
        let mut font: *mut GpFont = std::ptr::null_mut();
        // SAFETY : famille valide ; police liberee dans Drop.
        let status = unsafe { GdipCreateFont(self.family, size, style, unit, &mut font) };
        if status != STATUS_OK {
            return std::ptr::null_mut();
        }
        self.cache.push((key.0, key.1, key.2, font));
        font
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY : polices et famille creees par GDI+.
        unsafe {
            for (_, _, _, font) in &self.cache {
                if !font.is_null() {
                    GdipDeleteFont(*font);
                }
            }
            if !self.family.is_null() {
                GdipDeleteFontFamily(self.family);
            }
        }
    }
}

/// Dessine un texte dans un rectangle, aligne a gauche ou a droite, centre verticalement.
#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    graphics: &Graphics,
    fonts: &mut Fonts,
    formats: &TextFormats,
    text: &str,
    size: f32,
    bold: bool,
    color: Rgb,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    right_aligned: bool,
) {
    if text.is_empty() || width <= 0.0 {
        return;
    }
    let font = fonts.get(size, bold, false);
    if font.is_null() {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let rect = RectF { X: x, Y: y, Width: width, Height: height };
    let format = if right_aligned { formats.right } else { formats.left };
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    // SAFETY : police et format valides ; brush libere apres l'appel.
    unsafe {
        if GdipCreateSolidFill(color.argb(255), &mut brush) != STATUS_OK {
            return;
        }
        GdipDrawString(
            graphics.raw(),
            wide.as_ptr(),
            wide.len() as i32,
            font,
            &rect,
            format,
            brush as *mut GpBrush,
        );
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

/// Dessine un texte centre horizontalement et verticalement (initiale de pastille).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_center(
    graphics: &Graphics,
    fonts: &mut Fonts,
    formats: &TextFormats,
    text: &str,
    size: f32,
    bold: bool,
    color: Rgb,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    if text.is_empty() || width <= 0.0 {
        return;
    }
    let font = fonts.get(size, bold, false);
    if font.is_null() {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let rect = RectF { X: x, Y: y, Width: width, Height: height };
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    // SAFETY : police et format valides ; brush libere apres l'appel.
    unsafe {
        if GdipCreateSolidFill(color.argb(255), &mut brush) != STATUS_OK {
            return;
        }
        GdipDrawString(
            graphics.raw(),
            wide.as_ptr(),
            wide.len() as i32,
            font,
            &rect,
            formats.center,
            brush as *mut GpBrush,
        );
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

/// Largeur d'un texte a la taille demandee, pour enchainer deux couleurs sur
/// une meme ligne (date puis suffixe de rythme).
pub fn measure_text_width(graphics: &Graphics, fonts: &mut Fonts, text: &str, size: f32, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = fonts.get(size, bold, false);
    if font.is_null() {
        return 0.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let layout = RectF { X: 0.0, Y: 0.0, Width: 100_000.0, Height: 1_000.0 };
    let mut bounds = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
    let mut fitted: i32 = 0;
    let mut lines: i32 = 0;
    // SAFETY : police et rectangle valides, mesures ecrites dans `bounds`.
    let status = unsafe {
        GdipMeasureString(
            graphics.raw(),
            wide.as_ptr(),
            wide.len() as i32,
            font,
            &layout,
            std::ptr::null(),
            &mut bounds,
            &mut fitted,
            &mut lines,
        )
    };
    if status == STATUS_OK {
        bounds.Width.max(0.0)
    } else {
        0.0
    }
}

/// Couleur d'une ligne du panneau, selon le symbole de la logique pure.
pub fn row_color(key: &str, palette: &PanelPalette) -> Rgb {
    match key {
        "muted" => palette.faint,
        "faint" => palette.faint,
        "secondary" => palette.secondary,
        "error" => palette.error,
        "separator" => palette.separator,
        "green" => palette.green,
        "orange" => palette.orange,
        "red" => palette.red,
        "grey" => palette.faint,
        _ => palette.text,
    }
}

/// Barre de quota a coins arrondis : piste grise puis portion remplie.
#[allow(clippy::too_many_arguments)]
pub fn draw_bar(graphics: &Graphics, x: f32, y: f32, width: f32, height: f32, value: f64, color: Rgb, track: Rgb) {
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let radius = height / 2.0;
    graphics.fill_rounded(x, y, width, height, radius, track.argb(255));
    let value = value.clamp(0.0, 100.0);
    if value <= 0.0 {
        return;
    }
    let mut filled = (width as f64 * value / 100.0) as f32;
    if filled < height {
        filled = height;
    }
    if filled > width {
        filled = width;
    }
    graphics.fill_rounded(x, y, filled, height, radius, color.argb(255));
}

/// Panneau detaille prerendu, dans un bitmap 32 bits a alpha premultiplie
/// quand `layered` est vrai (le fond hors carte reste transparent), sinon
/// dans un bitmap opaque de repli.
pub fn render_panel(
    layout: &PopupLayout,
    palette: &PanelPalette,
    scale: f64,
    fonts: &mut Fonts,
    layered: bool,
) -> Option<PanelBitmap> {
    let metrics = PanelMetrics::new(scale);
    let width = metrics.width;
    let height = metrics.height_for(layout, scale);
    let dpi = (96.0 * scale) as f32;
    let surface = if layered {
        match PanelBitmap::layered(width, height, dpi) {
            Some(surface) => surface,
            None => PanelBitmap::opaque(width, height, dpi)?,
        }
    } else {
        PanelBitmap::opaque(width, height, dpi)?
    };
    let transparent = surface.is_layered();
    {
        let graphics = surface.graphics()?;
        graphics.setup(!transparent);
        if transparent {
            // Fond entierement transparent, carte aux coins antialiases.
            graphics.clear(0);
            graphics.fill_rounded(
                0.0,
                0.0,
                width as f32,
                height as f32,
                metrics.radius as f32,
                palette.card.argb(255),
            );
        } else {
            graphics.clear(palette.card.argb(255));
        }

        let pad_x = metrics.pad_x as f32;
        let inner = (width - 2 * metrics.pad_x).max(1) as f32;
        let value_width = metrics.value_width as f32;
        let formats = TextFormats::new();
        for row in &layout.rows {
            let y = scaled_pixel(row.y as f64, scale) as f32;
            let row_height = scaled_pixel(row.height as f64, scale).max(1) as f32;
            let color = row_color(&row.color, palette);
            match row.kind {
                RowKind::Title => draw_text(
                    &graphics, fonts, &formats, &row.text, 14.0, true, color, pad_x, y, inner, row_height, false,
                ),
                RowKind::Provider => {
                    let diameter = metrics.pastille as f32;
                    let badge_y = y + ((row_height - diameter) / 2.0).max(0.0);
                    graphics.fill_rounded(
                        pad_x,
                        badge_y,
                        diameter,
                        diameter,
                        diameter / 2.0,
                        badge_background(&row.badge).argb(255),
                    );
                    draw_text_center(
                        &graphics,
                        fonts,
                        &formats,
                        &row.detail,
                        8.0,
                        true,
                        badge_text(&row.badge),
                        pad_x,
                        badge_y,
                        diameter,
                        diameter,
                    );
                    let name_x = pad_x + diameter + scaled_pixel(8.0, scale) as f32;
                    draw_text(
                        &graphics,
                        fonts,
                        &formats,
                        &row.text,
                        10.5,
                        true,
                        color,
                        name_x,
                        y,
                        (pad_x + inner - name_x).max(1.0),
                        row_height,
                        false,
                    );
                }
                RowKind::Account => draw_text(
                    &graphics, fonts, &formats, &row.text, 8.5, false, color, pad_x, y, inner, row_height, false,
                ),
                RowKind::Window => {
                    let name_width = (inner - value_width).max(1.0);
                    draw_text(
                        &graphics, fonts, &formats, &row.text, 9.0, false, color, pad_x, y, name_width, row_height, false,
                    );
                    draw_text(
                        &graphics,
                        fonts,
                        &formats,
                        &row.detail,
                        9.0,
                        true,
                        row_color(&row.detail_color, palette),
                        pad_x + name_width,
                        y,
                        value_width,
                        row_height,
                        true,
                    );
                }
                RowKind::Bar => {
                    draw_bar(
                        &graphics,
                        pad_x,
                        y,
                        inner,
                        row_height,
                        row.percent.unwrap_or(0.0),
                        color,
                        palette.track,
                    );
                }
                RowKind::Reset => {
                    draw_text(
                        &graphics, fonts, &formats, &row.text, 8.0, false, color, pad_x, y, inner, row_height, false,
                    );
                    if !row.detail.is_empty() {
                        let used = measure_text_width(&graphics, fonts, &row.text, 8.0, false);
                        draw_text(
                            &graphics,
                            fonts,
                            &formats,
                            &row.detail,
                            8.0,
                            false,
                            row_color(&row.detail_color, palette),
                            pad_x + used,
                            y,
                            (inner - used).max(1.0),
                            row_height,
                            false,
                        );
                    }
                }
                RowKind::Note => draw_text(
                    &graphics, fonts, &formats, &row.text, 8.5, false, color, pad_x, y, inner, row_height, false,
                ),
                RowKind::Empty => draw_text(
                    &graphics, fonts, &formats, &row.text, 9.0, false, color, pad_x, y, inner, row_height, false,
                ),
                RowKind::Separator => {
                    let line_y = y + 0.5;
                    graphics.line(pad_x, line_y, pad_x + inner, line_y, color.argb(255));
                }
                RowKind::Footer => draw_text(
                    &graphics, fonts, &formats, &row.text, 8.0, false, color, pad_x, y, inner, row_height, false,
                ),
                RowKind::Error => draw_text(
                    &graphics, fonts, &formats, &row.text, 8.5, false, color, pad_x, y, inner, row_height, false,
                ),
            }
        }

        // Bordure 1 px de la carte, coins arrondis rayon 16.
        graphics.stroke_rounded(
            0.5,
            0.5,
            width as f32 - 1.0,
            height as f32 - 1.0,
            metrics.radius as f32,
            palette.border.argb(255),
        );
    }
    Some(surface)
}

/// Widget prerendu : nom court, pourcentage et mini-barres par fournisseur.
pub fn render_widget(
    blocks: &[WidgetBlock],
    palette: &hermes_quota_tray::core::theme::Palette,
    scale: f64,
    width: i32,
    height: i32,
    fonts: &mut Fonts,
) -> Option<Bitmap> {
    let metrics = WidgetMetrics::new(scale);
    let bitmap = Bitmap::new(width.max(1), height.max(1), (96.0 * scale) as f32)?;
    {
        let graphics = bitmap.graphics()?;
        graphics.setup(true);
        graphics.clear(palette.background.argb(255));
        let formats = TextFormats::new();

        let top = (((height - metrics.content_height) as f64 / 2.0).floor() as i32).max(0) as f32;
        for (index, block) in blocks.iter().enumerate() {
            let x0 = (index as i32 * metrics.block_width) as f32;
            if index > 0 {
                graphics.line(
                    x0,
                    metrics.edge as f32,
                    x0,
                    height as f32 - metrics.edge as f32,
                    palette.separator.argb(255),
                );
            }
            let pad = metrics.pad as f32;
            draw_text(
                &graphics,
                fonts,
                &formats,
                &block.name,
                8.0,
                true,
                palette.text,
                x0 + pad,
                top,
                metrics.name_width as f32,
                metrics.row_height as f32,
                false,
            );
            draw_text(
                &graphics,
                fonts,
                &formats,
                &block.percent_text,
                8.0,
                false,
                palette.text,
                x0 + pad + metrics.name_width as f32,
                top,
                metrics.value_width as f32,
                metrics.row_height as f32,
                true,
            );
            let mut bar_y = top + metrics.bar_top as f32;
            for bar in &block.bars {
                draw_bar(
                    &graphics,
                    x0 + pad,
                    bar_y,
                    metrics.bar_width as f32,
                    metrics.bar_height as f32,
                    bar.value,
                    band_color(bar.band),
                    palette.bar_track,
                );
                bar_y += (metrics.bar_height + metrics.bar_gap) as f32;
            }
        }
    }
    Some(bitmap)
}

/// Icone de notification : badge arrondi couleur d'etat, chiffres blancs gras
/// ajustes pour tenir. Rendu antialiase sans ClearType (fond transparent).
pub fn render_tray_icon(text: &str, band: Band, size: i32, fonts: &mut Fonts) -> Option<Bitmap> {
    let size = size.clamp(8, 128);
    let bitmap = Bitmap::new(size, size, 96.0)?;
    {
        let graphics = bitmap.graphics()?;
        graphics.setup(false);
        graphics.clear(0);
        let radius = ((size as f32) * 0.26).max(2.0);
        graphics.fill_rounded(0.5, 0.5, size as f32 - 1.0, size as f32 - 1.0, radius, badge_color(band).argb(255));

        // Reduire la police jusqu'a ce que le texte tienne dans le badge.
        let max_width = size as f32 * 0.80;
        let max_height = size as f32 * 0.76;
        let mut font_size = size as f32 * 0.62;
        let mut chosen: Option<f32> = None;
        while font_size >= 5.0 {
            let font = fonts.get(font_size, true, true);
            if !font.is_null() {
                let wide: Vec<u16> = text.encode_utf16().collect();
                let layout = RectF { X: 0.0, Y: 0.0, Width: size as f32, Height: size as f32 };
                let mut bounds = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
                let mut fitted: i32 = 0;
                let mut lines: i32 = 0;
                // SAFETY : police et rectangle valides, mesures ecrites dans `bounds`.
                let status = unsafe {
                    GdipMeasureString(
                        graphics.raw(),
                        wide.as_ptr(),
                        wide.len() as i32,
                        font,
                        &layout,
                        std::ptr::null(),
                        &mut bounds,
                        &mut fitted,
                        &mut lines,
                    )
                };
                if status == STATUS_OK && bounds.Width <= max_width && bounds.Height <= max_height {
                    chosen = Some(font_size);
                    break;
                }
            }
            font_size -= 0.5;
        }
        let font_size = chosen.unwrap_or(5.0);
        let font = fonts.get(font_size, true, true);
        if !font.is_null() {
            let wide: Vec<u16> = text.encode_utf16().collect();
            let rect = RectF { X: 0.0, Y: 0.0, Width: size as f32, Height: size as f32 };
            let formats = TextFormats::new();
            let mut brush: *mut GpSolidFill = std::ptr::null_mut();
            // SAFETY : objets valides ; brush libere apres le dessin.
            unsafe {
                if GdipCreateSolidFill(Rgb::new(255, 255, 255).argb(255), &mut brush) == STATUS_OK {
                    GdipDrawString(
                        graphics.raw(),
                        wide.as_ptr(),
                        wide.len() as i32,
                        font,
                        &rect,
                        formats.left,
                        brush as *mut GpBrush,
                    );
                    GdipDeleteBrush(brush as *mut GpBrush);
                }
            }
        }
    }
    Some(bitmap)
}

/// Dessine un bitmap dans la fenetre, a la position verticale demandee.
pub fn paint_bitmap(hwnd: HWND, bitmap: &Bitmap, offset_y: i32) {
    use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
    let mut paint = PAINTSTRUCT {
        hdc: std::ptr::null_mut(),
        fErase: 0,
        rcPaint: windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 },
        fRestore: 0,
        fIncUpdate: 0,
        rgbReserved: [0; 32],
    };
    // SAFETY : structure de peinture remplie par BeginPaint, liberee par EndPaint.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut paint);
        if !hdc.is_null() {
            bitmap.blit(hdc, 0, -offset_y);
        }
        EndPaint(hwnd, &paint);
    }
}


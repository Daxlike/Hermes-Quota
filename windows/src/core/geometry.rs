//! Geometrie pure : echelle HiDPI, unions de rectangles, placement et ancrage
//! du widget, repere de coordonnees, compteur de visibilite.

/// Rectangle en coordonnees ecran (flottantes pour rester exact au calcul).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn new(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect { left, top, right, bottom }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

/// Mesure logique (96 ppp) vers pixels physiques. Une valeur strictement
/// positive donne au moins 1 pixel : une barre ne disparait jamais.
pub fn scaled_pixel(value: f64, scale: f64) -> i32 {
    let scale = if scale <= 0.0 { 1.0 } else { scale };
    if value <= 0.0 {
        return 0;
    }
    let mut scaled = crate::core::text::round_half_away(value * scale);
    if scaled < 1 {
        scaled = 1;
    }
    scaled as i32
}

/// Union de rectangles. Les rectangles vides sont ignores. Si `bounds` est
/// fourni, seuls ceux qui l'intersectent comptent : c'est ainsi qu'on ecarte
/// une fenetre de barre appartenant a un autre ecran.
pub fn rect_union(rects: &[Option<Rect>], bounds: Option<Rect>) -> Option<Rect> {
    let mut result: Option<Rect> = None;
    for rect in rects.iter().flatten() {
        let rect = *rect;
        if rect.is_empty() {
            continue;
        }
        if let Some(bounds) = bounds {
            if rect.left >= bounds.right
                || rect.right <= bounds.left
                || rect.top >= bounds.bottom
                || rect.bottom <= bounds.top
            {
                continue;
            }
        }
        result = Some(match result {
            None => rect,
            Some(current) => Rect {
                left: current.left.min(rect.left),
                top: current.top.min(rect.top),
                right: current.right.max(rect.right),
                bottom: current.bottom.max(rect.bottom),
            },
        });
    }
    result
}

/// Position du widget dans la barre des taches.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    pub x: i32,
    pub min_x: i32,
    pub max_x: i32,
    pub anchored: bool,
    pub used_fallback: bool,
}

/// Parametres du placement, regroupes pour rester lisible a l'appel.
#[derive(Debug, Clone, Copy)]
pub struct PlacementParams {
    pub bar_left: f64,
    pub bar_right: f64,
    pub widget_width: f64,
    pub scale: f64,
    pub notify_rect: Option<Rect>,
    pub manual_x: Option<f64>,
    pub gap_logical: f64,
    pub inset_logical: f64,
    pub reserve_logical: f64,
}

impl Default for PlacementParams {
    fn default() -> Self {
        PlacementParams {
            bar_left: 0.0,
            bar_right: 0.0,
            widget_width: 1.0,
            scale: 1.0,
            notify_rect: None,
            manual_x: None,
            gap_logical: 6.0,
            inset_logical: 4.0,
            reserve_logical: 220.0,
        }
    }
}

/// Sans position manuelle, le bord droit du widget se pose a
/// `gap_logical * echelle` a gauche de la zone de notification. Une position
/// manuelle est conservee mais toujours bornee : jamais a gauche du bord de la
/// barre, jamais sur la zone de notification.
pub fn widget_placement(params: &PlacementParams) -> Placement {
    let scale = if params.scale <= 0.0 { 1.0 } else { params.scale };
    let width = if params.widget_width < 1.0 { 1.0 } else { params.widget_width };

    let inset = f64::from(scaled_pixel(params.inset_logical, scale));
    let gap = f64::from(scaled_pixel(params.gap_logical, scale));

    let min_x = params.bar_left + inset;
    let hard_max = params.bar_right - inset - width;

    let notify_left = params.notify_rect.and_then(|rect| {
        if rect.right > rect.left {
            Some(rect.left)
        } else {
            None
        }
    });

    let (anchored, used_fallback, mut max_x) = match notify_left {
        Some(left) => (true, false, left - gap - width),
        None => {
            let reserve = f64::from(scaled_pixel(params.reserve_logical, scale));
            (false, true, params.bar_right - reserve - width)
        }
    };

    if max_x > hard_max {
        max_x = hard_max;
    }
    if max_x < min_x {
        max_x = min_x;
    }

    let mut x = params.manual_x.unwrap_or(max_x);
    if x < min_x {
        x = min_x;
    }
    if x > max_x {
        x = max_x;
    }

    Placement {
        x: crate::core::text::round_half_away(x) as i32,
        min_x: crate::core::text::round_half_away(min_x) as i32,
        max_x: crate::core::text::round_half_away(max_x) as i32,
        anchored,
        used_fallback,
    }
}

/// Deux rectangles sont-ils egaux a `tolerance` pixels pres sur les quatre bords ?
pub fn rect_close(a: Option<Rect>, b: Option<Rect>, tolerance: f64) -> bool {
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        _ => return false,
    };
    let tolerance = if tolerance < 0.0 { 0.0 } else { tolerance };
    (a.left - b.left).abs() <= tolerance
        && (a.top - b.top).abs() <= tolerance
        && (a.right - b.right).abs() <= tolerance
        && (a.bottom - b.bottom).abs() <= tolerance
}

/// Point central d'un rectangle, arrondi vers le bas.
pub fn rect_center(rect: Option<Rect>) -> Option<(i32, i32)> {
    let rect = rect?;
    Some((
        ((rect.left + rect.right) / 2.0).floor() as i32,
        ((rect.top + rect.bottom) / 2.0).floor() as i32,
    ))
}

/// Repere dans lequel `Shell_TrayWnd` a interprete une position de widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachMode {
    Screen,
    Client,
}

impl AttachMode {
    pub fn key(self) -> &'static str {
        match self {
            AttachMode::Screen => "ecran",
            AttachMode::Client => "client",
        }
    }
}

/// `Screen` si le placement en coordonnees ecran a donne le rectangle voulu,
/// `Client` si c'est le placement client, `None` sinon (repli overlay).
pub fn resolve_attach_coordinate_mode(
    wanted: Option<Rect>,
    screen_rect: Option<Rect>,
    client_rect: Option<Rect>,
    tolerance: f64,
) -> Option<AttachMode> {
    wanted?;
    if rect_close(wanted, screen_rect, tolerance) {
        return Some(AttachMode::Screen);
    }
    if rect_close(wanted, client_rect, tolerance) {
        return Some(AttachMode::Client);
    }
    None
}

/// Compteur d'echecs consecutifs de la verification de visibilite.
pub fn visibility_failure_state(count: i32, visible: bool, threshold: i32) -> (i32, bool) {
    let threshold = if threshold < 1 { 1 } else { threshold };
    let count = if count < 0 { 0 } else { count };
    let next = if visible { 0 } else { count + 1 };
    (next, next >= threshold)
}

/// La barre des taches est-elle masquee (masquage automatique) ? Son rectangle
/// n'est alors plus entierement dans l'ecran.
pub fn taskbar_hidden(bar: Option<Rect>, screen: Option<Rect>, tolerance: f64) -> bool {
    let (bar, screen) = match (bar, screen) {
        (Some(bar), Some(screen)) => (bar, screen),
        _ => return true,
    };
    let tolerance = if tolerance < 0.0 { 0.0 } else { tolerance };
    if bar.is_empty() {
        return true;
    }
    if bar.left < screen.left - tolerance {
        return true;
    }
    if bar.top < screen.top - tolerance {
        return true;
    }
    if bar.right > screen.right + tolerance {
        return true;
    }
    if bar.bottom > screen.bottom + tolerance {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect::new(left, top, right, bottom)
    }

    #[test]
    fn echelle() {
        assert_eq!(scaled_pixel(6.0, 1.0), 6);
        assert_eq!(scaled_pixel(90.0, 1.0), 90);
        assert_eq!(scaled_pixel(380.0, 1.0), 380);
        assert_eq!(scaled_pixel(6.0, 1.25), 8);
        assert_eq!(scaled_pixel(90.0, 1.25), 113);
        assert_eq!(scaled_pixel(4.0, 1.25), 5);
        assert_eq!(scaled_pixel(16.0, 1.25), 20);
        assert_eq!(scaled_pixel(6.0, 1.5), 9);
        assert_eq!(scaled_pixel(90.0, 1.5), 135);
        assert_eq!(scaled_pixel(1.0, 1.5), 2);
        assert_eq!(scaled_pixel(2.0, 1.5), 3);
        assert_eq!(scaled_pixel(6.0, 2.0), 12);
        assert_eq!(scaled_pixel(90.0, 2.0), 180);
        assert_eq!(scaled_pixel(16.0, 2.0), 32);
        assert_eq!(scaled_pixel(0.0, 1.5), 0);
        assert_eq!(scaled_pixel(-5.0, 1.5), 0);
        assert_eq!(scaled_pixel(1.0, 0.4), 1);
        assert_eq!(scaled_pixel(5.0, 0.0), 5);
        assert_eq!(scaled_pixel(6.6, 1.0), 7);
    }

    #[test]
    fn union() {
        let a = rect(1700.0, 1040.0, 1920.0, 1080.0);
        let b = rect(1600.0, 1040.0, 1700.0, 1080.0);
        let far = rect(-300.0, 0.0, -100.0, 40.0);
        let bar = rect(0.0, 1040.0, 1920.0, 1080.0);

        let union = rect_union(&[Some(a), Some(b)], None).unwrap();
        assert_eq!(union.left, 1600.0);
        assert_eq!(union.right, 1920.0);
        assert_eq!(union.width(), 320.0);

        let filtered = rect_union(&[Some(a), Some(b), Some(far)], Some(bar)).unwrap();
        assert_eq!(filtered.left, 1600.0);
        assert_eq!(filtered.width(), 320.0);

        assert!(rect_union(&[], None).is_none());
        assert!(rect_union(&[None], None).is_none());
        assert!(rect_union(&[Some(rect(10.0, 10.0, 10.0, 40.0))], None).is_none());
        assert!(rect_union(&[Some(far)], Some(bar)).is_none());
    }

    #[test]
    fn placement_ancre() {
        let notify = Some(rect(1700.0, 1040.0, 1920.0, 1080.0));
        let place = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            notify_rect: notify,
            ..Default::default()
        });
        assert_eq!(place.x, 1594);
        assert!(place.anchored);
        assert!(!place.used_fallback);

        let place15 = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            scale: 1.5,
            notify_rect: notify,
            ..Default::default()
        });
        assert_eq!(place15.x, 1591);
        assert_eq!(place15.min_x, 6);

        let overlap = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            notify_rect: notify,
            manual_x: Some(1650.0),
            ..Default::default()
        });
        assert_eq!(overlap.x, 1594);

        let left = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            notify_rect: notify,
            manual_x: Some(-40.0),
            ..Default::default()
        });
        assert_eq!(left.x, 4);

        let kept = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            notify_rect: notify,
            manual_x: Some(900.0),
            ..Default::default()
        });
        assert_eq!(kept.x, 900);
    }

    #[test]
    fn placement_repli() {
        let fallback = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            ..Default::default()
        });
        assert_eq!(fallback.x, 1600);
        assert!(fallback.used_fallback);
        assert!(!fallback.anchored);

        let fallback15 = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            scale: 1.5,
            ..Default::default()
        });
        assert_eq!(fallback15.x, 1490);
        assert_eq!(fallback15.min_x, 6);
    }

    #[test]
    fn placement_barre_etroite() {
        let tight = widget_placement(&PlacementParams {
            bar_right: 300.0,
            widget_width: 250.0,
            notify_rect: Some(rect(200.0, 0.0, 300.0, 40.0)),
            ..Default::default()
        });
        assert_eq!(tight.x, 4);
        assert_eq!(tight.max_x, 4);

        let invalid = widget_placement(&PlacementParams {
            bar_right: 1920.0,
            widget_width: 100.0,
            notify_rect: Some(rect(1700.0, 0.0, 1700.0, 40.0)),
            ..Default::default()
        });
        assert!(invalid.used_fallback);
        assert_eq!(invalid.x, 1600);
    }

    #[test]
    fn rectangles_proches() {
        let want = Some(rect(100.0, 1000.0, 460.0, 1036.0));
        let close = Some(rect(101.0, 999.0, 461.0, 1037.0));
        let shift = Some(rect(103.0, 1000.0, 463.0, 1036.0));
        let far = Some(rect(140.0, 1000.0, 500.0, 1036.0));

        assert!(rect_close(want, close, 2.0));
        assert!(!rect_close(want, shift, 2.0));
        assert!(rect_close(want, shift, 3.0));
        assert!(!rect_close(want, far, 2.0));
        assert!(!rect_close(want, None, 2.0));
        assert!(!rect_close(None, want, 2.0));
    }

    #[test]
    fn repere_et_centre() {
        let want = Some(rect(100.0, 1000.0, 460.0, 1036.0));
        let close = Some(rect(101.0, 999.0, 461.0, 1037.0));
        let far = Some(rect(140.0, 1000.0, 500.0, 1036.0));
        assert_eq!(resolve_attach_coordinate_mode(want, close, far, 2.0), Some(AttachMode::Screen));
        assert_eq!(resolve_attach_coordinate_mode(want, far, close, 2.0), Some(AttachMode::Client));
        assert_eq!(resolve_attach_coordinate_mode(want, far, far, 2.0), None);
        assert_eq!(resolve_attach_coordinate_mode(None, close, close, 2.0), None);
        assert_eq!(resolve_attach_coordinate_mode(want, None, None, 2.0), None);
        assert_eq!(resolve_attach_coordinate_mode(want, close, close, 2.0), Some(AttachMode::Screen));

        assert_eq!(rect_center(want), Some((280, 1018)));
        assert_eq!(rect_center(Some(rect(0.0, 0.0, 101.0, 41.0))), Some((50, 20)));
        assert_eq!(rect_center(Some(rect(-100.0, -40.0, -60.0, 0.0))), Some((-80, -20)));
        assert_eq!(rect_center(None), None);
    }

    #[test]
    fn visibilite() {
        assert_eq!(visibility_failure_state(0, false, 2), (1, false));
        assert_eq!(visibility_failure_state(1, false, 2), (2, true));
        assert_eq!(visibility_failure_state(2, true, 2), (0, false));
        assert_eq!(visibility_failure_state(-4, false, 2), (1, false));
        assert_eq!(visibility_failure_state(1, false, 3), (2, false));
        assert_eq!(visibility_failure_state(2, false, 3), (3, true));
        assert_eq!(visibility_failure_state(0, false, 0), (1, true));
    }

    #[test]
    fn barre_masquee() {
        let screen = Some(rect(0.0, 0.0, 2560.0, 1440.0));
        let normal = Some(rect(0.0, 1400.0, 2560.0, 1440.0));
        let visible2 = Some(rect(0.0, 1438.0, 2560.0, 1441.0));
        let slid = Some(rect(0.0, 1440.0, 2560.0, 1480.0));
        let left_out = Some(rect(-40.0, 1400.0, 2500.0, 1440.0));

        assert!(!taskbar_hidden(normal, screen, 2.0));
        assert!(taskbar_hidden(slid, screen, 2.0));
        assert!(!taskbar_hidden(visible2, screen, 2.0));
        assert!(taskbar_hidden(visible2, screen, 0.0));
        assert!(taskbar_hidden(left_out, screen, 2.0));
        assert!(taskbar_hidden(None, screen, 2.0));
        assert!(taskbar_hidden(normal, None, 2.0));
        assert!(taskbar_hidden(Some(rect(10.0, 1400.0, 10.0, 1440.0)), screen, 2.0));
        assert!(!taskbar_hidden(screen, screen, 2.0));
    }
}

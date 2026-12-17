//! Palettes clair/sombre et couleurs d'etat, reprises de la version 1.3.0.

use crate::core::model::Band;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// Couleur ARGB 32 bits pour GDI+ (`ARGB(alpha, r, g, b)`).
    pub fn argb(self, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub name: &'static str,
    pub background: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    pub text_faint: Rgb,
    pub accent: Rgb,
    pub pace: Rgb,
    pub error: Rgb,
    pub border: Rgb,
    pub separator: Rgb,
    pub bar_track: Rgb,
}

/// Palette de l'interface pour le theme demande.
pub fn palette(light: bool) -> Palette {
    if light {
        Palette {
            name: "clair",
            background: Rgb::new(243, 243, 243),
            text: Rgb::new(20, 20, 20),
            text_muted: Rgb::new(96, 96, 102),
            text_faint: Rgb::new(118, 118, 124),
            accent: Rgb::new(28, 88, 172),
            pace: Rgb::new(20, 100, 172),
            error: Rgb::new(176, 58, 10),
            border: Rgb::new(208, 208, 212),
            separator: Rgb::new(218, 218, 222),
            bar_track: Rgb::new(212, 212, 216),
        }
    } else {
        Palette {
            name: "sombre",
            background: Rgb::new(32, 32, 32),
            text: Rgb::new(240, 240, 240),
            text_muted: Rgb::new(152, 152, 158),
            text_faint: Rgb::new(138, 138, 144),
            accent: Rgb::new(178, 204, 255),
            pace: Rgb::new(132, 168, 220),
            error: Rgb::new(255, 150, 90),
            border: Rgb::new(72, 72, 78),
            separator: Rgb::new(70, 70, 76),
            bar_track: Rgb::new(62, 62, 68),
        }
    }
}

/// Palette du panneau redessine (maquette 2.2.0). Le widget et le menu gardent
/// `palette` : seuls les tons du panneau changent.
#[derive(Debug, Clone, Copy)]
pub struct PanelPalette {
    pub name: &'static str,
    pub card: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub secondary: Rgb,
    pub faint: Rgb,
    pub track: Rgb,
    pub separator: Rgb,
    pub green: Rgb,
    pub orange: Rgb,
    pub red: Rgb,
    pub error: Rgb,
}

pub fn panel_palette(light: bool) -> PanelPalette {
    if light {
        PanelPalette {
            name: "clair",
            card: Rgb::new(255, 255, 255),
            border: Rgb::new(226, 229, 234),
            text: Rgb::new(17, 19, 24),
            secondary: Rgb::new(75, 82, 96),
            faint: Rgb::new(123, 129, 139),
            track: Rgb::new(229, 231, 235),
            separator: Rgb::new(229, 231, 235),
            green: Rgb::new(5, 150, 105),
            orange: Rgb::new(217, 119, 6),
            red: Rgb::new(220, 38, 38),
            error: Rgb::new(220, 38, 38),
        }
    } else {
        PanelPalette {
            name: "sombre",
            card: Rgb::new(21, 23, 28),
            border: Rgb::new(42, 46, 54),
            text: Rgb::new(244, 246, 248),
            secondary: Rgb::new(183, 189, 199),
            faint: Rgb::new(123, 129, 139),
            track: Rgb::new(42, 46, 54),
            separator: Rgb::new(42, 46, 54),
            green: Rgb::new(52, 211, 153),
            orange: Rgb::new(245, 158, 11),
            red: Rgb::new(248, 113, 113),
            error: Rgb::new(248, 113, 113),
        }
    }
}

/// Couleur de la pastille d'un fournisseur, par cle symbolique.
pub fn badge_background(key: &str) -> Rgb {
    match key {
        "claude" => Rgb::new(217, 119, 87),
        "chatgpt" => Rgb::new(16, 163, 127),
        "ollama" => Rgb::new(229, 231, 235),
        _ => Rgb::new(107, 114, 128),
    }
}

/// Couleur de l'initiale : foncee sur la pastille claire d'Ollama, blanche sinon.
pub fn badge_text(key: &str) -> Rgb {
    if key == "ollama" {
        Rgb::new(21, 23, 28)
    } else {
        Rgb::new(255, 255, 255)
    }
}

/// Couleur d'etat d'un quota.
pub fn band_color(band: Band) -> Rgb {
    match band {
        Band::Green => Rgb::new(104, 200, 110),
        Band::Orange => Rgb::new(255, 170, 64),
        Band::Red => Rgb::new(255, 96, 96),
        Band::Grey => Rgb::new(168, 168, 174),
    }
}

/// Teinte du badge de l'icone : meme couleur d'etat, legerement assombrie pour
/// que les chiffres blancs restent lisibles.
pub fn badge_color(band: Band) -> Rgb {
    let base = band_color(band);
    let factor = 0.82;
    Rgb::new(
        (base.r as f64 * factor).round() as u8,
        (base.g as f64 * factor).round() as u8,
        (base.b as f64 * factor).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes() {
        assert_eq!(palette(false).name, "sombre");
        assert_eq!(palette(true).name, "clair");
        assert_eq!(palette(false).background, Rgb::new(32, 32, 32));
        assert_eq!(palette(true).background, Rgb::new(243, 243, 243));
        assert_eq!(palette(false).text, Rgb::new(240, 240, 240));
        assert_eq!(palette(true).accent, Rgb::new(28, 88, 172));
    }

    #[test]
    fn palette_du_panneau() {
        let dark = panel_palette(false);
        assert_eq!(dark.card, Rgb::new(21, 23, 28));
        assert_eq!(dark.border, Rgb::new(42, 46, 54));
        assert_eq!(dark.text, Rgb::new(244, 246, 248));
        assert_eq!(dark.secondary, Rgb::new(183, 189, 199));
        assert_eq!(dark.faint, Rgb::new(123, 129, 139));
        assert_eq!(dark.track, Rgb::new(42, 46, 54));
        assert_eq!(dark.separator, Rgb::new(42, 46, 54));
        assert_eq!(dark.green, Rgb::new(52, 211, 153));
        assert_eq!(dark.orange, Rgb::new(245, 158, 11));
        assert_eq!(dark.red, Rgb::new(248, 113, 113));

        let light = panel_palette(true);
        assert_eq!(light.card, Rgb::new(255, 255, 255));
        assert_eq!(light.border, Rgb::new(226, 229, 234));
        assert_eq!(light.text, Rgb::new(17, 19, 24));
        assert_eq!(light.secondary, Rgb::new(75, 82, 96));
        assert_eq!(light.track, Rgb::new(229, 231, 235));
        assert_eq!(light.green, Rgb::new(5, 150, 105));
        assert_eq!(light.orange, Rgb::new(217, 119, 6));
        assert_eq!(light.red, Rgb::new(220, 38, 38));
    }

    #[test]
    fn pastilles_des_fournisseurs() {
        assert_eq!(badge_background("claude"), Rgb::new(217, 119, 87));
        assert_eq!(badge_background("chatgpt"), Rgb::new(16, 163, 127));
        assert_eq!(badge_background("ollama"), Rgb::new(229, 231, 235));
        assert_eq!(badge_background("other"), Rgb::new(107, 114, 128));
        assert_eq!(badge_text("ollama"), Rgb::new(21, 23, 28));
        assert_eq!(badge_text("claude"), Rgb::new(255, 255, 255));
    }

    #[test]
    fn couleurs_d_etat() {
        assert_eq!(band_color(Band::Green), Rgb::new(104, 200, 110));
        assert_eq!(band_color(Band::Orange), Rgb::new(255, 170, 64));
        assert_eq!(band_color(Band::Red), Rgb::new(255, 96, 96));
        assert_eq!(band_color(Band::Grey), Rgb::new(168, 168, 174));
        assert_eq!(badge_color(Band::Green), Rgb::new(85, 164, 90));
        assert_eq!(badge_color(Band::Grey), Rgb::new(138, 138, 143));
        assert_eq!(Rgb::new(1, 2, 3).argb(255), 0xFF01_0203);
    }
}

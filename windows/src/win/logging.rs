//! Journal `%APPDATA%\HermesQuotaTray\log.txt`, plafonne a ~200 Ko.
//! Jamais de jeton ni de corps HTTP : uniquement des etats et des codes.

use std::fs::{metadata, read_to_string, OpenOptions};
use std::io::Write;

use crate::win::api;

const MAX_BYTES: u64 = 200_000;

/// Ecrit une ligne horodatee. Toute erreur d'ecriture est ignoree.
pub fn write(message: &str) {
    let path = api::log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(info) = metadata(&path) {
        if info.len() > MAX_BYTES {
            rotate(&path);
        }
    }
    let stamp = local_stamp();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{stamp}  {message}");
    }
}

fn rotate(path: &std::path::Path) {
    if let Ok(text) = read_to_string(path) {
        let lines: Vec<&str> = text.lines().collect();
        let keep = lines.len().saturating_sub(400);
        let tail = lines[keep..].join("\r\n");
        let _ = std::fs::write(path, tail);
    }
}

/// Horodatage local `yyyy-MM-dd HH:mm:ss`, comme la version 1.3.0.
fn local_stamp() -> String {
    let now = api::now_timestamp();
    let offset = api::local_offset_seconds(now);
    let fields = hermes_quota_tray::core::time::local_fields(now, offset);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        fields.year, fields.month, fields.day, fields.hour, fields.minute, fields.second
    )
}

/// Ligne de demarrage : version, base, rafraichissement, DPI, echelle, theme.
pub fn startup_line(base_url: &str, refresh_minutes: u32, scale: f64, theme: &str, widget_line: &str) {
    let scale_text = format!("{scale:.2}");
    write(&format!(
        "demarrage, version={}, base={}, refresh={} min, dpi=per-monitor-v2, echelle={}, theme={}{}",
        api::APP_VERSION,
        base_url,
        refresh_minutes,
        scale_text,
        theme,
        widget_line
    ));
}

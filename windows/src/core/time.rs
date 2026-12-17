//! Horodatages : analyse ISO 8601 et arithmetique de calendrier, sans dependance.
//!
//! Le fuseau local n'est jamais suppose : l'appelant fournit le decalage (en
//! secondes) de la zone locale a l'instant considere, ce qui garde ce module
//! pur et testable sur Linux.

/// Instant absolu, en secondes depuis l'epoque Unix (UTC).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Timestamp {
    pub secs: f64,
}

impl Timestamp {
    pub fn from_secs(secs: f64) -> Self {
        Timestamp { secs }
    }

    pub fn add_hours(self, hours: f64) -> Self {
        Timestamp { secs: self.secs + hours * 3600.0 }
    }

    /// Duree en heures entre `self` et `other` (negatif si `other` est avant).
    pub fn hours_until(self, other: Timestamp) -> f64 {
        (other.secs - self.secs) / 3600.0
    }

    pub fn seconds_until(self, other: Timestamp) -> f64 {
        other.secs - self.secs
    }
}

/// Jours depuis l'epoque pour une date civile (algorithme de Howard Hinnant).
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // 0..399
    let mp = (month + 9) % 12; // mars = 0
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Date civile (annee, mois, jour) a partir des jours depuis l'epoque.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097; // 0..146096
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // 0..399
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Decoupe un instant en champs de calendrier locaux, avec un decalage donne.
pub struct LocalFields {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
}

pub fn local_fields(ts: Timestamp, offset_seconds: i64) -> LocalFields {
    let total = ts.secs.floor() as i64 + offset_seconds;
    let days = total.div_euclid(86400);
    let rem = total.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    LocalFields {
        year,
        month,
        day,
        hour: rem / 3600,
        minute: (rem % 3600) / 60,
        second: rem % 60,
    }
}

/// Analyse une date ISO 8601 (RFC 3339 tolere). Sans decalage : UTC, comme
/// `DateTimeStyles.AssumeUniversal` dans la version PowerShell.
pub fn parse_iso8601(text: &str) -> Option<Timestamp> {
    let raw = text.trim();
    if raw.is_empty() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut index = 0usize;

    fn digits(bytes: &[u8], index: &mut usize, count: usize) -> Option<i64> {
        if *index + count > bytes.len() {
            return None;
        }
        let mut value = 0i64;
        for _ in 0..count {
            let c = bytes[*index];
            if !c.is_ascii_digit() {
                return None;
            }
            value = value * 10 + (c - b'0') as i64;
            *index += 1;
        }
        Some(value)
    }

    let year = digits(bytes, &mut index, 4)?;
    // Separateur de date : '-' attendu, tolerant a '/' comme DateTimeOffset.
    if index < bytes.len() && (bytes[index] == b'-' || bytes[index] == b'/') {
        index += 1;
    } else {
        return None;
    }
    let month = digits(bytes, &mut index, 2)?;
    if index < bytes.len() && (bytes[index] == b'-' || bytes[index] == b'/') {
        index += 1;
    } else {
        return None;
    }
    let day = digits(bytes, &mut index, 2)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut fraction = 0f64;
    let mut offset = 0i64;

    if index < bytes.len() && (bytes[index] == b'T' || bytes[index] == b't' || bytes[index] == b' ') {
        index += 1;
        hour = digits(bytes, &mut index, 2)?;
        if index >= bytes.len() || bytes[index] != b':' {
            return None;
        }
        index += 1;
        minute = digits(bytes, &mut index, 2)?;
        if index < bytes.len() && bytes[index] == b':' {
            index += 1;
            second = digits(bytes, &mut index, 2)?;
            if index < bytes.len() && bytes[index] == b'.' {
                index += 1;
                let start = index;
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    index += 1;
                }
                if index > start {
                    let text = &raw[start..index];
                    fraction = format!("0.{text}").parse::<f64>().unwrap_or(0.0);
                }
            }
        }
        if hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        if index < bytes.len() {
            match bytes[index] {
                b'Z' | b'z' => {
                    index += 1;
                }
                b'+' | b'-' => {
                    let sign = if bytes[index] == b'-' { -1 } else { 1 };
                    index += 1;
                    let oh = digits(bytes, &mut index, 2)?;
                    if index < bytes.len() && bytes[index] == b':' {
                        index += 1;
                    }
                    let om = if index + 2 <= bytes.len() { digits(bytes, &mut index, 2).unwrap_or(0) } else { 0 };
                    offset = sign * (oh * 3600 + om * 60);
                }
                _ => return None,
            }
        }
    }
    if index != bytes.len() {
        return None;
    }

    let days = days_from_civil(year, month, day);
    let secs = days as f64 * 86400.0
        + (hour * 3600 + minute * 60 + second) as f64
        + fraction
        - offset as f64;
    Some(Timestamp { secs })
}

/// `HH:mm` en heure locale.
pub fn format_hhmm(ts: Timestamp, offset_seconds: i64) -> String {
    let f = local_fields(ts, offset_seconds);
    format!("{:02}:{:02}", f.hour, f.minute)
}

/// `dd/MM` en heure locale.
pub fn format_ddmm(ts: Timestamp, offset_seconds: i64) -> String {
    let f = local_fields(ts, offset_seconds);
    format!("{:02}/{:02}", f.day, f.month)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyse_avec_decalage() {
        let ts = parse_iso8601("2026-11-17T22:10:00.309447+00:00").unwrap();
        let reference = parse_iso8601("2026-11-17T22:10:00Z").unwrap();
        assert!((ts.secs - reference.secs - 0.309447).abs() < 0.001, "{}", ts.secs);
        let local = local_fields(ts, 0);
        assert_eq!((local.year, local.month, local.day), (2026, 11, 17));
        assert_eq!((local.hour, local.minute), (22, 10));
    }

    #[test]
    fn analyse_sans_decalage() {
        let ts = parse_iso8601("2026-11-17T12:00:00").unwrap();
        let local = local_fields(ts, 0);
        assert_eq!((local.hour, local.minute), (12, 0));
    }

    #[test]
    fn decalage_positif() {
        // 14:00+02:00 = 12:00 UTC
        let a = parse_iso8601("2026-11-17T14:00:00+02:00").unwrap();
        let b = parse_iso8601("2026-11-17T12:00:00Z").unwrap();
        assert!((a.secs - b.secs).abs() < 0.001);
    }

    #[test]
    fn refus_des_textes_invalides() {
        assert!(parse_iso8601("").is_none());
        assert!(parse_iso8601("beaucoup").is_none());
        assert!(parse_iso8601("2026-13-01T00:00:00Z").is_none());
        assert!(parse_iso8601("2026-11-17T25:00:00Z").is_none());
    }

    #[test]
    fn calendrier_aller_retour() {
        for days in [-1000i64, 0, 19000, 20700, 100000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn formatage_local() {
        let ts = parse_iso8601("2026-11-24T10:00:00Z").unwrap();
        assert_eq!(format_ddmm(ts, 0), "24/11");
        assert_eq!(format_hhmm(ts, 0), "10:00");
        // Paris en hiver : UTC+1.
        assert_eq!(format_hhmm(ts, 3600), "11:00");
        assert_eq!(format_ddmm(parse_iso8601("2026-11-24T23:30:00Z").unwrap(), 3600), "25/11");
    }
}

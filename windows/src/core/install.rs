//! Decision d'installation : l'exe lance depuis le dossier extrait du ZIP doit
//! se copier dans `%LOCALAPPDATA%\Programs\HermesQuotaTray` puis s'y relancer,
//! pour que le dossier extrait ne reste plus verrouille.
//!
//! Pur : aucune dependance Windows, testable sur Linux.

/// Normalise un chemin Windows pour comparaison : barres obliques uniformes,
/// minuscules (Windows n'est pas sensible a la casse) et barre finale retiree.
pub fn normalize_windows_path(path: &str) -> String {
    let uniform = path.trim().replace('/', "\\");
    // Prefixe UNC (`\\serveur`) conserve tel quel ; barres multiples reduites ailleurs.
    let (head, tail) = match uniform.strip_prefix("\\\\") {
        Some(rest) => ("\\\\".to_string(), rest.to_string()),
        None => (String::new(), uniform),
    };
    let mut tail = tail;
    while tail.contains("\\\\") {
        tail = tail.replace("\\\\", "\\");
    }
    let mut text = head + &tail;
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    text.to_lowercase()
}

/// Vrai si l'exe courant est deja a l'emplacement d'installation.
pub fn same_location(current_exe: &str, install_exe: &str) -> bool {
    normalize_windows_path(current_exe) == normalize_windows_path(install_exe)
}

/// Vrai si l'exe doit s'installer (copie puis relance).
pub fn should_install(current_exe: &str, install_exe: &str) -> bool {
    !same_location(current_exe, install_exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALL: &str = r"C:\Users\Alice\AppData\Local\Programs\HermesQuotaTray\HermesQuotaTray.exe";

    #[test]
    fn dossier_extrait_installe() {
        let zip = r"C:\Users\Alice\Downloads\HermesQuotaTray-2.2.0\HermesQuotaTray.exe";
        assert!(should_install(zip, INSTALL));
        assert!(!same_location(zip, INSTALL));
    }

    #[test]
    fn emplacement_installe_ne_recopie_pas() {
        assert!(!should_install(INSTALL, INSTALL));
        // Casse et separateurs differents : meme emplacement.
        assert!(!should_install(
            r"c:/users/alice/appdata/local/programs/hermesquotatray/HermesQuotaTray.exe",
            INSTALL
        ));
        assert!(!should_install(
            r"C:\Users\Alice\AppData\Local\Programs\HermesQuotaTray\\HermesQuotaTray.exe",
            INSTALL
        ));
        // Chemin court ou autre profil : emplacement different.
        assert!(should_install(
            r"C:\Users\Alice\AppData\Local\Programs\HermesQuotaTray\hermes.exe",
            INSTALL
        ));
        assert!(should_install(r"D:\Tools\HermesQuotaTray.exe", INSTALL));
    }

    #[test]
    fn normalisation() {
        assert_eq!(normalize_windows_path(" C:/Temp/X.EXE "), r"c:\temp\x.exe");
        assert_eq!(normalize_windows_path(r"C:\Temp\\X.EXE"), r"c:\temp\x.exe");
        assert_eq!(normalize_windows_path("C:\\"), "c:\\");
        assert_eq!(normalize_windows_path(r"\\Server\Share\X.exe"), r"\\server\share\x.exe");
        assert_eq!(normalize_windows_path("C:/Temp/"), r"c:\temp");
    }
}

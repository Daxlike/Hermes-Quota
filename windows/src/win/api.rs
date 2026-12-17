//! Petits utilitaires Win32 : chaines, temps local, registre, DPAPI, chemins,
//! ouverture du navigateur. Aucune logique metier ici.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_ALREADY_EXISTS, RECT, HANDLE};
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
};
use windows_sys::Win32::Storage::FileSystem::{DeleteFileW, MoveFileExW, MOVEFILE_REPLACE_EXISTING};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONERROR, MB_OK, SW_SHOWNORMAL,
};

use hermes_quota_tray::core::geometry::Rect;
use hermes_quota_tray::core::time::{days_from_civil, Timestamp};

use crate::win::logging;

pub const APP_TITLE: &str = "Hermes Quota Tray";
pub const APP_VERSION: &str = "2.3.0";
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "Hermes Quota Tray";
pub const MUTEX_NAME: &str = "Local\\HermesQuotaTray";

/// Chaine UTF-16 terminee par zero, pour les API `W`.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Rectangle Win32 vers rectangle de la logique pure.
pub fn rect_from_win32(rect: RECT) -> Rect {
    Rect::new(rect.left as f64, rect.top as f64, rect.right as f64, rect.bottom as f64)
}

/// Instant courant, en secondes depuis l'epoque Unix.
pub fn now_epoch() -> f64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(delta) => delta.as_secs_f64(),
        Err(_) => 0.0,
    }
}

pub fn now_timestamp() -> Timestamp {
    Timestamp::from_secs(now_epoch())
}

fn systemtime_from_epoch(ts: Timestamp) -> windows_sys::Win32::Foundation::SYSTEMTIME {
    let secs = ts.secs.floor() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (year, month, day) = hermes_quota_tray::core::time::civil_from_days(days);
    windows_sys::Win32::Foundation::SYSTEMTIME {
        wYear: year as u16,
        wMonth: month as u16,
        wDayOfWeek: 0,
        wDay: day as u16,
        wHour: (rem / 3600) as u16,
        wMinute: ((rem % 3600) / 60) as u16,
        wSecond: (rem % 60) as u16,
        wMilliseconds: 0,
    }
}

/// Decalage de la zone locale a cet instant precis (heure d'ete comprise).
///
/// L'API Windows donne l'heure locale directe ; l'ecart entre les deux est le
/// decalage, que la logique pure applique ensuite pour formater les dates.
pub fn local_offset_seconds(ts: Timestamp) -> i64 {
    let utc = systemtime_from_epoch(ts);
    let mut local = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY : deux structures SYSTEMTIME valides, pointeurs non nuls.
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) };
    if ok == 0 {
        return 0;
    }
    let local_secs = days_from_civil(local.wYear as i64, local.wMonth as i64, local.wDay as i64)
        * 86400
        + local.wHour as i64 * 3600
        + local.wMinute as i64 * 60
        + local.wSecond as i64;
    local_secs - ts.secs.floor() as i64
}

/// Facteur d'echelle du systeme (96 ppp = 1.0).
pub fn dpi_scale() -> f64 {
    // SAFETY : appel sans parametre, valeur de retour bornee ci-dessous.
    let dpi = unsafe { GetDpiForSystem() } as f64;
    let dpi = dpi.clamp(96.0, 480.0);
    dpi / 96.0
}

/// Theme clair du systeme. Toute erreur donne sombre, comme en 1.3.0.
pub fn system_uses_light_theme() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY : tampon de taille annoncee, pointeurs valides pendant l'appel.
    // La valeur est un REG_DWORD (0 ou 1), pas une chaine.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut core::ffi::c_void,
            &mut size,
        )
    };
    if status != 0 {
        return false;
    }
    data == 1
}

/// Menus contextuels clairs ou sombres comme ceux de Windows 11.
/// API non documentee mais stable depuis Windows 10 1903 et utilisee par l'Explorateur :
/// uxtheme ordinal 135 `SetPreferredAppMode` (2 = sombre force, 3 = clair force) puis
/// ordinal 136 `FlushMenuThemes`. Sans effet (et sans erreur) si elles sont absentes.
pub fn set_menu_theme(light: bool) {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let name = wide("uxtheme.dll");
    // SAFETY : nom de DLL systeme valide ; les ordinaux sont passes comme pointeurs
    // (MAKEINTRESOURCEA) ; signatures conformes a l'usage connu de ces fonctions.
    unsafe {
        let module = LoadLibraryW(name.as_ptr());
        if module.is_null() {
            return;
        }
        if let Some(set_mode) = GetProcAddress(module, 135usize as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(if light { 3 } else { 2 });
        }
        if let Some(flush) = GetProcAddress(module, 136usize as *const u8) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

/// Ouvre une URL (ou un dossier) dans l'application par defaut.
pub fn open_target(target: &str) -> bool {
    let operation = wide("open");
    let file = wide(target);
    // SAFETY : chaines terminees par zero ; SW_SHOWNORMAL pour une fenetre visible.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

pub fn message_box(text: &str, title: &str) {
    let text = wide(text);
    let title = wide(title);
    // SAFETY : proprietaire nul (aucune fenetre modale parente), chaines valides.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

/// `%APPDATA%\HermesQuotaTray` (meme dossier que la version 1.3.0).
pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("HermesQuotaTray")
}

/// `%LOCALAPPDATA%` (repli `%APPDATA%` si absent).
fn local_appdata_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `%LOCALAPPDATA%\Programs\HermesQuotaTray`.
pub fn install_dir() -> PathBuf {
    local_appdata_dir().join("Programs").join("HermesQuotaTray")
}

/// `%LOCALAPPDATA%\Programs\HermesQuotaTray\HermesQuotaTray.exe`.
pub fn install_exe() -> PathBuf {
    install_dir().join("HermesQuotaTray.exe")
}

/// Cree `%APPDATA%\HermesQuotaTray` et s'y place : le dossier extrait du ZIP
/// n'est plus le repertoire courant du processus.
pub fn ensure_working_directory() -> bool {
    let dir = app_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    // Sous Windows, set_current_dir appelle SetCurrentDirectoryW.
    std::env::set_current_dir(&dir).is_ok()
}

/// L'exe lance n'est pas a l'emplacement d'installation : il faut se copier.
pub fn install_required() -> bool {
    let current = exe_path();
    let target = install_exe();
    // Chemins canoniques quand les deux existent : ecarte les formes courtes 8.3
    // et les liens, puis comparaison insensible a la casse de la logique pure.
    // Si l'un des deux echoue, on compare les chemins bruts (jamais un melange
    // canonique/brut, qui ferait recopier en boucle).
    if target.exists() {
        if let (Ok(current_canon), Ok(target_canon)) =
            (std::fs::canonicalize(&current), std::fs::canonicalize(&target))
        {
            return hermes_quota_tray::core::install::should_install(
                &current_canon.to_string_lossy(),
                &target_canon.to_string_lossy(),
            );
        }
    }
    hermes_quota_tray::core::install::should_install(&current, &target.to_string_lossy())
}

/// Copie l'exe courant vers l'emplacement d'installation, remplacement
/// atomique par `.new` puis `MoveFileExW`. Ne touche pas au mutex.
pub fn prepare_install() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|error| format!("chemin de l'exe illisible : {error}"))?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|error| format!("dossier d'installation : {error}"))?;
    let target = dir.join("HermesQuotaTray.exe");
    let temporary = dir.join("HermesQuotaTray.exe.new");
    std::fs::copy(&current, &temporary).map_err(|error| format!("copie : {error}"))?;

    let from = wide(&temporary.to_string_lossy());
    let to = wide(&target.to_string_lossy());
    // SAFETY : deux chemins valides ; remplacement atomique du fichier cible.
    let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
    if moved == 0 {
        let _ = std::fs::remove_file(&temporary);
        return Err("remplacement atomique refuse".to_string());
    }
    // La copie herite du flux Mark-of-the-Web : on le retire (echec ignore).
    let zone = wide(&format!("{}:Zone.Identifier", target.display()));
    // SAFETY : chemin ADS valide ; l'absence du flux n'est pas une erreur utile.
    unsafe {
        DeleteFileW(zone.as_ptr());
    }
    logging::write(&format!("installe dans {}", target.display()));
    Ok(target)
}

/// Libere le mutex juste avant de lancer la copie installee.
pub fn release_single_instance(handle: isize) {
    // SAFETY : handle rendu par acquire_single_instance, libere une seule fois.
    unsafe {
        CloseHandle(handle as HANDLE);
    }
}

/// Lance l'exe installe, repertoire courant = dossier d'installation.
pub fn launch_installed() -> Result<(), String> {
    let target = install_exe();
    let dir = install_dir();
    let exe = wide(&target.to_string_lossy());
    let mut command: Vec<u16> = format!("\"{}\"", target.display())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let cwd = wide(&dir.to_string_lossy());
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY : chemins valides, structure d'entree complete ; handles rendus apres.
    let ok = unsafe {
        CreateProcessW(
            exe.as_ptr(),
            command.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            std::ptr::null(),
            cwd.as_ptr(),
            &startup,
            &mut process,
        )
    };
    if ok == 0 {
        return Err("CreateProcessW a echoue".to_string());
    }
    // SAFETY : handles crees par CreateProcessW, fermes une seule fois.
    unsafe {
        CloseHandle(process.hProcess);
        CloseHandle(process.hThread);
    }
    Ok(())
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.json")
}

pub fn token_path() -> PathBuf {
    app_dir().join("token.bin")
}

pub fn log_path() -> PathBuf {
    app_dir().join("log.txt")
}

/// Ancien raccourci du dossier Demarrage de la version 1.3.0.
pub fn legacy_startup_shortcut() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join(r"Microsoft\Windows\Start Menu\Programs\Startup\Hermes Quota Tray.lnk")
}

pub fn remove_legacy_startup_shortcut() -> bool {
    let path = legacy_startup_shortcut();
    if path.exists() {
        return std::fs::remove_file(&path).is_ok();
    }
    false
}

pub fn exe_path() -> String {
    std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Valeur `Hermes Quota Tray` de la cle Run, si elle existe.
pub fn startup_command() -> Option<String> {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    let mut buffer = [0u16; 2048];
    let mut size: u32 = (buffer.len() * 2) as u32;
    // SAFETY : tampon de taille annoncee en octets, pointeurs valides.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr() as *mut core::ffi::c_void,
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// Chemin que doit viser la valeur Run : TOUJOURS l'emplacement d'installation
/// (repli sur l'exe courant si la copie n'existe pas, par exemple apres un
/// echec d'installation).
pub fn startup_target() -> String {
    let installed = install_exe();
    if installed.exists() {
        installed.to_string_lossy().into_owned()
    } else {
        exe_path()
    }
}

/// Active ou desactive le demarrage automatique : chemin de l'exe entre guillemets.
pub fn set_startup(enabled: bool) -> bool {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    if enabled {
        let command = format!("\"{}\"", startup_target());
        let data = wide(&command);
        // SAFETY : chaine REG_SZ terminee par zero, taille en octets.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr() as *const core::ffi::c_void,
                (data.len() * 2) as u32,
            )
        };
        status == 0
    } else {
        // SAFETY : pointeurs de chaines valides ; l'absence de la valeur est un succes.
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
        status == 0 || status == 2
    }
}

/// Reecrit la valeur Run si elle ne pointe pas deja vers cet executable
/// (migration depuis une installation precedente). Vrai si elle a change.
pub fn normalize_startup() -> bool {
    if let Some(command) = startup_command() {
        let expected = format!("\"{}\"", startup_target());
        if command.trim() != expected {
            return set_startup(true);
        }
    }
    false
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
}

/// Chiffrement DPAPI CurrentUser, sans entropie : meme format que la 1.3.0.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY : structures initialisees ; le tampon de sortie est libere par LocalFree.
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return None;
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Some(result)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY : idem protect ; l'entropie nulle est celle utilisee par la 1.3.0.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return None;
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Some(result)
}

/// Une seule instance, toutes versions confondues. Le handle est volontairement
/// garde jusqu'a la fin du processus.
pub fn acquire_single_instance() -> Option<isize> {
    let name = wide(MUTEX_NAME);
    // SAFETY : nom valide ; proprietaire initial demande.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    // SAFETY : GetLastError n'a pas de precondition.
    let last = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    if last == ERROR_ALREADY_EXISTS {
        return None;
    }
    Some(handle as isize)
}


//! Intégration Windows : navigateur par défaut et « Ouvrir avec SimulNavigator ».
//!
//! L'enregistrement se fait dans HKCU : aucun administrateur n'est nécessaire.
//! Windows empêche de changer le navigateur par défaut par programme (UserChoice
//! protégé) : après l'enregistrement, les Paramètres Windows sont ouverts pour
//! que l'utilisateur choisisse SimulNavigator.

use std::io;

use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_WRITE, REG_NONE, REG_OPTION_NON_VOLATILE,
            REG_SZ, RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
        UI::{
            Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{PCWSTR, w},
};

const APP: &str = "SimulNavigator";
const CAPABILITIES: &str = "Software\\SimulNavigator\\Capabilities";

/// Extensions proposées dans le menu « Ouvrir avec » de l'Explorateur.
const EXTENSIONS: &[(&str, &str)] = &[
    (".pdf", "PDF"),
    (".png", "image PNG"),
    (".jpg", "image JPEG"),
    (".jpeg", "image JPEG"),
    (".gif", "image GIF"),
    (".bmp", "image BMP"),
    (".webp", "image WebP"),
    (".svg", "image SVG"),
    (".mp4", "vidéo MP4"),
    (".webm", "vidéo WebM"),
    (".mov", "vidéo MOV"),
    (".m4v", "vidéo M4V"),
    (".avi", "vidéo AVI"),
    (".mkv", "vidéo MKV"),
    (".mp3", "audio MP3"),
    (".wav", "audio WAV"),
    (".ogg", "audio OGG"),
];

/// Fichiers texte et code source : affichés en clair par le moteur.
const TEXT_EXTENSIONS: &[(&str, &str)] = &[
    (".txt", "texte"),
    (".md", "Markdown"),
    (".log", "journal"),
    (".csv", "CSV"),
    (".json", "JSON"),
    (".xml", "XML"),
    (".html", "HTML"),
    (".htm", "HTML"),
    (".css", "CSS"),
    (".js", "JavaScript"),
    (".ts", "TypeScript"),
    (".php", "PHP"),
    (".sql", "SQL"),
    (".py", "Python"),
    (".rs", "Rust"),
    (".c", "C"),
    (".h", "C"),
    (".cpp", "C++"),
    (".hpp", "C++"),
    (".cs", "C#"),
    (".java", "Java"),
    (".go", "Go"),
    (".rb", "Ruby"),
    (".lua", "Lua"),
    (".toml", "TOML"),
    (".yaml", "YAML"),
    (".yml", "YAML"),
    (".ini", "INI"),
    (".bat", "script"),
    (".cmd", "script"),
    (".ps1", "PowerShell"),
];

fn all_extensions() -> impl Iterator<Item = (&'static str, &'static str)> {
    EXTENSIONS.iter().chain(TEXT_EXTENSIONS).copied()
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: handle obtenu par RegCreateKeyExW sur HKEY_CURRENT_USER.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn as_bytes(value: &[u16]) -> &[u8] {
    // SAFETY: représentation UTF-16 native de Windows, alignée sur u16.
    unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2) }
}

fn status(code: windows::Win32::Foundation::WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code.0 as i32))
    }
}

fn create(path: &str) -> io::Result<RegKey> {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: sous-clé relative et terminée par NUL ; aucun pointeur conservé.
    let code = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(path.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    status(code)?;
    Ok(RegKey(key))
}

fn set_string(key: HKEY, name: &str, value: &str) -> io::Result<()> {
    let name = wide(name);
    let value = wide(value);
    // SAFETY: name et value restent vivants pendant l'appel ; tailles en octets.
    let code = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            REG_SZ,
            Some(as_bytes(&value)),
        )
    };
    status(code)
}

fn set_empty(key: HKEY, name: &str) -> io::Result<()> {
    let name = wide(name);
    // SAFETY: valeur REG_NONE vide, utilisée par OpenWithProgids.
    let code = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            REG_NONE,
            Some(&[][..]),
        )
    };
    status(code)
}

fn register_handler(
    progid: &str,
    label: &str,
    icon: &str,
    command: &str,
    url_protocol: bool,
) -> io::Result<()> {
    let key = create(&format!("Software\\Classes\\{progid}"))?;
    set_string(key.0, "", label)?;
    set_string(key.0, "DefaultIcon", icon)?;
    if url_protocol {
        set_string(key.0, "URL Protocol", "")?;
    }
    drop(key);
    let open = create(&format!(
        "Software\\Classes\\{progid}\\shell\\open\\command"
    ))?;
    set_string(open.0, "", command)?;
    Ok(())
}

/// Enregistre les associations puis laisse Windows finaliser le choix par défaut.
pub fn register() -> io::Result<()> {
    let executable = std::env::current_exe()?.to_string_lossy().into_owned();
    let icon = format!("\"{executable}\",0");
    let command = format!("\"{executable}\" \"%1\"");

    let capabilities = create(CAPABILITIES)?;
    set_string(capabilities.0, "ApplicationName", APP)?;
    set_string(
        capabilities.0,
        "ApplicationDescription",
        "Navigateur SimulNavigator",
    )?;
    set_string(capabilities.0, "ApplicationIcon", &icon)?;
    drop(capabilities);

    let registered = create("Software\\RegisteredApplications")?;
    set_string(registered.0, APP, CAPABILITIES)?;
    drop(registered);

    let urls = create(&format!("{CAPABILITIES}\\URLAssociations"))?;
    set_string(urls.0, "http", "SimulNavigator.HTTP")?;
    set_string(urls.0, "https", "SimulNavigator.HTTPS")?;
    drop(urls);
    register_handler(
        "SimulNavigator.HTTP",
        "URL:SimulNavigator HTTP",
        &icon,
        &command,
        true,
    )?;
    register_handler(
        "SimulNavigator.HTTPS",
        "URL:SimulNavigator HTTPS",
        &icon,
        &command,
        true,
    )?;

    let files = create(&format!("{CAPABILITIES}\\FileAssociations"))?;
    for (extension, label) in all_extensions() {
        let progid = format!("SimulNavigator{extension}");
        set_string(files.0, extension, &progid)?;
        register_handler(
            &progid,
            &format!("SimulNavigator {label}"),
            &icon,
            &command,
            false,
        )?;
        let open_with = create(&format!("Software\\Classes\\{extension}\\OpenWithProgids"))?;
        set_empty(open_with.0, &progid)?;
    }
    drop(files);

    register_application(&executable, &command)?;
    ensure_text_mime_types()?;

    // SAFETY: notification globale sans données ; Explorateur relit les associations.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

/// Déclare les fichiers texte comme `text/plain` quand Windows ne connaît pas leur
/// type : sans cela, un `.sql` ou un `.php` ne peut pas être affiché et provoque
/// un téléchargement. Une valeur déjà définie n'est jamais écrasée.
pub fn ensure_text_mime_types() -> io::Result<()> {
    for (extension, _) in TEXT_EXTENSIONS {
        let path = format!("Software\\Classes\\{extension}");
        if content_type_defined(&path) {
            continue;
        }
        let key = create(&path)?;
        set_string(key.0, "Content Type", "text/plain")?;
    }
    Ok(())
}

fn content_type_defined(path: &str) -> bool {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: sous-clé terminée par NUL, lecture seule ; handle fermé par RegKey.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(path.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if opened != ERROR_SUCCESS {
        return false;
    }
    let key = RegKey(key);
    let name = wide("Content Type");
    let mut size = 0u32;
    // SAFETY: interroge seulement la taille de la valeur ; aucun tampon fourni.
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    code == ERROR_SUCCESS && size > 0
}

/// Déclare l'exécutable comme application : c'est ce que liste « Ouvrir avec ».
fn register_application(executable: &str, command: &str) -> io::Result<()> {
    let application = format!("Software\\Classes\\Applications\\{APP}.exe");
    let key = create(&application)?;
    set_string(key.0, "FriendlyAppName", APP)?;
    set_string(key.0, "ApplicationCompany", APP)?;
    drop(key);

    let open = create(&format!("{application}\\shell\\open\\command"))?;
    set_string(open.0, "", command)?;
    drop(open);

    let supported = create(&format!("{application}\\SupportedTypes"))?;
    for (extension, _) in all_extensions() {
        set_empty(supported.0, extension)?;
    }
    drop(supported);

    let exe_name = std::path::Path::new(executable)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| APP.to_owned());
    for (extension, _) in all_extensions() {
        let list = create(&format!("Software\\Classes\\{extension}\\OpenWithList"))?;
        set_string(list.0, &exe_name, "")?;
    }
    Ok(())
}

fn open_uri(target: &str) -> io::Result<()> {
    let target = windows::core::HSTRING::from(target);
    // SAFETY: verb et cible restent vivants pendant l'appel ; paramètres nuls.
    let result = unsafe {
        ShellExecuteW(
            None::<HWND>,
            w!("open"),
            &target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(io::Error::other(format!(
            "Impossible d'ouvrir {target} dans les paramètres Windows."
        )));
    }
    Ok(())
}

/// Ouvre « Applications par défaut » : le choix final est fait par l'utilisateur.
pub fn open_default_apps() -> io::Result<()> {
    open_uri("ms-settings:defaultapps")
}

/// Retourne la page Windows de confidentialité du micro ou de la caméra.
pub fn privacy_settings_target(kind: &str) -> io::Result<&'static str> {
    match kind {
        "microphone" => Ok("ms-settings:privacy-microphone"),
        "camera" => Ok("ms-settings:privacy-webcam"),
        _ => Err(io::Error::other("Panneau de confidentialité inconnu.")),
    }
}

/// Ouvre la page de confidentialité Windows du micro ou de la caméra.
/// Les applications de bureau classiques n'y sont pas listées individuellement :
/// leur accès dépend de l'interrupteur global « Laisser les applications de bureau... ».
pub fn open_privacy_settings(kind: &str) -> io::Result<()> {
    open_uri(privacy_settings_target(kind)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_settings_targets_use_supported_windows_uris() {
        assert_eq!(
            privacy_settings_target("microphone").unwrap(),
            "ms-settings:privacy-microphone"
        );
        assert_eq!(
            privacy_settings_target("camera").unwrap(),
            "ms-settings:privacy-webcam"
        );
        assert!(privacy_settings_target("location").is_err());
    }
}

//! Making WTD the app Windows opens `.torrent` files and magnet links with, for this user only.

use std::path::Path;

use windows::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::{HSTRING, PWSTR, w};
use windows_registry::{CURRENT_USER, Key};

/// What WTD opens when Windows starts it with `args` (the program itself comes first).
pub fn torrents_in(args: &[String]) -> Vec<String> {
    let wanted = |a: &&String| {
        let a = a.to_lowercase();
        a.starts_with("magnet:") || (a.ends_with(".torrent") && !a.starts_with("http"))
    };
    args.iter().skip(1).filter(wanted).cloned().collect()
}

/// Registers WTD under `root`, and points torrents and magnet links at it.
fn register(root: &Key, exe: &Path) -> windows::core::Result<()> {
    let exe = exe.display();
    let command = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let set = |key: &str, name: &str, value: &str| root.create(key)?.set_string(name, value);
    for (class, title) in [("WTD.torrent", "Torrent"), ("WTD.magnet", "Magnet link"), ("magnet", "URL:Magnet link")] {
        let class = format!(r"Software\Classes\{class}");
        set(&class, "", title)?;
        set(&format!(r"{class}\DefaultIcon"), "", &icon)?;
        set(&format!(r"{class}\shell\open\command"), "", &command)?;
    }
    for class in ["WTD.magnet", "magnet"] {
        set(&format!(r"Software\Classes\{class}"), "URL Protocol", "")?;
    }
    set(r"Software\Classes\.torrent", "", "WTD.torrent")?;
    set(r"Software\Classes\.torrent\OpenWithProgids", "WTD.torrent", "")?;
    // These list WTD in Windows Settings > Default apps.
    set(r"Software\WTD\Capabilities", "ApplicationName", "WTD")?;
    set(r"Software\WTD\Capabilities", "ApplicationDescription", "Windows Torrent Downloader")?;
    set(r"Software\WTD\Capabilities\FileAssociations", ".torrent", "WTD.torrent")?;
    set(r"Software\WTD\Capabilities\UrlAssociations", "magnet", "WTD.magnet")?;
    set(r"Software\RegisteredApplications", "WTD", r"Software\WTD\Capabilities")
}

/// The program Windows opens `what` with.
fn opener(what: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &HSTRING::from(what), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut len) }.ok().ok()?;
    Some(String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]))
}

pub fn is_default() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.display().to_string();
    [".torrent", "magnet"].iter().all(|what| opener(what).is_some_and(|o| o.eq_ignore_ascii_case(&exe)))
}

/// False when Windows keeps another app the user once chose; only they can change that, in Settings.
pub fn make_default() -> anyhow::Result<bool> {
    register(CURRENT_USER, &std::env::current_exe()?)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(is_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_torrents_and_magnets_are_opened() {
        let args = ["wtd.exe", r"C:\My files\a.TORRENT", "magnet:?xt=urn:btih:x", "--flag", "http://x/a.torrent", r"C:\a.txt"].map(String::from);
        assert_eq!(torrents_in(&args), [r"C:\My files\a.TORRENT", "magnet:?xt=urn:btih:x"]);
        assert!(torrents_in(&["a.torrent".into()]).is_empty(), "that's the program");
    }

    #[test]
    fn registers_a_quoted_command() {
        let path = format!(r"Software\WTD-test-{}", std::process::id());
        let root = CURRENT_USER.create(&path).unwrap();
        register(&root, Path::new(r"C:\My apps\wtd.exe")).unwrap();
        let get = |key: &str| root.open(key).unwrap().get_string("").unwrap();
        let class = get(r"Software\Classes\.torrent");
        for class in [class.as_str(), "magnet"] {
            assert_eq!(get(&format!(r"Software\Classes\{class}\shell\open\command")), r#""C:\My apps\wtd.exe" "%1""#);
        }
        CURRENT_USER.remove_tree(&path).unwrap();
    }
}

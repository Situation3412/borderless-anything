//! Windows toast notifications for an unpackaged app: register an
//! AppUserModelID under HKCU, then show toasts with that ID.

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::HSTRING;

pub const AUMID: &str = "Borderless.App";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Make Windows show "Borderless" as the toast's sender.
pub fn register() {
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{AUMID}"));
    let value: Vec<u16> = "Borderless".encode_utf16().chain([0]).collect();
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            windows::core::w!("DisplayName"),
            REG_SZ.0,
            Some(value.as_ptr() as *const _),
            (value.len() * 2) as u32,
        );
    }
}

pub fn toast(title: &str, body: &str) {
    let result = (|| -> windows::core::Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(format!(
            r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><audio silent="true"/></toast>"#,
            esc(title),
            esc(body)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
    })();
    match result {
        Ok(()) => tracing::info!(title, "notification shown"),
        Err(e) => tracing::warn!(title, error = %e, "couldn't show a notification"),
    }
}

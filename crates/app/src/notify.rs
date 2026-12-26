//! Windows toast notifications for an unpackaged app: register an
//! AppUserModelID under HKCU, then show toasts with that ID.

use std::sync::Mutex;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::{HSTRING, Interface};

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

/// Recent toasts. Windows only reports clicks while the object is alive.
static SHOWN: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

fn buttons(actions: &[(&str, String)]) -> String {
    if actions.is_empty() {
        return String::new();
    }
    let list: String = actions
        .iter()
        .map(|(label, arg)| format!(r#"<action content="{}" arguments="{}"/>"#, esc(label), esc(arg)))
        .collect();
    format!("<actions>{list}</actions>")
}

/// Show a toast. Clicking it, or one of its buttons (label, argument), calls
/// `on_click` with the argument, on a Windows thread-pool thread.
pub fn toast(
    title: &str,
    body: &str,
    click: &str,
    actions: &[(&str, String)],
    on_click: impl Fn(String) + Send + 'static,
) {
    let result = (|| -> windows::core::Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(format!(
            r#"<toast launch="{}"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{}<audio silent="true"/></toast>"#,
            esc(click),
            esc(title),
            esc(body),
            buttons(actions)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.Activated(&TypedEventHandler::new(
            move |_, args: windows::core::Ref<'_, windows::core::IInspectable>| {
                if let Some(args) = args.as_ref() {
                    on_click(args.cast::<ToastActivatedEventArgs>()?.Arguments()?.to_string());
                }
                Ok(())
            },
        ))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
        let mut shown = SHOWN.lock().unwrap();
        if shown.len() >= 10 {
            shown.remove(0);
        }
        shown.push(toast);
        Ok(())
    })();
    match result {
        Ok(()) => tracing::info!(title, "notification shown"),
        Err(e) => tracing::warn!(title, error = %e, "couldn't show a notification"),
    }
}

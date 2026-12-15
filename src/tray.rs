//! Status icon in the panel (StatusNotifierItem): click to start or finish a dictation.

use std::sync::Arc;

use crate::daemon::Daemon;
use crate::i18n::t;

pub struct OsttTray {
    daemon: Arc<Daemon>,
    pub status: &'static str,
    pub detail: String,
}

impl OsttTray {
    /// Tray callbacks run on the tray's own thread, and the service updates the tray from its
    /// actions; running an action inline would wait on itself.
    fn act(&self, action: fn(&Arc<Daemon>) -> String) {
        let daemon = self.daemon.clone();
        std::thread::spawn(move || {
            action(&daemon);
        });
    }
}

impl ksni::Tray for OsttTray {
    fn id(&self) -> String {
        "ostt".into()
    }

    fn title(&self) -> String {
        format!("OSTT — {}", t(self.status))
    }

    fn icon_name(&self) -> String {
        match self.status {
            "recording" => "media-record-symbolic",
            "transcribing" | "loading" => "emblem-synchronizing-symbolic",
            "error" => "dialog-warning-symbolic",
            _ => "audio-input-microphone-symbolic",
        }
        .into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: format!("{} — {}", t("Offline speech to text"), t(self.status)),
            description: self.detail.clone(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.act(|daemon| daemon.toggle());
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let recording = self.status == "recording";
        vec![
            StandardItem {
                label: if recording { t("Finish dictation").into() } else { t("Start dictation").into() },
                enabled: self.status != "transcribing",
                activate: Box::new(|tray: &mut Self| tray.act(|daemon| daemon.toggle())),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Discard recording").into(),
                enabled: recording,
                activate: Box::new(|tray: &mut Self| tray.act(|daemon| daemon.cancel())),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Copy last transcript").into(),
                activate: Box::new(|tray: &mut Self| tray.act(|daemon| daemon.copy_last())),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: if self.detail.is_empty() { t(self.status).to_string() } else { self.detail.clone() },
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Open application").into(),
                activate: Box::new(|_| open_window("dictation")),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Settings…").into(),
                activate: Box::new(|_| open_window("settings")),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Reload model and settings").into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.act(|daemon| {
                        daemon.load_engine();
                        String::new()
                    })
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("Quit").into(),
                activate: Box::new(|_| {
                    let _ = crate::daemon::request("quit");
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Opens the window; a failure is shown instead of leaving a menu item that does nothing.
fn open_window(page: &str) {
    if let Err(error) = crate::gui::spawn_window(page) {
        eprintln!("ostt: cannot open the window: {error}");
        crate::inject::notify(t("Could not open the window"), &error, 8000, true);
    }
}

pub fn spawn(daemon: Arc<Daemon>) -> Result<ksni::blocking::Handle<OsttTray>, String> {
    use ksni::blocking::TrayMethods;
    OsttTray { daemon, status: "loading", detail: String::new() }
        .spawn()
        .map_err(|e| e.to_string())
}

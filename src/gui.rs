//! Settings window: service status and a test dictation, models, dictionary, settings.
//!
//! The window is a client of the background service. It edits the same plain files the
//! command line does, so both always agree.

use eframe::egui;
use egui_phosphor::regular as ph;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::appearance;
use crate::catalog;
use crate::config::{self, Config};
use crate::i18n::{self, t, tf};
use crate::shortcut::{self, Combo};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Dictation,
    Models,
    Dictionary,
    Settings,
}

/// What the polling thread last learned from the service.
#[derive(Default, Clone)]
struct Service {
    running: bool,
    word: String,
    model: String,
    backend: String,
    /// Language codes the loaded model recognises, `auto`, or empty when not reported.
    langs: String,
    translating: bool,
    error: String,
    last: String,
    /// The latest test recording with its running number; `None` when not reported.
    test: Option<(u64, String)>,
}

#[derive(Default)]
struct FileJob {
    busy: bool,
    done: Option<Result<String, String>>,
}

struct Download {
    file: &'static str,
    bytes: u64,
    part: std::path::PathBuf,
    child: Child,
}

/// Language names for the picker; a code missing here is shown as the code itself.
const LANGUAGE_NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"), ("am", "Amharic"), ("ar", "Arabic"), ("as", "Assamese"), ("az", "Azerbaijani"),
    ("ba", "Bashkir"), ("be", "Belarusian"), ("bg", "Bulgarian"), ("bn", "Bengali"), ("bo", "Tibetan"),
    ("br", "Breton"), ("bs", "Bosnian"), ("ca", "Catalan"), ("cs", "Czech"), ("cy", "Welsh"),
    ("da", "Danish"), ("de", "German"), ("el", "Greek"), ("en", "English"), ("es", "Spanish"),
    ("et", "Estonian"), ("eu", "Basque"), ("fa", "Persian"), ("fi", "Finnish"), ("fo", "Faroese"),
    ("fr", "French"), ("gl", "Galician"), ("gu", "Gujarati"), ("ha", "Hausa"), ("haw", "Hawaiian"),
    ("he", "Hebrew"), ("hi", "Hindi"), ("hr", "Croatian"), ("ht", "Haitian Creole"), ("hu", "Hungarian"),
    ("hy", "Armenian"), ("id", "Indonesian"), ("is", "Icelandic"), ("it", "Italian"), ("ja", "Japanese"),
    ("jw", "Javanese"), ("ka", "Georgian"), ("kk", "Kazakh"), ("km", "Khmer"), ("kn", "Kannada"),
    ("ko", "Korean"), ("la", "Latin"), ("lb", "Luxembourgish"), ("ln", "Lingala"), ("lo", "Lao"),
    ("lt", "Lithuanian"), ("lv", "Latvian"), ("mg", "Malagasy"), ("mi", "Maori"), ("mk", "Macedonian"),
    ("ml", "Malayalam"), ("mn", "Mongolian"), ("mr", "Marathi"), ("ms", "Malay"), ("mt", "Maltese"),
    ("my", "Burmese"), ("ne", "Nepali"), ("nl", "Dutch"), ("nn", "Norwegian Nynorsk"), ("no", "Norwegian"),
    ("oc", "Occitan"), ("pa", "Punjabi"), ("pl", "Polish"), ("ps", "Pashto"), ("pt", "Portuguese"),
    ("ro", "Romanian"), ("ru", "Russian"), ("sa", "Sanskrit"), ("sd", "Sindhi"), ("si", "Sinhala"),
    ("sk", "Slovak"), ("sl", "Slovenian"), ("sn", "Shona"), ("so", "Somali"), ("sq", "Albanian"),
    ("sr", "Serbian"), ("su", "Sundanese"), ("sv", "Swedish"), ("sw", "Swahili"), ("ta", "Tamil"),
    ("te", "Telugu"), ("tg", "Tajik"), ("th", "Thai"), ("tk", "Turkmen"), ("tl", "Tagalog"),
    ("tr", "Turkish"), ("tt", "Tatar"), ("uk", "Ukrainian"), ("ur", "Urdu"), ("uz", "Uzbek"),
    ("vi", "Vietnamese"), ("yi", "Yiddish"), ("yo", "Yoruba"), ("yue", "Cantonese"), ("zh", "Chinese"),
];

fn language_name(code: &str) -> String {
    if let Some(name) = i18n::language_name(code) {
        return name.to_string();
    }
    LANGUAGE_NAMES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| code.to_string())
}

/// The language picker while it is open.
struct LanguageDialog {
    /// Codes offered: what the loaded model reports, else every known language.
    available: Vec<String>,
    selected: Vec<String>,
    search: String,
    from_model: bool,
}

struct App {
    page: Page,
    service: Arc<Mutex<Service>>,
    file_job: Arc<Mutex<FileJob>>,
    config: Config,
    devices: Vec<(String, String)>,
    sources: Vec<String>,
    installed: Vec<String>,
    download: Option<Download>,
    confirm_remove: Option<&'static str>,
    notice: String,
    result: String,
    /// The transcript the field was first filled with, and the number of the last test
    /// recording already added to it.
    filled: bool,
    shown_test: Option<u64>,
    terms: String,
    terms_note: String,
    corrections: String,
    corrections_note: String,
    autostart: bool,
    shortcut: Option<Combo>,
    shortcut_note: String,
    capturing: bool,
    captured: Vec<egui::Event>,
    lang_dialog: Option<LanguageDialog>,
    detector: Option<Child>,
    /// Apply the ticked languages as soon as the detector download succeeds.
    detector_apply: bool,
    detector_error: String,
    shot: Option<(String, u32)>,
    /// The application icon from the icon theme; `None` when the theme has none.
    logo: Option<egui::TextureHandle>,
    /// Pages asked for by later starts of the program while this window is open.
    requests: Requests,
}

/// Width of the label column, shared by the settings sections so their controls line up.
const LABEL_COLUMN: f32 = 190.0;

static LANGS_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LANGS_ACTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn installed_files() -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(config::models_dir())
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".gguf"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

fn capture_sources() -> Vec<String> {
    Command::new("pactl")
        .args(["list", "short", "sources"])
        .output()
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.split('\t').nth(1).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Models whose upstream catalogue entry lists Slovak among their languages.
fn speaks_slovak(file: &str) -> bool {
    const PARAKEET_V3_SET: &[&str] = &[
        "parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
        "parakeet-tdt-0.6b-v3-Q8_0.gguf",
        "parakeet-primeline-Q4_K_M.gguf",
        "parakeet-ultra-Q4_K_M.gguf",
        "canary-1b-v2-Q4_K_M.gguf",
    ];
    PARAKEET_V3_SET.contains(&file) || (file.starts_with("whisper-") && !file.contains(".en-"))
}

fn poll(service: Arc<Mutex<Service>>, ctx: egui::Context) {
    let mut round = 0u32;
    std::thread::spawn(move || loop {
        // The system's light/dark setting can change while the window is open.
        round += 1;
        if round % 8 == 0 {
            appearance::refresh_system();
        }
        let mut next = Service::default();
        if let Ok(reply) = crate::daemon::request("status") {
            next.running = true;
            let (head, error) = match reply.split_once(" error=") {
                Some((head, error)) => (head.to_string(), error.to_string()),
                None => (reply.clone(), String::new()),
            };
            next.error = error;
            for (index, part) in head.split(' ').enumerate() {
                if index == 0 {
                    next.word = part.to_string();
                } else if let Some(value) = part.strip_prefix("model=") {
                    next.model = value.to_string();
                } else if let Some(value) = part.strip_prefix("backend=") {
                    next.backend = value.to_string();
                } else if let Some(value) = part.strip_prefix("langs=") {
                    next.langs = value.to_string();
                } else if part == "translate=en" {
                    next.translating = true;
                }
            }
            if next.word == "idle" {
                if let Ok(last) = crate::daemon::request("last") {
                    next.last = last.strip_prefix("ok ").unwrap_or("").to_string();
                }
                next.test = crate::daemon::request("last-test").ok().and_then(|reply| parse_test(&reply));
            } else {
                let previous = lock(&service);
                next.last = previous.last.clone();
                next.test = previous.test.clone();
            }
        }
        *lock(&service) = next;
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(400));
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(10.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            for (text_style, font) in style.text_styles.iter_mut() {
                font.size = match text_style {
                    egui::TextStyle::Heading => 22.0,
                    egui::TextStyle::Small => 12.0,
                    _ => 15.0,
                };
            }
        });
        // The stock theme draws secondary text and control outlines too faintly to read.
        for (theme, weak, outline) in [
            (egui::Theme::Dark, egui::Color32::from_gray(175), egui::Color32::from_gray(110)),
            (egui::Theme::Light, egui::Color32::from_gray(80), egui::Color32::from_gray(120)),
        ] {
            cc.egui_ctx.style_mut_of(theme, |style| {
                style.visuals.weak_text_color = Some(weak);
                style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, outline);
            });
        }
        let mut fonts = egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
        cc.egui_ctx.set_fonts(fonts);
        const LOGO_PIXELS: u32 = 160;
        let logo = appearance::app_icon(LOGO_PIXELS).map(|pixels| {
            let image = egui::ColorImage::from_rgba_premultiplied([LOGO_PIXELS as usize; 2], &pixels);
            cc.egui_ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
        });
        appearance::refresh_system();
        let service = Arc::new(Mutex::new(Service::default()));
        poll(service.clone(), cc.egui_ctx.clone());
        let config = Config::load();
        let devices = transcribe_cpp::devices()
            .into_iter()
            .map(|device| (device.name, device.description))
            .collect();
        let shot = std::env::var("OSTT_GUI_SHOT").ok().map(|path| (path, 0));
        let page = match std::env::var("OSTT_GUI_PAGE").as_deref() {
            Ok("models") => Page::Models,
            Ok("dictionary") => Page::Dictionary,
            Ok("settings") => Page::Settings,
            _ => Page::Dictation,
        };
        App {
            page,
            service,
            file_job: Arc::new(Mutex::new(FileJob::default())),
            shortcut: shortcut::current(),
            shortcut_note: String::new(),
            capturing: std::env::var_os("OSTT_GUI_CAPTURE").is_some(),
            captured: Vec::new(),
            lang_dialog: None,
            detector: None,
            detector_apply: false,
            detector_error: String::new(),
            config,
            devices,
            sources: capture_sources(),
            installed: installed_files(),
            download: None,
            confirm_remove: None,
            notice: String::new(),
            result: String::new(),
            filled: false,
            shown_test: None,
            terms: std::fs::read_to_string(config::terms_path()).unwrap_or_default(),
            terms_note: String::new(),
            corrections: std::fs::read_to_string(config::corrections_path()).unwrap_or_default(),
            corrections_note: String::new(),
            autostart: systemctl(&["is-enabled", "--quiet", "ostt.service"]),
            shot,
            logo,
            requests: Requests::default(),
        }
    }

    /// Writes one setting; engine settings also make the service reload its model.
    fn set(&mut self, key: &str, value: &str) {
        match Config::set(key, value) {
            Ok(()) => {
                self.config = Config::load();
                if matches!(key, "model" | "device" | "language" | "languages" | "translate" | "threads") {
                    let _ = crate::daemon::request("reload");
                }
                self.notice.clear();
            }
            Err(error) => self.notice = error,
        }
    }

    fn active_file(&self) -> String {
        self.config
            .model_path()
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_default()
    }

    fn needs_language(&self) -> bool {
        self.active_file().starts_with("canary") && self.config.get("language").eq_ignore_ascii_case("auto")
            && self.config.get("languages").is_empty()
    }

    fn status_line(&self, ui: &mut egui::Ui, service: &Service) {
        let (color, label) = if !service.running {
            (egui::Color32::from_rgb(150, 150, 150), t("Service not running").to_string())
        } else {
            match service.word.as_str() {
                "recording" => (red(ui), t("Recording").to_string()),
                "transcribing" => (amber(ui), t("Transcribing").to_string()),
                "loading" => (amber(ui), t("Loading model").to_string()),
                "error" => (red(ui), t("Model not loaded").to_string()),
                _ => (green(ui), t("Ready").to_string()),
            }
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 6.0, color);
            ui.label(egui::RichText::new(label).heading().strong());
        });
        if service.running && !service.model.is_empty() {
            ui.label(egui::RichText::new(format!("{}: {}  ·  {}", t("Model"), service.model, service.backend)).weak());
            if service.word != "loading" {
                if let Some(line) = languages_line(&service.langs, service.translating) {
                    ui.label(line);
                }
            }
        }
        if !service.error.is_empty() {
            ui.colored_label(red(ui), &service.error);
        }
    }

    fn page_dictation(&mut self, ui: &mut egui::Ui, service: &Service) {
        self.status_line(ui, service);
        ui.add_space(6.0);
        if !service.running {
            ui.label(t("The background service keeps the model loaded and listens for the shortcut."));
            if ui.button(ib(ph::PLAY, t("Start service"))).clicked() && !systemctl(&["start", "ostt.service"]) {
                self.notice = t("Could not start ostt.service — run ./install.sh first.").into();
            }
        }
        if self.needs_language() {
            ui.colored_label(
                amber(ui),
                t("Canary needs a language. Without one it may translate into English — set it under Settings."),
            );
        }

        ui.separator();
        section(ui, ph::WAVEFORM, t("Try it"));
        ui.label(egui::RichText::new(t("A test recording shows the text here and types nothing.")).weak());
        let file_busy = lock(&self.file_job).busy;
        ui.horizontal(|ui| {
            let recording = service.word == "recording";
            let ready = service.running && (service.word == "idle" || recording) && !file_busy;
            let label = if recording { ib(ph::STOP_CIRCLE, t("Finish and transcribe")) } else { ib(ph::RECORD, t("Start test recording")) };
            if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                let _ = crate::daemon::request(if recording { "stop" } else { "start-test" });
            }
            if recording && ui.button(ib(ph::TRASH, t("Discard"))).clicked() {
                let _ = crate::daemon::request("cancel");
            }
            let idle = service.running && service.word == "idle" && !file_busy;
            if ui.add_enabled(idle, egui::Button::new(ib(ph::FILE_AUDIO, t("Transcribe a file…")))).clicked() {
                self.pick_file();
            }
            if file_busy {
                ui.spinner();
                ui.label(t("Transcribing file…"));
            }
        });
        if let Some(done) = lock(&self.file_job).done.take() {
            match done {
                Ok(text) => append_transcript(&mut self.result, &text),
                Err(error) => self.notice = error,
            }
        }
        // The field is the user's: it starts with the last transcript, and from then on each
        // test recording is added to what is there. Only Clear empties it.
        if !self.filled && service.running && service.word == "idle" {
            self.filled = true;
            if self.result.is_empty() {
                self.result = service.last.clone();
            }
            self.shown_test = service.test.as_ref().map(|(number, _)| *number);
        } else if self.filled {
            if let Some((number, text)) = &service.test {
                if is_new_test(&mut self.shown_test, *number) {
                    append_transcript(&mut self.result, text);
                }
            }
        }
        let field = transcript_box(ui, &mut self.result);
        // Self-check hook: with OSTT_GUI_FOCUS the field takes keyboard focus on start.
        if self.shot.as_ref().is_some_and(|(_, frames)| *frames == 3) && std::env::var_os("OSTT_GUI_FOCUS").is_some() {
            field.request_focus();
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.result.is_empty(), egui::Button::new(ib(ph::COPY, t("Copy")))).clicked() {
                ui.ctx().copy_text(self.result.clone());
            }
            if ui.add_enabled(!self.result.is_empty(), egui::Button::new(ib(ph::ERASER, t("Clear")))).clicked() {
                self.result.clear();
            }
        });

        ui.separator();
        section(ui, ph::KEYBOARD, t("Keyboard shortcut"));
        ui.horizontal(|ui| {
            match &self.shortcut {
                Some(combo) => {
                    ui.monospace(combo.to_string());
                    ui.label(egui::RichText::new(t("starts and finishes dictation.")).weak());
                }
                None => {
                    ui.label(egui::RichText::new(t("None set; dictation starts from the tray icon.")).weak());
                }
            }
            if ui.small_button(ib(ph::PENCIL_SIMPLE, t("Change…"))).clicked() {
                self.page = Page::Settings;
            }
        });
    }

    fn pick_file(&mut self) {
        let job = self.file_job.clone();
        lock(&job).busy = true;
        std::thread::spawn(move || {
            let picked = Command::new("zenity")
                .args(["--file-selection", &format!("--title={}", t("Choose an audio file"))])
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
                .filter(|path| !path.is_empty());
            let done = picked.map(|path| match crate::daemon::request(&format!("file {path}")) {
                Ok(reply) => match reply.strip_prefix("ok") {
                    Some(text) => Ok(text.trim().to_string()),
                    None => Err(reply.strip_prefix("error ").unwrap_or(&reply).to_string()),
                },
                Err(error) => Err(error),
            });
            let mut job = lock(&job);
            job.busy = false;
            job.done = done;
        });
    }

    fn page_models(&mut self, ui: &mut egui::Ui) {
        page_title(ui, ph::CUBE, t("Speech models"));
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(t("Downloads come from huggingface.co/handy-computer and are installed only when size and SHA-256 match."))
                .weak(),
        );
        if self.needs_language() {
            ui.colored_label(
                amber(ui),
                t("Canary needs a language. Without one it may translate into English — set it under Settings."),
            );
        }

        // A finished download: refresh the list and report a failure.
        let mut finished = None;
        if let Some(download) = self.download.as_mut() {
            if let Ok(Some(status)) = download.child.try_wait() {
                finished = Some((download.file, status.success()));
            }
        }
        if let Some((file, ok)) = finished {
            self.download = None;
            self.installed = installed_files();
            self.notice = if ok { String::new() } else { tf("Download of {file} failed; press Download again to resume.", &[("file", file)]) };
        }

        let active = self.active_file();
        let downloading = self.download.as_ref().map(|download| download.file);
        let mut action: Option<(&'static str, &'static str)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut family = "";
            for entry in catalog::MODELS {
                if entry.family != family {
                    family = entry.family;
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(family).strong());
                }
                let installed = self.installed.iter().any(|name| name == entry.file);
                let is_active = active == entry.file;
                ui.horizontal(|ui| {
                    ui.set_min_height(30.0);
                    let name = entry.file.trim_end_matches(".gguf");
                    let text = if is_active { egui::RichText::new(name).strong() } else { egui::RichText::new(name) };
                    ui.add_sized([330.0, 20.0], egui::Label::new(text).halign(egui::Align::LEFT));
                    ui.add_sized(
                        [70.0, 20.0],
                        egui::Label::new(egui::RichText::new(format!("{:.0} MB", entry.bytes as f64 / 1e6)).weak()),
                    );
                    ui.add_sized(
                        [30.0, 20.0],
                        egui::Label::new(egui::RichText::new(if speaks_slovak(entry.file) { "SK" } else { "" }).weak()),
                    );
                    if is_active {
                        ui.label(egui::RichText::new(ib(ph::CHECK_CIRCLE, t("In use"))).color(green(ui)));
                    } else if downloading == Some(entry.file) {
                        let done = self
                            .download
                            .as_ref()
                            .and_then(|download| std::fs::metadata(&download.part).ok().map(|m| m.len() as f32 / download.bytes as f32))
                            .unwrap_or(0.0);
                        ui.add(egui::ProgressBar::new(done.min(1.0)).desired_width(150.0).show_percentage());
                        if ui.button(ib(ph::X, t("Cancel"))).clicked() {
                            action = Some(("cancel", entry.file));
                        }
                    } else if installed {
                        if ui.button(ib(ph::CHECK, t("Use"))).clicked() {
                            action = Some(("use", entry.file));
                        }
                        if self.confirm_remove == Some(entry.file) {
                            if ui.button(ib(ph::WARNING, t("Really remove"))).clicked() {
                                action = Some(("remove", entry.file));
                            }
                            if ui.button(ib(ph::ARROW_U_UP_LEFT, t("Keep"))).clicked() {
                                action = Some(("keep", entry.file));
                            }
                        } else if ui.button(ib(ph::TRASH, t("Remove"))).clicked() {
                            action = Some(("ask", entry.file));
                        }
                    } else if ui.add_enabled(downloading.is_none(), egui::Button::new(ib(ph::DOWNLOAD_SIMPLE, t("Download")))).clicked() {
                        action = Some(("download", entry.file));
                    }
                });
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(t("SK = the catalogue lists Slovak for this model.")).weak());
        });

        match action {
            Some(("use", file)) => self.set("model", file),
            Some(("ask", file)) => self.confirm_remove = Some(file),
            Some(("keep", _)) => self.confirm_remove = None,
            Some(("remove", file)) => {
                let _ = std::fs::remove_file(config::models_dir().join(file));
                self.confirm_remove = None;
                self.installed = installed_files();
            }
            Some(("cancel", _)) => {
                if let Some(mut download) = self.download.take() {
                    let _ = download.child.kill();
                    let _ = download.child.wait();
                }
            }
            Some(("download", file)) => {
                let entry = catalog::MODELS.iter().find(|entry| entry.file == file);
                if let Some(entry) = entry {
                    let exe = config::self_exe();
                    match Command::new(exe)
                        .args(["download", &entry.id()])
                        .env("OSTT_QUIET_DOWNLOAD", "1")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        Ok(child) => {
                            self.download = Some(Download {
                                file: entry.file,
                                bytes: entry.bytes,
                                part: config::models_dir().join(format!("{}.part", entry.file)),
                                child,
                            })
                        }
                        Err(error) => self.notice = error.to_string(),
                    }
                }
            }
            _ => {}
        }
    }

    fn page_dictionary(&mut self, ui: &mut egui::Ui) {
        page_title(ui, ph::BOOK_OPEN_TEXT, t("Dictionary"));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            section(ui, ph::TEXT_AA, t("Preferred words"));
            ui.label(
                egui::RichText::new(t("One word or phrase per line. A close spelling in the transcript is replaced by yours. Up to 128 entries."))
                    .weak(),
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.terms)
                    .desired_rows(7)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(10, 8))
                    .hint_text("Tailscale"),
            );
            ui.horizontal(|ui| {
                if ui.button(ib(ph::FLOPPY_DISK, t("Save words"))).clicked() {
                    self.terms_note = save_checked(&config::terms_path(), &self.terms, |path, raw| {
                        raw.trim().is_empty() || crate::custom_terms::load_terms(path).is_some()
                    });
                }
                ui.label(egui::RichText::new(&self.terms_note).weak());
            });

            ui.add_space(12.0);
            section(ui, ph::SWAP, t("Exact corrections"));
            ui.label(
                egui::RichText::new(t("One rule per line: what was heard => what to write. Up to 32 rules; digits must stay the same on both sides."))
                    .weak(),
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.corrections)
                    .desired_rows(7)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(10, 8))
                    .hint_text("tail scale => Tailscale"),
            );
            ui.horizontal(|ui| {
                if ui.button(ib(ph::FLOPPY_DISK, t("Save corrections"))).clicked() {
                    self.corrections_note = save_checked(&config::corrections_path(), &self.corrections, |_, raw| {
                        raw.trim().is_empty() || crate::personal_corrections::parse(raw).is_ok()
                    });
                }
                ui.label(egui::RichText::new(&self.corrections_note).weak());
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new(t("Both lists apply from the next dictation; no restart needed.")).weak());
        });
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        page_title(ui, ph::GEAR, t("Settings"));
        ui.add_space(4.0);
        let mut change: Option<(&'static str, String)> = None;
        let (mut toggle_capture, mut remove_shortcut, mut open_languages) = (false, false, false);
        let mut ui_language: Option<&'static str> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            section(ui, ph::MICROPHONE, t("Dictation"));
            egui::Grid::new("settings").num_columns(2).min_col_width(LABEL_COLUMN).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label(t("Dictation shortcut"));
                ui.horizontal(|ui| {
                    let text = if self.capturing {
                        t("Press the shortcut…   (Esc cancels)").to_string()
                    } else {
                        self.shortcut.as_ref().map(|combo| combo.to_string()).unwrap_or_else(|| t("None — click to set").into())
                    };
                    let field = egui::Button::new(text).selected(self.capturing).min_size(egui::vec2(260.0, 30.0));
                    if ui.add_enabled(shortcut::supported(), field).clicked() {
                        toggle_capture = true;
                    }
                    let removable = self.shortcut.is_some() && !self.capturing;
                    if ui.add_enabled(removable, egui::Button::new(ib(ph::TRASH, t("Remove")))).clicked() {
                        remove_shortcut = true;
                    }
                });
                ui.end_row();

                ui.label("");
                let note = if !self.shortcut_note.is_empty() {
                    self.shortcut_note.clone()
                } else if !shortcut::supported() {
                    t("On this desktop, bind `ostt toggle` in the keyboard settings.").into()
                } else if self.shortcut.is_none() {
                    t("Without a shortcut, dictation starts from the tray icon.").into()
                } else {
                    t("Press it once to start dictating and again to finish.").into()
                };
                ui.vertical(|ui| {
                    ui.set_max_width(520.0);
                    ui.add(egui::Label::new(egui::RichText::new(note).weak()).wrap());
                });
                ui.end_row();

                ui.label(t("Spoken languages"));
                ui.horizontal(|ui| {
                    let chosen = self.chosen_languages();
                    let summary = if chosen.is_empty() {
                        t("Automatic").to_string()
                    } else {
                        chosen.iter().map(|code| language_name(code)).collect::<Vec<_>>().join(", ")
                    };
                    if ui.add(egui::Button::new(summary).min_size(egui::vec2(260.0, 30.0))).clicked() {
                        open_languages = true;
                    }
                    ui.label(egui::RichText::new(t("click to choose")).weak());
                });
                ui.end_row();

                ui.label(t("Compute device"));
                let device = self.config.get("device");
                let shown = self
                    .devices
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&device))
                    .map(|(name, description)| format!("{name} — {description}"))
                    .unwrap_or_else(|| t("Automatic (integrated GPU first)").into());
                egui::ComboBox::from_id_salt("device").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(device == "auto", t("Automatic (integrated GPU first)")).clicked() {
                        change = Some(("device", "auto".into()));
                    }
                    for (name, description) in &self.devices {
                        if ui.selectable_label(device.eq_ignore_ascii_case(name), format!("{name} — {description}")).clicked() {
                            change = Some(("device", name.clone()));
                        }
                    }
                });
                ui.end_row();

                ui.label(t("Microphone"));
                let source = self.config.get("source");
                let shown = if source.is_empty() { t("System default").to_string() } else { source.clone() };
                egui::ComboBox::from_id_salt("source").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(source.is_empty(), t("System default")).clicked() {
                        change = Some(("source", String::new()));
                    }
                    for name in &self.sources {
                        if ui.selectable_label(&source == name, name).clicked() {
                            change = Some(("source", name.clone()));
                        }
                    }
                });
                ui.end_row();

                ui.label(t("Insert text by"));
                let inject = self.config.get("inject");
                let options = [
                    ("type", "Typing into the focused window"),
                    ("paste", "Clipboard, then Ctrl+V"),
                    ("copy", "Clipboard only"),
                ];
                let shown = options.iter().find(|(key, _)| *key == inject).map(|(_, label)| *label).unwrap_or("Typing into the focused window");
                let shown = t(shown);
                egui::ComboBox::from_id_salt("inject").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                    for (key, label) in options {
                        if ui.selectable_label(inject == key, t(label)).clicked() {
                            change = Some(("inject", key.into()));
                        }
                    }
                });
                ui.end_row();

                ui.label(t("Stop after silence"));
                let auto_stop = self.config.number("auto_stop_ms");
                let options = [(0u64, "Off — I press the shortcut again"), (2000, "2 seconds"), (3000, "3 seconds"), (5000, "5 seconds")];
                let shown = options.iter().find(|(value, _)| *value == auto_stop).map(|(_, label)| *label).unwrap_or("2 seconds");
                let shown = t(shown);
                egui::ComboBox::from_id_salt("auto_stop").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                    for (value, label) in options {
                        if ui.selectable_label(auto_stop == value, t(label)).clicked() {
                            change = Some(("auto_stop_ms", value.to_string()));
                        }
                    }
                });
                ui.end_row();

                ui.label("");
                let mut append = self.config.flag("append_space");
                if ui.checkbox(&mut append, t("Add a space after inserted text")).changed() {
                    change = Some(("append_space", append.to_string()));
                }
                ui.end_row();

                ui.label("");
                let mut translate = self.config.flag("translate");
                if ui.checkbox(&mut translate, t("Translate speech to English (Whisper models)")).changed() {
                    change = Some(("translate", translate.to_string()));
                }
                ui.end_row();
            });

            ui.add_space(10.0);
            ui.separator();
            section(ui, ph::SLIDERS_HORIZONTAL, t("Application"));
            egui::Grid::new("application").num_columns(2).min_col_width(LABEL_COLUMN).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label(t("Application language"));
                let chosen = self.config.get("ui_language");
                let shown = i18n::CHOICES.iter().find(|(key, _)| *key == chosen).map(|(_, label)| *label).unwrap_or(i18n::CHOICES[0].1);
                egui::ComboBox::from_id_salt("ui_language").width(380.0).selected_text(t(shown)).show_ui(ui, |ui| {
                    for (key, label) in i18n::CHOICES {
                        if ui.selectable_label(chosen == *key, t(label)).clicked() {
                            ui_language = Some(key);
                        }
                    }
                });
                ui.end_row();

                ui.label("");
                ui.vertical(|ui| {
                    ui.set_max_width(520.0);
                    let note = t("The language of this window, the tray menu and notifications. Spoken languages are set above.");
                    ui.add(egui::Label::new(egui::RichText::new(note).weak()).wrap());
                });
                ui.end_row();

                ui.label(t("Appearance"));
                let theme = self.config.get("theme");
                let shown = appearance::CHOICES.iter().find(|(key, _)| *key == theme).map(|(_, label)| *label).unwrap_or(appearance::CHOICES[0].1);
                egui::ComboBox::from_id_salt("theme").width(380.0).selected_text(t(shown)).show_ui(ui, |ui| {
                    for (key, label) in appearance::CHOICES {
                        if ui.selectable_label(theme == *key, t(label)).clicked() {
                            change = Some(("theme", key.to_string()));
                        }
                    }
                });
                ui.end_row();

                ui.label(t("Startup"));
                if ui.checkbox(&mut self.autostart, t("Start the service when I log in")).changed() {
                    let wanted = self.autostart;
                    if !systemctl(&[if wanted { "enable" } else { "disable" }, "ostt.service"]) {
                        self.autostart = !wanted;
                        self.notice = t("Could not change the login setting — run ./install.sh first.").into();
                    }
                }
                ui.end_row();

                ui.label(t("Notifications"));
                let notify = self.config.get("notify");
                let options = [("all", "Recording, result and errors"), ("errors", "Errors only"), ("off", "None")];
                let shown = options.iter().find(|(key, _)| *key == notify).map(|(_, label)| *label).unwrap_or("Recording, result and errors");
                let shown = t(shown);
                egui::ComboBox::from_id_salt("notify").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                    for (key, label) in options {
                        if ui.selectable_label(notify == key, t(label)).clicked() {
                            change = Some(("notify", key.into()));
                        }
                    }
                });
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.label(egui::RichText::new(format!("{}: {}", t("Settings file"), config::config_path().display())).weak());
        });
        if let Some(key) = ui_language {
            self.set("ui_language", key);
            i18n::init();
            // The service owns the tray menu and the notifications.
            let _ = crate::daemon::request("reload-ui");
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(t("Offline speech to text").into()));
        }
        if let Some((key, value)) = change {
            self.set(key, &value);
        }
        if toggle_capture {
            self.capturing = !self.capturing;
            self.shortcut_note.clear();
        }
        if remove_shortcut {
            self.shortcut_note = match shortcut::clear() {
                Ok(()) => String::new(),
                Err(error) => error,
            };
            self.shortcut = shortcut::current();
        }
        if open_languages {
            self.open_language_dialog();
        }
    }

    /// The languages in effect: the list when it is set, else the single hint, else none.
    fn chosen_languages(&self) -> Vec<String> {
        let list = crate::language_selection::parse_allowed(&self.config.get("languages"));
        if !list.is_empty() {
            return list;
        }
        crate::language_selection::parse_allowed(&self.config.get("language"))
            .into_iter()
            .filter(|code| code != "auto")
            .collect()
    }

    fn open_language_dialog(&mut self) {
        let selected = self.chosen_languages();
        let reported: Vec<String> = crate::daemon::request("languages")
            .ok()
            .and_then(|reply| reply.strip_prefix("ok").map(|list| list.trim().to_string()))
            .map(|list| list.split(',').filter(|code| !code.is_empty()).map(str::to_string).collect())
            .unwrap_or_default();
        let from_model = !reported.is_empty();
        let mut available = if from_model {
            reported
        } else {
            LANGUAGE_NAMES.iter().map(|(code, _)| code.to_string()).collect()
        };
        for code in &selected {
            if !available.contains(code) {
                available.push(code.clone());
            }
        }
        // Ticked languages first, then alphabetically by name.
        available.sort_by_key(|code| (!selected.contains(code), language_name(code)));
        self.lang_dialog = Some(LanguageDialog { available, selected, search: String::new(), from_model });
    }

    /// One key press while the shortcut field is listening.
    fn capture(&mut self, event: &egui::Event) {
        // The toolkit turns Ctrl+C, Ctrl+X and Ctrl+V into clipboard events before they reach
        // us as keys; they are still shortcut attempts and must get their refusal.
        let clipboard = |key: &str| Combo { ctrl: true, key: key.into(), ..Default::default() };
        let attempt = match event {
            egui::Event::Copy => Some(clipboard("c")),
            egui::Event::Cut => Some(clipboard("x")),
            egui::Event::Paste(_) => Some(clipboard("v")),
            _ => None,
        };
        if let Some(combo) = attempt {
            if let Err(reason) = shortcut::check(&combo, &shortcut::taken()) {
                self.shortcut_note = reason;
            }
            return;
        }
        let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = event else { return };
        // A modifier on its way down is not the shortcut yet; wait for the key that follows.
        let name = key.name();
        if ["Shift", "Control", "Alt", "Super", "Meta"].iter().any(|prefix| name.starts_with(prefix)) {
            return;
        }
        if *key == egui::Key::Escape && modifiers.is_none() {
            self.capturing = false;
            self.shortcut_note.clear();
            return;
        }
        let Some(name) = shortcut::xkb_key(key.name()) else {
            self.shortcut_note = tf("{key} cannot be used in a shortcut. Try another key.", &[("key", key.name())]);
            return;
        };
        let combo = Combo { superkey: modifiers.mac_cmd, ctrl: modifiers.ctrl, alt: modifiers.alt, shift: modifiers.shift, key: name };
        match shortcut::set(&combo) {
            Ok(()) => {
                self.capturing = false;
                self.shortcut = shortcut::current();
                self.shortcut_note = tf("{combo} now starts and finishes dictation.", &[("combo", &combo.to_string())]);
            }
            // Stay listening, so another combination can be pressed straight away.
            Err(reason) => self.shortcut_note = reason,
        }
    }

    fn language_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.lang_dialog.take() else { return };
        let mut finished = None;
        if let Some(child) = self.detector.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                finished = Some(status.success());
                self.detector = None;
            }
        }
        let active = self.active_file();
        let ignores_list = active.starts_with("parakeet");
        let detector_installed = config::langid_path().is_file();
        let (mut apply, mut close) = (false, false);
        if let Some(ok) = finished {
            if ok && detector_installed {
                self.detector_error.clear();
                // The download was started by "Download detector and apply": finish the job.
                apply = self.detector_apply && dialog.selected.len() >= 2;
            } else {
                self.detector_error = t("The download did not finish. Check the internet connection and try again.").into();
            }
            self.detector_apply = false;
        }
        let downloading = self.detector.is_some();
        let needs_detector = dialog.selected.len() >= 2 && !ignores_list && !detector_installed;
        let detector_part = config::langid_path().with_file_name(format!("{}.part", catalog::LANGUAGE_ID.file));
        let detector_size = format!("{:.0} MB", catalog::LANGUAGE_ID.bytes as f64 / 1e6);
        let act_hook = self.shot.is_some()
            && std::env::var_os("OSTT_GUI_LANGS_ACT").is_some()
            && !LANGS_ACTED.swap(true, std::sync::atomic::Ordering::Relaxed);
        let response = egui::Modal::new(egui::Id::new("languages")).show(ctx, |ui| {
            ui.set_width(430.0);
            page_title(ui, ph::TRANSLATE, t("Languages"));
            let scope = if dialog.from_model { t("Languages the loaded model supports.") } else { t("All known languages; the model may not support each one.") };
            ui.label(egui::RichText::new(format!("{} {scope}", t("Tick the languages you dictate in."))).weak());
            ui.add(egui::TextEdit::singleline(&mut dialog.search).hint_text(t("Search")).desired_width(f32::INFINITY));
            let needle = dialog.search.trim().to_lowercase();
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                let mut shown = 0;
                for code in &dialog.available {
                    let name = language_name(code);
                    if !needle.is_empty() && !name.to_lowercase().contains(&needle) && !code.contains(&needle) {
                        continue;
                    }
                    shown += 1;
                    let mut ticked = dialog.selected.contains(code);
                    let full = !ticked && dialog.selected.len() >= crate::language_selection::MAX_ALLOWED;
                    let label = if name == *code { name } else { format!("{name}   ({code})") };
                    if ui.add_enabled(!full && !downloading, egui::Checkbox::new(&mut ticked, label)).changed() {
                        if ticked {
                            dialog.selected.push(code.clone());
                        } else {
                            dialog.selected.retain(|other| other != code);
                        }
                    }
                }
                if shown == 0 {
                    ui.label(egui::RichText::new(t("No language matches the search.")).weak());
                }
            });
            ui.separator();
            let names = dialog.selected.iter().map(|code| language_name(code)).collect::<Vec<_>>().join(", ");
            let summary = match dialog.selected.len() {
                0 => t("Nothing ticked: the model decides the language itself.").to_string(),
                1 => tf("Recognition is fixed to {names}.", &[("names", &names)]),
                _ => tf("Each recording is matched to one of: {names}.", &[("names", &names)]),
            };
            ui.label(summary);
            let amber = amber(ui);
            if dialog.selected.is_empty() && active.starts_with("canary") {
                ui.colored_label(amber, t("Canary needs a language; without one it may translate into English."));
            }
            if dialog.selected.len() >= 2 && ignores_list {
                ui.colored_label(amber, t("Parakeet picks the language itself and ignores this list."));
            }
            if needs_detector {
                egui::Frame::group(ui.style()).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(t("Language detector needed")).strong().color(amber));
                    ui.label(tf(
                        "With several languages, a small detector picks the right one for each recording. It is a one-time {size} download and works offline afterwards.",
                        &[("size", &detector_size)],
                    ));
                    if downloading {
                        let done = std::fs::metadata(&detector_part)
                            .map(|meta| meta.len() as f32 / catalog::LANGUAGE_ID.bytes as f32)
                            .unwrap_or(0.0);
                        ui.add(egui::ProgressBar::new(done.min(1.0)).show_percentage());
                        ui.label(egui::RichText::new(t("Downloading — your languages are applied when it finishes.")).weak());
                    } else if !self.detector_error.is_empty() {
                        ui.colored_label(red(ui), &self.detector_error);
                    }
                });
            }
            if dialog.selected.len() >= crate::language_selection::MAX_ALLOWED {
                ui.label(egui::RichText::new(t("Eight languages is the limit.")).weak());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let primary = match (needs_detector, self.detector_error.is_empty()) {
                    (false, _) => ib(ph::CHECK, t("Apply")),
                    (true, true) => ib(ph::DOWNLOAD_SIMPLE, t("Download detector and apply")),
                    (true, false) => ib(ph::ARROW_CLOCKWISE, t("Try again")),
                };
                if ui.add_enabled(!downloading, egui::Button::new(primary)).clicked() || act_hook {
                    if needs_detector {
                        self.detector_error.clear();
                        self.detector = Some(config::self_exe()).and_then(|exe| {
                            Command::new(exe)
                                .args(["download", "langid"])
                                .env("OSTT_QUIET_DOWNLOAD", "1")
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .spawn()
                                .ok()
                        });
                        self.detector_apply = self.detector.is_some();
                        if self.detector.is_none() {
                            self.detector_error = t("Could not start the download.").into();
                        }
                    } else {
                        apply = true;
                    }
                }
                if ui.button(ib(ph::X, t("Cancel"))).clicked() {
                    close = true;
                }
                if ui.add_enabled(!dialog.selected.is_empty() && !downloading, egui::Button::new(ib(ph::SQUARE, t("Untick all")))).clicked() {
                    dialog.selected.clear();
                }
            });
        });
        let closing = !apply && (close || response.should_close());
        if closing {
            // Leaving the dialog abandons a running download; the partial file resumes next time.
            if let Some(mut child) = self.detector.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.detector_apply = false;
            self.detector_error.clear();
        }
        if apply {
            let (language, languages) = match dialog.selected.len() {
                0 => ("auto".to_string(), String::new()),
                1 => (dialog.selected[0].clone(), String::new()),
                _ => ("auto".to_string(), dialog.selected.join(",")),
            };
            let saved = Config::set("language", &language).and_then(|_| Config::set("languages", &languages));
            match saved {
                Ok(()) => {
                    self.config = Config::load();
                    let _ = crate::daemon::request("reload");
                }
                Err(error) => self.notice = error,
            }
        } else if !closing {
            self.lang_dialog = Some(dialog);
        }
        if self.detector.is_some() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }
}

/// Writes `text` to `path` and reports whether the engine will accept it. A rejected list is
/// still saved, so nothing typed is lost; the note says it is not in effect.
fn save_checked(path: &std::path::Path, text: &str, valid: impl Fn(&std::path::Path, &str) -> bool) -> String {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match std::fs::write(path, text) {
        Err(error) => tf("Could not save: {error}", &[("error", &error.to_string())]),
        Ok(()) if valid(path, text) => t("Saved.").into(),
        Ok(()) => t("Saved, but not in effect: a line is too long, repeated or malformed.").into(),
    }
}

impl eframe::App for App {
    /// While the shortcut field listens, key presses go to it and to nothing else, so Tab,
    /// Space or Enter cannot operate the window behind it.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if !self.capturing {
            return;
        }
        let (keys, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut raw_input.events)
            .into_iter()
            .partition(|event| {
                matches!(
                    event,
                    egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)
                )
            });
        raw_input.events = rest;
        self.captured.extend(keys);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        for event in std::mem::take(&mut self.captured) {
            if self.capturing {
                self.capture(&event);
            }
        }
        if self.capturing && self.page != Page::Settings {
            self.capturing = false;
        }
        // Self-check hook: OSTT_GUI_LANGS opens the language dialog once; a value such as
        // `sk,en` ticks exactly those, and OSTT_GUI_LANGS_ACT presses its main button once.
        if self.shot.is_some() && !LANGS_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            if let Ok(preset) = std::env::var("OSTT_GUI_LANGS") {
                self.open_language_dialog();
                let preset = crate::language_selection::parse_allowed(&preset);
                if let (false, Some(dialog)) = (preset.is_empty(), self.lang_dialog.as_mut()) {
                    dialog.selected = preset;
                }
            }
        }
        let dark = appearance::wants_dark(&self.config.get("theme"));
        if ui.visuals().dark_mode != dark {
            ui.ctx().set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        }
        // Another start of the program asked for this window: show it, on the page it named.
        let asked: Vec<String> = std::mem::take(&mut *lock(&self.requests));
        if let Some(last) = asked.last() {
            if let Some(page) = page_named(last) {
                self.page = page;
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let service = lock(&self.service).clone();
        egui::Panel::left("nav").resizable(false).exact_size(170.0).show(ui, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                match &self.logo {
                    Some(texture) => {
                        // The icon is dark; a light plate keeps it readable in the dark theme
                        // and gives the same mark in both.
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        let (plate, edge) = if ui.visuals().dark_mode {
                            (egui::Color32::from_gray(222), egui::Color32::from_gray(222))
                        } else {
                            (egui::Color32::WHITE, egui::Color32::from_gray(190))
                        };
                        ui.painter().rect(rect, 9.0, plate, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
                        egui::Image::new(texture).paint_at(ui, rect.shrink(4.0));
                    }
                    None => drawn_logo(ui, 40.0),
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(egui::RichText::new("OSTT").size(21.0).strong());
                    ui.label(egui::RichText::new(t("Offline speech to text")).weak().size(10.5));
                });
            });
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for (page, icon, label) in [
                    (Page::Dictation, ph::MICROPHONE, "Dictation"),
                    (Page::Models, ph::CUBE, "Models"),
                    (Page::Dictionary, ph::BOOK_OPEN_TEXT, "Dictionary"),
                    (Page::Settings, ph::GEAR, "Settings"),
                ] {
                    let selected = self.page == page;
                    if ui.add(egui::Button::selectable(selected, ib(icon, t(label))).min_size(egui::vec2(0.0, 34.0))).clicked() {
                        self.page = page;
                        self.notice.clear();
                    }
                }
            });
        });
        if !self.notice.is_empty() {
            egui::Panel::bottom("notice").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(red(ui), &self.notice);
                    if ui.small_button(ib(ph::X, t("Dismiss"))).clicked() {
                        self.notice.clear();
                    }
                });
            });
        }
        let frame = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::symmetric(22, 14));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            match self.page {
                Page::Dictation => self.page_dictation(ui, &service),
                Page::Models => self.page_models(ui),
                Page::Dictionary => self.page_dictionary(ui),
                Page::Settings => self.page_settings(ui),
            }
        });
        self.language_dialog(ui.ctx());
        if self.download.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }

        // Self-check hook: OSTT_GUI_SHOT=<file.png> renders a few frames, saves one and exits.
        if let Some((path, frames)) = self.shot.as_mut() {
            *frames += 1;
            // With OSTT_GUI_SHOT_WAIT the picture is taken once `<file>.go` appears, and
            // `<file>.focus` says whether the window has keyboard focus.
            let waiting = std::env::var_os("OSTT_GUI_SHOT_WAIT").is_some();
            if waiting {
                let focused = ui.input(|input| input.focused);
                let _ = std::fs::write(format!("{path}.focus"), if focused { "1" } else { "0" });
                if *frames < 1_000_000 && std::path::Path::new(&format!("{path}.go")).exists() {
                    *frames = 1_000_000;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                }
            } else if *frames == 20 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let image = ui.input(|input| {
                input.raw.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
                let saved = std::fs::File::create(&*path).ok().and_then(|file| {
                    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.size[0] as u32, image.size[1] as u32);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.write_header().ok()?.write_image_data(&bytes).ok()
                });
                if saved.is_none() {
                    eprintln!("ostt: could not write {path}");
                }
                std::process::exit(0);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// Colours that carry meaning, in a shade that reads on the current background.
fn shade(ui: &egui::Ui, on_dark: (u8, u8, u8), on_light: (u8, u8, u8)) -> egui::Color32 {
    let (r, g, b) = if ui.visuals().dark_mode { on_dark } else { on_light };
    egui::Color32::from_rgb(r, g, b)
}

/// The application colour: the icons beside headings.
fn accent(ui: &egui::Ui) -> egui::Color32 {
    shade(ui, (58, 130, 246), (29, 78, 216))
}

fn amber(ui: &egui::Ui) -> egui::Color32 {
    shade(ui, (230, 160, 40), (161, 98, 7))
}

fn green(ui: &egui::Ui) -> egui::Color32 {
    shade(ui, (70, 170, 90), (21, 128, 61))
}

fn red(ui: &egui::Ui) -> egui::Color32 {
    shade(ui, (220, 60, 60), (185, 28, 28))
}

/// A button or menu label with its icon in front.
fn ib(icon: &str, text: &str) -> String {
    format!("{icon}  {text}")
}

/// A section heading inside a page.
fn section(ui: &mut egui::Ui, icon: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.label(egui::RichText::new(icon).size(17.0).color(accent(ui)));
        ui.label(egui::RichText::new(text).strong());
    });
}

/// The heading at the top of a page or dialog.
fn page_title(ui: &mut egui::Ui, icon: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        ui.label(egui::RichText::new(icon).size(24.0).color(accent(ui)));
        ui.label(egui::RichText::new(text).heading().strong());
    });
}

/// The application mark, used when the icon theme has no picture for the application: a
/// microphone on a rounded accent tile.
fn drawn_logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let tile = accent(ui);
    let painter = ui.painter();
    let unit = size / 40.0;
    let white = egui::Color32::WHITE;
    let at = |x: f32, y: f32| rect.min + egui::vec2(x * unit, y * unit);
    painter.rect_filled(rect, 10.0 * unit, tile);
    painter.rect_filled(egui::Rect::from_min_max(at(15.5, 8.0), at(24.5, 23.0)), 4.5 * unit, white);
    let stroke = egui::Stroke::new(2.2 * unit, white);
    let cradle: Vec<egui::Pos2> = (0..=16)
        .map(|step| {
            let angle = std::f32::consts::PI * step as f32 / 16.0;
            at(20.0 - 8.0 * angle.cos(), 19.5 + 8.0 * angle.sin())
        })
        .collect();
    painter.add(egui::Shape::line(cradle, stroke));
    painter.line_segment([at(20.0, 27.5), at(20.0, 32.0)], stroke);
    painter.line_segment([at(15.0, 32.0), at(25.0, 32.0)], stroke);
}

/// What the loaded model will recognise, for the status block: `sk,en` becomes
/// "Languages: Slovak, English". Nothing when the service did not report it.
fn languages_line(langs: &str, translating: bool) -> Option<String> {
    let mut line = match langs {
        "" => return None,
        "auto" => format!("{}: {}", t("Language"), t("automatic — the model decides")),
        codes => {
            let names: Vec<String> = codes.split(',').map(language_name).collect();
            let word = if names.len() == 1 { t("Language") } else { t("Languages") };
            format!("{word}: {}", names.join(", "))
        }
    };
    if translating {
        line.push_str("  ·  ");
        line.push_str(t("translated to English"));
    }
    Some(line)
}

/// Reads the service's `last-test` reply: `ok <number> <text>`.
fn parse_test(reply: &str) -> Option<(u64, String)> {
    let rest = reply.strip_prefix("ok ")?;
    let (number, text) = rest.split_once(' ').unwrap_or((rest, ""));
    Some((number.parse().ok()?, text.to_string()))
}

/// Whether test recording `number` has not been added to the field yet; remembers it. A
/// number going backwards means the service restarted, which is not a new recording.
fn is_new_test(shown: &mut Option<u64>, number: u64) -> bool {
    let new = shown.is_some_and(|seen| number > seen);
    *shown = Some(number);
    new
}

/// Adds a transcript after what is already in the field, separated by one space.
fn append_transcript(field: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !field.is_empty() && !field.ends_with(char::is_whitespace) {
        field.push(' ');
    }
    field.push_str(text);
}

/// The transcript field on the Dictation page. It edits the text in place, so corrections
/// stay until the next transcript arrives and Copy takes the corrected text.
fn transcript_box(ui: &mut egui::Ui, text: &mut String) -> egui::Response {
    ui.add(
        egui::TextEdit::multiline(text)
            .id_salt("transcript")
            .desired_rows(9)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(10, 8))
            .hint_text(t("The transcript appears here.")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame showing only the transcript field, with `events` as input.
    fn frame(ctx: &egui::Context, text: &mut String, focus: bool, events: Vec<egui::Event>) {
        let input = egui::RawInput { events, focused: true, ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            let response = transcript_box(ui, text);
            if focus {
                response.request_focus();
            }
        });
    }

    #[test]
    fn status_names_the_recognised_languages() {
        assert_eq!(languages_line("sk", false).as_deref(), Some("Language: Slovak"));
        assert_eq!(languages_line("sk,en,cs", false).as_deref(), Some("Languages: Slovak, English, Czech"));
        assert_eq!(languages_line("auto", false).as_deref(), Some("Language: automatic — the model decides"));
        assert_eq!(languages_line("de", true).as_deref(), Some("Language: German  ·  translated to English"));
        // A service that does not report languages shows nothing rather than a guess.
        assert_eq!(languages_line("", false), None);
    }

    #[test]
    fn each_test_recording_is_added_after_the_existing_text() {
        let mut field = String::new();
        append_transcript(&mut field, "Prvá veta.");
        assert_eq!(field, "Prvá veta.");
        append_transcript(&mut field, " Druhá veta. ");
        assert_eq!(field, "Prvá veta. Druhá veta.");
        // Text the user ended with a line break or a space gets no extra space.
        field.push('\n');
        append_transcript(&mut field, "Tretia.");
        assert_eq!(field, "Prvá veta. Druhá veta.\nTretia.");
        // A recording without speech changes nothing.
        append_transcript(&mut field, "  ");
        assert_eq!(field, "Prvá veta. Druhá veta.\nTretia.");
    }

    #[test]
    fn a_recording_is_added_once_even_when_the_words_repeat() {
        let mut shown = None;
        // What the service already had when the window opened is not a new recording.
        assert!(!is_new_test(&mut shown, 3));
        assert!(!is_new_test(&mut shown, 3));
        assert!(is_new_test(&mut shown, 4));
        assert!(!is_new_test(&mut shown, 4));
        // The same words again are still a new recording: the number moved.
        assert!(is_new_test(&mut shown, 5));
        // A restarted service counts from zero; that is not a recording, the next one is.
        assert!(!is_new_test(&mut shown, 0));
        assert!(is_new_test(&mut shown, 1));
    }

    #[test]
    fn last_test_reply_is_parsed_with_and_without_text() {
        assert_eq!(parse_test("ok 2 dobrý deň"), Some((2, "dobrý deň".to_string())));
        assert_eq!(parse_test("ok 0 "), Some((0, String::new())));
        assert_eq!(parse_test("ok 0"), Some((0, String::new())));
        assert_eq!(parse_test("error unknown command 'last-test'"), None);
    }

    #[test]
    fn transcript_can_be_edited_and_edits_persist() {
        let ctx = egui::Context::default();
        let mut text = String::from("dobry den");
        frame(&ctx, &mut text, true, vec![]);
        // Typing lands at the end of the transcript (the cursor starts there on focus).
        frame(&ctx, &mut text, false, vec![egui::Event::Text(" svet".into())]);
        assert_eq!(text, "dobry den svet");
        // Backspace removes a character, and the result survives frames without input.
        let backspace = egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut text, false, vec![backspace]);
        frame(&ctx, &mut text, false, vec![]);
        frame(&ctx, &mut text, false, vec![]);
        assert_eq!(text, "dobry den sve");
    }
}

/// Opens the window on `page` as its own process (used by the tray menu). When a window is
/// already open, the new process hands the request to it and ends.
pub fn spawn_window(page: &str) -> Result<(), String> {
    let exe = config::self_exe();
    let mut child = Command::new(&exe)
        .args(["gui", page])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("{}: {error}", exe.display()))?;
    // Reap it when it closes, so the service does not collect dead children.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn page_named(name: &str) -> Option<Page> {
    match name {
        "dictation" => Some(Page::Dictation),
        "models" => Some(Page::Models),
        "dictionary" => Some(Page::Dictionary),
        "settings" => Some(Page::Settings),
        _ => None,
    }
}

/// Requests from later starts of the program: the page each one asked for.
type Requests = Arc<Mutex<Vec<String>>>;

/// Listens for later starts. Returns `None` when another window already took the request.
fn claim_window(page: &str) -> Option<(std::os::unix::net::UnixListener, std::path::PathBuf)> {
    use std::io::Write;
    use std::os::unix::net::{UnixListener, UnixStream};
    let path = config::window_socket_path();
    // The self-check hook always opens its own window, so screenshots never land elsewhere.
    let own_window = std::env::var_os("OSTT_GUI_SHOT").is_some() && std::env::var_os("OSTT_GUI_SINGLE").is_none();
    if !own_window {
        if let Ok(mut open_window) = UnixStream::connect(&path) {
            if writeln!(open_window, "show {page}").is_ok() {
                return None;
            }
        }
    }
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path).ok().map(|listener| (listener, path))
}

pub fn run(page: Option<&str>) -> Result<(), String> {
    crate::inject::ensure_session_env();
    i18n::init();
    let page = page.unwrap_or("").to_string();
    let Some((listener, socket)) = claim_window(&page) else { return Ok(()) };
    let requests: Requests = Arc::new(Mutex::new(Vec::new()));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(t("Offline speech to text"))
            .with_app_id("ostt")
            .with_inner_size([940.0, 820.0])
            .with_min_inner_size([780.0, 520.0]),
        ..Default::default()
    };
    let inbox = requests.clone();
    let result = eframe::run_native(
        "ostt",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                for stream in listener.incoming().flatten() {
                    let mut line = String::new();
                    if std::io::BufReader::new(stream).read_line(&mut line).is_ok() {
                        if let Some(page) = line.trim().strip_prefix("show") {
                            lock(&inbox).push(page.trim().to_string());
                            ctx.request_repaint();
                        }
                    }
                }
            });
            let mut app = App::new(cc);
            if let Some(page) = page_named(&page) {
                app.page = page;
            }
            app.requests = requests;
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string());
    let _ = std::fs::remove_file(socket);
    result
}

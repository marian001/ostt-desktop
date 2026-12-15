//! The language of the application itself (window, tray menu, notifications), kept apart
//! from the languages that are recognised in speech.
//!
//! English text is the key. A text without a translation is shown in English, so a missing
//! entry is never a blank label.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// Values of the `ui_language` setting with the name shown for each. Language names stay in
/// their own language so they can be found whatever the current one is.
pub const CHOICES: &[(&str, &str)] = &[("system", "System language"), ("en", "English"), ("sk", "Slovenčina")];

const ENGLISH: u8 = 0;
const SLOVAK: u8 = 1;
static CURRENT: AtomicU8 = AtomicU8::new(ENGLISH);

/// `system` follows the session locale (`LC_ALL`, `LC_MESSAGES`, `LANG`, in that order).
fn resolve(setting: &str, locale: &str) -> u8 {
    let code = if setting == "system" || setting.is_empty() { locale } else { setting };
    if code.to_ascii_lowercase().starts_with("sk") { SLOVAK } else { ENGLISH }
}

fn session_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// Reads the setting again; called at start and whenever the setting changes.
pub fn init() {
    let setting = crate::config::Config::load().get("ui_language");
    CURRENT.store(resolve(&setting, &session_locale()), Ordering::Relaxed);
}

fn slovak() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| SLOVAK_TEXTS.iter().copied().collect())
}

/// The text in the application language.
pub fn t(english: &'static str) -> &'static str {
    match CURRENT.load(Ordering::Relaxed) {
        SLOVAK => slovak().get(english).copied().unwrap_or(english),
        _ => english,
    }
}

/// Like [`t`] for a text with `{name}` placeholders.
pub fn tf(english: &'static str, values: &[(&str, &str)]) -> String {
    let mut text = t(english).to_string();
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// A language's name in the application language, when it differs from the English one.
pub fn language_name(code: &str) -> Option<&'static str> {
    if CURRENT.load(Ordering::Relaxed) != SLOVAK {
        return None;
    }
    SLOVAK_LANGUAGE_NAMES.iter().find(|(known, _)| *known == code).map(|(_, name)| *name)
}

const SLOVAK_LANGUAGE_NAMES: &[(&str, &str)] = &[
    ("bg", "bulharčina"),
    ("hr", "chorvátčina"),
    ("cs", "čeština"),
    ("da", "dánčina"),
    ("nl", "holandčina"),
    ("en", "angličtina"),
    ("et", "estónčina"),
    ("fi", "fínčina"),
    ("fr", "francúzština"),
    ("de", "nemčina"),
    ("el", "gréčtina"),
    ("hu", "maďarčina"),
    ("it", "taliančina"),
    ("lv", "lotyština"),
    ("lt", "litovčina"),
    ("mt", "maltčina"),
    ("pl", "poľština"),
    ("pt", "portugalčina"),
    ("ro", "rumunčina"),
    ("sk", "slovenčina"),
    ("sl", "slovinčina"),
    ("es", "španielčina"),
    ("sv", "švédčina"),
    ("ru", "ruština"),
    ("uk", "ukrajinčina"),
    ("no", "nórčina"),
    ("sr", "srbčina"),
    ("tr", "turečtina"),
    ("ja", "japončina"),
    ("zh", "čínština"),
    ("ko", "kórejčina"),
    ("ar", "arabčina"),
    ("he", "hebrejčina"),
    ("hi", "hindčina"),
    ("ca", "katalánčina"),
    ("is", "islandčina"),
    ("be", "bieloruština"),
    ("bs", "bosniačtina"),
    ("mk", "macedónčina"),
    ("sq", "albánčina"),
    ("la", "latinčina"),
    ("vi", "vietnamčina"),
    ("th", "thajčina"),
    ("id", "indonézština"),
    ("fa", "perzština"),
];

const SLOVAK_TEXTS: &[(&str, &str)] = &[
    ("Service not running", "Služba nebeží"),
    ("Recording", "Nahrávam"),
    ("Transcribing", "Prepisujem"),
    ("Loading model", "Načítavam model"),
    ("Model not loaded", "Model nie je načítaný"),
    ("Ready", "Pripravené"),
    ("Model", "Model"),
    ("The background service keeps the model loaded and listens for the shortcut.", "Služba na pozadí drží model načítaný a čaká na klávesovú skratku."),
    ("Start service", "Spustiť službu"),
    ("Could not start ostt.service — run ./install.sh first.", "Službu ostt.service sa nepodarilo spustiť — najprv spustite ./install.sh."),
    ("Canary needs a language. Without one it may translate into English — set it under Settings.", "Canary potrebuje jazyk. Bez neho môže prekladať do angličtiny — nastavte ho v Nastaveniach."),
    ("Try it", "Vyskúšajte"),
    ("A test recording shows the text here and types nothing.", "Skúšobná nahrávka zobrazí text tu a nikam ho nepíše."),
    ("Finish and transcribe", "Dokončiť a prepísať"),
    ("Start test recording", "Spustiť skúšobnú nahrávku"),
    ("Discard", "Zahodiť"),
    ("Transcribe a file…", "Prepísať súbor…"),
    ("Transcribing file…", "Prepisujem súbor…"),
    ("Copy", "Kopírovať"),
    ("Clear", "Vymazať"),
    ("Keyboard shortcut", "Klávesová skratka"),
    ("starts and finishes dictation.", "spúšťa a ukončuje diktovanie."),
    ("None set; dictation starts from the tray icon.", "Nie je nastavená; diktovanie sa spúšťa ikonou na paneli."),
    ("Change…", "Zmeniť…"),
    ("Choose an audio file", "Vyberte zvukový súbor"),
    ("Speech models", "Modely reči"),
    ("Downloads come from huggingface.co/handy-computer and are installed only when size and SHA-256 match.", "Modely sa sťahujú z huggingface.co/handy-computer a nainštalujú sa, len ak sedí veľkosť aj SHA-256."),
    ("Download of {file} failed; press Download again to resume.", "Sťahovanie súboru {file} zlyhalo; stlačte Stiahnuť znova a bude pokračovať."),
    ("In use", "Používa sa"),
    ("Cancel", "Zrušiť"),
    ("Use", "Použiť"),
    ("Really remove", "Naozaj odstrániť"),
    ("Keep", "Ponechať"),
    ("Remove", "Odstrániť"),
    ("Download", "Stiahnuť"),
    ("SK = the catalogue lists Slovak for this model.", "SK = katalóg pri tomto modeli uvádza slovenčinu."),
    ("Dictionary", "Slovník"),
    ("Preferred words", "Preferované slová"),
    ("One word or phrase per line. A close spelling in the transcript is replaced by yours. Up to 128 entries.", "Jedno slovo alebo fráza na riadok. Podobný zápis v prepise sa nahradí vaším. Najviac 128 položiek."),
    ("Save words", "Uložiť slová"),
    ("Exact corrections", "Presné opravy"),
    ("One rule per line: what was heard => what to write. Up to 32 rules; digits must stay the same on both sides.", "Jedno pravidlo na riadok: čo bolo počuť => čo napísať. Najviac 32 pravidiel; číslice musia byť na oboch stranách rovnaké."),
    ("Save corrections", "Uložiť opravy"),
    ("Both lists apply from the next dictation; no restart needed.", "Oba zoznamy platia od ďalšieho diktovania; reštart netreba."),
    ("Settings", "Nastavenia"),
    ("Dictation", "Diktovanie"),
    ("Models", "Modely"),
    ("Dictation shortcut", "Skratka diktovania"),
    ("Press the shortcut…   (Esc cancels)", "Stlačte skratku…   (Esc zruší)"),
    ("None — click to set", "Žiadna — kliknutím nastavíte"),
    ("On this desktop, bind `ostt toggle` in the keyboard settings.", "Na tomto prostredí priraďte `ostt toggle` v nastaveniach klávesnice."),
    ("Without a shortcut, dictation starts from the tray icon.", "Bez skratky sa diktovanie spúšťa ikonou na paneli."),
    ("Press it once to start dictating and again to finish.", "Jedným stlačením diktovanie spustíte, ďalším ukončíte."),
    ("Spoken languages", "Jazyky reči"),
    ("Automatic", "Automaticky"),
    ("click to choose", "kliknutím vyberiete"),
    ("Compute device", "Výpočtové zariadenie"),
    ("Automatic (integrated GPU first)", "Automaticky (najprv integrovaná grafika)"),
    ("Microphone", "Mikrofón"),
    ("System default", "Predvolený v systéme"),
    ("Insert text by", "Vkladanie textu"),
    ("Typing into the focused window", "Písaním do aktívneho okna"),
    ("Clipboard, then Ctrl+V", "Schránka a potom Ctrl+V"),
    ("Clipboard only", "Len schránka"),
    ("Stop after silence", "Zastaviť po tichu"),
    ("Off — I press the shortcut again", "Vypnuté — skratku stlačím znova"),
    ("2 seconds", "2 sekundy"),
    ("3 seconds", "3 sekundy"),
    ("5 seconds", "5 sekúnd"),
    ("Add a space after inserted text", "Za vložený text pridať medzeru"),
    ("Translate speech to English (Whisper models)", "Prekladať reč do angličtiny (modely Whisper)"),
    ("Application", "Aplikácia"),
    ("Application language", "Jazyk aplikácie"),
    ("System language", "Jazyk systému"),
    ("The language of this window, the tray menu and notifications. Spoken languages are set above.", "Jazyk tohto okna, ponuky na paneli a oznámení. Jazyky reči sa nastavujú vyššie."),
    ("Appearance", "Vzhľad"),
    ("System setting", "Podľa systému"),
    ("Light", "Svetlý"),
    ("Dark", "Tmavý"),
    ("Startup", "Spustenie"),
    ("Start the service when I log in", "Spustiť službu po prihlásení"),
    ("Could not change the login setting — run ./install.sh first.", "Nastavenie spustenia sa nepodarilo zmeniť — najprv spustite ./install.sh."),
    ("Notifications", "Oznámenia"),
    ("Recording, result and errors", "Nahrávanie, výsledok a chyby"),
    ("Errors only", "Len chyby"),
    ("None", "Žiadne"),
    ("Settings file", "Súbor s nastaveniami"),
    ("Offline speech to text", "Offline prevod reči na text"),
    ("{key} cannot be used in a shortcut. Try another key.", "Kláves {key} sa v skratke nedá použiť. Skúste iný."),
    ("{combo} now starts and finishes dictation.", "{combo} teraz spúšťa a ukončuje diktovanie."),
    ("The download did not finish. Check the internet connection and try again.", "Sťahovanie sa nedokončilo. Skontrolujte pripojenie na internet a skúste znova."),
    ("Languages", "Jazyky"),
    ("Languages the loaded model supports.", "Jazyky, ktoré načítaný model podporuje."),
    ("All known languages; the model may not support each one.", "Všetky známe jazyky; model nemusí podporovať každý."),
    ("Tick the languages you dictate in.", "Zaškrtnite jazyky, v ktorých diktujete."),
    ("Search", "Hľadať"),
    ("No language matches the search.", "Hľadaniu nezodpovedá žiadny jazyk."),
    ("Nothing ticked: the model decides the language itself.", "Nič nie je zaškrtnuté: jazyk určí model sám."),
    ("Recognition is fixed to {names}.", "Rozpoznáva sa len tento jazyk: {names}."),
    ("Each recording is matched to one of: {names}.", "Každá nahrávka sa priradí k jednému z jazykov: {names}."),
    ("Canary needs a language; without one it may translate into English.", "Canary potrebuje jazyk; bez neho môže prekladať do angličtiny."),
    ("Parakeet picks the language itself and ignores this list.", "Parakeet si jazyk určuje sám a tento zoznam ignoruje."),
    ("Language detector needed", "Je potrebný detektor jazyka"),
    ("With several languages, a small detector picks the right one for each recording. It is a one-time {size} download and works offline afterwards.", "Pri viacerých jazykoch malý detektor vyberie pre každú nahrávku ten správny. Stiahne sa raz ({size}) a potom funguje offline."),
    ("Downloading — your languages are applied when it finishes.", "Sťahujem — jazyky sa použijú hneď po dokončení."),
    ("Eight languages is the limit.", "Najviac osem jazykov."),
    ("Apply", "Použiť"),
    ("Download detector and apply", "Stiahnuť detektor a použiť"),
    ("Try again", "Skúsiť znova"),
    ("Could not start the download.", "Sťahovanie sa nepodarilo spustiť."),
    ("Untick all", "Zrušiť všetky"),
    ("Could not save: {error}", "Nepodarilo sa uložiť: {error}"),
    ("Saved.", "Uložené."),
    ("Saved, but not in effect: a line is too long, repeated or malformed.", "Uložené, ale neplatí: niektorý riadok je pridlhý, opakuje sa alebo má zlý tvar."),
    ("Dismiss", "Zavrieť"),
    ("Language", "Jazyk"),
    ("automatic — the model decides", "automaticky — určí model"),
    ("translated to English", "preklad do angličtiny"),
    ("The transcript appears here.", "Prepis sa zobrazí tu."),
    ("Finish dictation", "Ukončiť diktovanie"),
    ("Start dictation", "Spustiť diktovanie"),
    ("Discard recording", "Zahodiť nahrávku"),
    ("Copy last transcript", "Kopírovať posledný prepis"),
    ("Settings…", "Nastavenia…"),
    ("Open application", "Otvoriť aplikáciu"),
    ("Could not open the window", "Okno sa nepodarilo otvoriť"),
    ("Reload model and settings", "Znova načítať model a nastavenia"),
    ("Quit", "Ukončiť"),
    ("recording", "nahrávam"),
    ("transcribing", "prepisujem"),
    ("loading", "načítavam"),
    ("error", "chyba"),
    ("idle", "pripravené"),
    ("OSTT: model not loaded", "OSTT: model nie je načítaný"),
    ("● Recording", "● Nahrávam"),
    ("Press the shortcut again to finish.", "Ďalším stlačením skratky ukončíte."),
    ("✓ Dictation", "✓ Diktovanie"),
    ("No speech recognised", "Nerozpoznaná žiadna reč"),
    ("Dictation failed", "Diktovanie zlyhalo"),
    ("… Transcribing", "… Prepisujem"),
    ("Recording discarded", "Nahrávka zahodená"),
    ("typed", "napísané"),
    ("pasted", "vložené"),
    ("copied to the clipboard", "skopírované do schránky"),
    ("printed", "vypísané"),
    ("{combo} is reserved by the system.", "{combo} je vyhradená pre systém."),
    ("{combo} switches to a text console.", "{combo} prepína do textovej konzoly."),
    ("{combo} is already a desktop shortcut ({action}).", "{combo} je už skratkou prostredia ({action})."),
    ("{combo} is used by applications ({meaning}). {advice}", "{combo} používajú aplikácie ({meaning}). {advice}"),
    ("{combo} would fire while typing. {advice}", "{combo} by sa spúšťala pri písaní. {advice}"),
    ("{combo} is left to applications (menus, editing, tabs). {advice}", "{combo} je ponechaná aplikáciám (ponuky, úpravy, karty). {advice}"),
    ("Add Super, or use Ctrl+Alt.", "Pridajte Super alebo použite Ctrl+Alt."),
    ("Paste", "Prilepiť"),
    ("Cut", "Vystrihnúť"),
    ("Undo", "Späť"),
    ("Redo", "Znova"),
    ("Select all", "Vybrať všetko"),
    ("Save", "Uložiť"),
    ("Find", "Hľadať"),
    ("Print", "Tlač"),
    ("New", "Nový"),
    ("Open", "Otvoriť"),
    ("Close tab", "Zavrieť kartu"),
    ("New tab", "Nová karta"),
    ("Reload", "Obnoviť"),
    ("Copy in terminals", "Kopírovať v termináli"),
    ("Paste in terminals", "Prilepiť v termináli"),
    ("Reopen closed tab", "Znova otvoriť zavretú kartu"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_setting_follows_the_locale_and_an_explicit_one_overrides_it() {
        assert_eq!(resolve("system", "sk_SK.UTF-8"), SLOVAK);
        assert_eq!(resolve("system", "en_US.UTF-8"), ENGLISH);
        assert_eq!(resolve("", ""), ENGLISH);
        assert_eq!(resolve("sk", "en_US.UTF-8"), SLOVAK);
        assert_eq!(resolve("en", "sk_SK.UTF-8"), ENGLISH);
        // An unknown language falls back to English rather than to blank labels.
        assert_eq!(resolve("de", "sk_SK.UTF-8"), ENGLISH);
    }

    #[test]
    fn slovak_texts_are_unique_filled_and_keep_their_placeholders() {
        let placeholders = |text: &str| {
            let mut found: Vec<String> = text
                .split('{')
                .skip(1)
                .filter_map(|rest| rest.split_once('}').map(|(name, _)| name.to_string()))
                .collect();
            found.sort();
            found
        };
        assert_eq!(slovak().len(), SLOVAK_TEXTS.len(), "a text is listed twice");
        for (english, translated) in SLOVAK_TEXTS {
            assert!(!translated.trim().is_empty(), "empty translation of {english:?}");
            assert_eq!(placeholders(english), placeholders(translated), "placeholders differ in {english:?}");
        }
    }

    #[test]
    fn every_text_the_window_shows_has_a_slovak_version() {
        // Texts are marked in the source as t("...") or tf("..."); collect them and look each up.
        let mut missing = Vec::new();
        for source in [include_str!("gui.rs"), include_str!("tray.rs"), include_str!("daemon.rs"), include_str!("shortcut.rs")] {
            let source = source.split("#[cfg(test)]").next().unwrap_or("");
            for marker in ["t(\"", "tf(\""] {
                for (index, _) in source.match_indices(marker) {
                    let before = source[..index].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = &source[index + marker.len()..];
                    let mut end = 0;
                    let bytes = rest.as_bytes();
                    while end < bytes.len() && bytes[end] != b'"' {
                        end += if bytes[end] == b'\\' { 2 } else { 1 };
                    }
                    let key = rest[..end].replace("\\\"", "\"");
                    if !slovak().contains_key(key.as_str()) && !CHOICES.iter().any(|(_, label)| *label == key) {
                        missing.push(key);
                    }
                }
            }
        }
        assert!(missing.is_empty(), "no Slovak text for: {missing:#?}");
    }
}

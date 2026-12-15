//! How the window looks: light or dark, and the application icon shown as the logo.
//!
//! The logo is the icon the desktop shows for the application (dock, launcher), looked up in
//! the user's icon theme, so the two are the same picture whatever theme is in use.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Icon name of the application; `dist/ostt.desktop` names the same one.
pub const APP_ICON: &str = "audio-input-microphone";

/// Values of the `theme` setting with the name shown for each.
pub const CHOICES: &[(&str, &str)] = &[("system", "System setting"), ("light", "Light"), ("dark", "Dark")];

static SYSTEM_DARK: AtomicBool = AtomicBool::new(true);

/// Whether the window should be dark for this `theme` setting.
pub fn wants_dark(setting: &str) -> bool {
    resolve(setting, SYSTEM_DARK.load(Ordering::Relaxed))
}

fn resolve(setting: &str, system_dark: bool) -> bool {
    match setting {
        "light" => false,
        "dark" => true,
        _ => system_dark,
    }
}

/// Asks the desktop again whether it is in dark mode. Cheap enough to call every few seconds,
/// so a change of the system setting reaches an open window.
pub fn refresh_system() {
    if let Some(dark) = system_dark() {
        SYSTEM_DARK.store(dark, Ordering::Relaxed);
    }
}

fn config_home() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
    }
}

/// COSMIC keeps the answer in a file; other desktops answer through the settings portal.
fn system_dark() -> Option<bool> {
    let cosmic = config_home().join("cosmic/com.system76.CosmicTheme.Mode/v1/is_dark");
    if let Ok(value) = std::fs::read_to_string(cosmic) {
        return Some(value.trim() == "true");
    }
    let output = Command::new("busctl")
        .args(["--user", "call", "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop"])
        .args(["org.freedesktop.portal.Settings", "Read", "ss", "org.freedesktop.appearance", "color-scheme"])
        .output()
        .ok()?;
    portal_dark(&String::from_utf8_lossy(&output.stdout))
}

/// The portal's `color-scheme`: 1 = prefer dark, 2 = prefer light, 0 = no preference.
fn portal_dark(reply: &str) -> Option<bool> {
    match reply.split_whitespace().last()? {
        "1" => Some(true),
        "2" => Some(false),
        _ => None,
    }
}

/// The icon theme in use and the themes it inherits from, in lookup order.
fn theme_chain(roots: &[PathBuf]) -> Vec<String> {
    let mut chain: Vec<String> = Vec::new();
    let cosmic = config_home().join("cosmic/com.system76.CosmicTk/v1/icon_theme");
    if let Ok(name) = std::fs::read_to_string(cosmic) {
        chain.push(name.trim().trim_matches('"').to_string());
    }
    if let Ok(output) = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "icon-theme"]).output() {
        chain.push(String::from_utf8_lossy(&output.stdout).trim().trim_matches('\'').to_string());
    }
    let mut index = 0;
    while index < chain.len() && chain.len() < 16 {
        for root in roots {
            if let Ok(text) = std::fs::read_to_string(root.join(&chain[index]).join("index.theme")) {
                for parent in inherits(&text) {
                    if !chain.contains(&parent) {
                        chain.push(parent);
                    }
                }
                break;
            }
        }
        index += 1;
    }
    chain.push("hicolor".into());
    chain.retain(|name| !name.is_empty());
    chain
}

fn inherits(index_theme: &str) -> Vec<String> {
    index_theme
        .lines()
        .find_map(|line| line.strip_prefix("Inherits="))
        .map(|list| list.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect())
        .unwrap_or_default()
}

/// How good a file is as the picture for the logo: scalable first, then the largest bitmap.
fn rank(path: &Path) -> u32 {
    let text = path.to_string_lossy();
    if text.ends_with(".svg") && text.contains("scalable") {
        return 100_000;
    }
    let size = text
        .split('/')
        .filter_map(|part| part.split('x').next().and_then(|number| number.parse::<u32>().ok()))
        .max()
        .unwrap_or(0);
    size + if text.ends_with(".svg") { 1 } else { 0 }
}

fn collect(dir: &Path, depth: u32, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect(&path, depth - 1, found);
            }
        } else if path.file_stem().is_some_and(|stem| stem == APP_ICON)
            && path.extension().is_some_and(|ext| ext == "svg" || ext == "png")
        {
            found.push(path);
        }
    }
}

fn icon_file() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut roots = vec![home.join(".local/share/icons"), home.join(".icons")];
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    roots.extend(data_dirs.split(':').filter(|dir| !dir.is_empty()).map(|dir| Path::new(dir).join("icons")));
    for theme in theme_chain(&roots) {
        let mut found = Vec::new();
        for root in &roots {
            collect(&root.join(&theme), 3, &mut found);
        }
        if let Some(best) = found.into_iter().max_by_key(|path| rank(path)) {
            return Some(best);
        }
    }
    None
}

/// The application icon as pixels (premultiplied RGBA, `side` × `side`), or `None` when the
/// icon theme has none; the caller then draws its own mark.
pub fn app_icon(side: u32) -> Option<Vec<u8>> {
    let path = icon_file()?;
    let data = std::fs::read(&path).ok()?;
    if path.extension().is_some_and(|ext| ext == "svg") {
        render_svg(&data, side)
    } else {
        decode_png(&data, side)
    }
}

fn render_svg(data: &[u8], side: u32) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let mut pixmap = tiny_skia::Pixmap::new(side, side)?;
    let offset_x = (side as f32 - size.width() * scale) / 2.0;
    let offset_y = (side as f32 - size.height() * scale) / 2.0;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap.take())
}

/// A bitmap icon, resampled to `side` by nearest neighbour (they are only a fallback).
fn decode_png(data: &[u8], side: u32) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    if info.color_type != png::ColorType::Rgba || info.width == 0 || info.height == 0 {
        return None;
    }
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let source = ((y * info.height / side) * info.width + x * info.width / side) as usize * 4;
            let alpha = buffer[source + 3] as u32;
            for channel in 0..3 {
                out.push((buffer[source + channel] as u32 * alpha / 255) as u8);
            }
            out.push(alpha as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_setting_overrides_the_system_and_system_follows_it() {
        assert!(resolve("dark", false));
        assert!(!resolve("light", true));
        assert!(resolve("system", true));
        assert!(!resolve("system", false));
        // An unknown value behaves like `system` rather than forcing a look.
        assert!(!resolve("", false));
    }

    #[test]
    fn portal_reply_is_read_and_no_preference_changes_nothing() {
        assert_eq!(portal_dark("v v u 1"), Some(true));
        assert_eq!(portal_dark("v v u 2"), Some(false));
        assert_eq!(portal_dark("v v u 0"), None);
        assert_eq!(portal_dark(""), None);
    }

    #[test]
    fn the_logo_and_the_launcher_use_the_same_icon_name() {
        let entry = include_str!("../dist/ostt.desktop");
        assert!(entry.lines().any(|line| line == format!("Icon={APP_ICON}")), "dist/ostt.desktop names another icon");
    }

    #[test]
    fn scalable_icons_win_then_the_largest_bitmap() {
        let scalable = Path::new("/usr/share/icons/Cosmic/scalable/devices/audio-input-microphone.svg");
        let large = Path::new("/usr/share/icons/Pop/256x256/devices/audio-input-microphone.svg");
        let small = Path::new("/usr/share/icons/gnome/48x48/devices/audio-input-microphone.png");
        assert!(rank(scalable) > rank(large));
        assert!(rank(large) > rank(small));
        assert_eq!(inherits("[Icon Theme]\nName=COSMIC\nInherits=Pop,hicolor\n"), ["Pop", "hicolor"]);
        assert!(inherits("[Icon Theme]\nName=x\n").is_empty());
    }

    #[test]
    fn an_svg_icon_renders_to_the_requested_size() {
        let svg = br##"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
        let pixels = render_svg(svg, 8).expect("renders");
        assert_eq!(pixels.len(), 8 * 8 * 4);
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
    }
}

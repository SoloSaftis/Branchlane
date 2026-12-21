// KDE color roles shared by the editor and Git client.
use eframe::egui::{self, Color32 as C, Context, Ui};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub window: C,
    pub view: C,
    pub alternate: C,
    pub header: C,
    pub text: C,
    pub muted: C,
    pub button: C,
    pub button_text: C,
    pub selection: C,
    pub selected_text: C,
    pub accent: C,
    pub hover: C,
    pub positive: C,
    pub negative: C,
    pub link: C,
    pub dark: bool,
}
fn breeze(dark: bool) -> Palette {
    let rgb = C::from_rgb;
    let (window, view, header, text, muted, button) = if dark {
        (
            rgb(49, 54, 59),
            rgb(35, 38, 41),
            rgb(42, 46, 50),
            rgb(239, 240, 241),
            rgb(161, 169, 177),
            rgb(49, 54, 59),
        )
    } else {
        (
            rgb(239, 240, 241),
            C::WHITE,
            rgb(222, 224, 226),
            rgb(35, 38, 41),
            rgb(100, 110, 120),
            rgb(252, 252, 252),
        )
    };
    let accent = rgb(61, 174, 233);
    Palette {
        window,
        view,
        alternate: window,
        header,
        text,
        muted,
        button,
        button_text: text,
        selection: accent,
        selected_text: C::WHITE,
        accent,
        hover: accent,
        positive: rgb(39, 174, 96),
        negative: rgb(218, 68, 83),
        link: rgb(41, 128, 185),
        dark,
    }
}
use std::{
    cell::RefCell,
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
type Map = BTreeMap<String, String>;

fn config() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
}
fn settings() -> PathBuf {
    config().join(env!("CARGO_PKG_NAME")).join("interface.ini")
}
fn parse(s: &str) -> Map {
    let mut out = Map::new();
    let mut section = "";
    for line in s.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
            continue;
        }
        if !line.starts_with(['#', ';'])
            && let Some((k, v)) = line.split_once('=')
        {
            let key = if section.is_empty() {
                k.trim().to_owned()
            } else {
                format!("{section}/{}", k.trim())
            };
            out.insert(key, v.trim().to_owned());
        }
    }
    out
}
fn read(path: &Path) -> Map {
    parse(&fs::read_to_string(path).unwrap_or_default())
}
fn schemes() -> BTreeMap<String, PathBuf> {
    let mut result = BTreeMap::new();
    let user = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share")
        });
    let system =
        env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for base in std::iter::once(user).chain(env::split_paths(&system)) {
        for entry in fs::read_dir(base.join("color-schemes"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "colors")
                && let Some(n) = path.file_stem().and_then(|s| s.to_str())
                && !n.contains(['\n', '\r'])
            {
                result.entry(n.to_owned()).or_insert(path);
            }
        }
    }
    result
}
fn color(s: &str) -> Option<C> {
    if let Some(hex) = s.strip_prefix('#').filter(|h| h.len() == 6) {
        let v = u32::from_str_radix(hex, 16).ok()?;
        return Some(C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    let mut it = s.split(',').map(|n| n.trim().parse::<u8>().ok());
    Some(C::from_rgb(it.next()??, it.next()??, it.next()??))
}
fn resolve(m: &Map, dark: bool) -> Palette {
    let role = |name: &str, fallback: C| m.get(name).and_then(|s| color(s)).unwrap_or(fallback);
    let view = role("Colors:View/BackgroundNormal", breeze(dark).view);
    let dark = (view.r() as u32 * 299 + view.g() as u32 * 587 + view.b() as u32 * 114) < 128000;
    let b = breeze(dark);
    let window = role("Colors:Window/BackgroundNormal", b.window);
    let text = role("Colors:View/ForegroundNormal", b.text);
    Palette {
        dark,
        view,
        window,
        text,
        alternate: role("Colors:View/BackgroundAlternate", window),
        header: role("Colors:Header/BackgroundNormal", window),
        muted: role("Colors:View/ForegroundInactive", b.muted),
        button: role("Colors:Button/BackgroundNormal", window),
        button_text: role("Colors:Button/ForegroundNormal", text),
        selection: role("Colors:Selection/BackgroundNormal", b.selection),
        selected_text: role("Colors:Selection/ForegroundNormal", b.selected_text),
        accent: role("Colors:View/DecorationFocus", b.accent),
        hover: role("Colors:Button/DecorationHover", b.hover),
        positive: role("Colors:View/ForegroundPositive", b.positive),
        negative: role("Colors:View/ForegroundNegative", b.negative),
        link: role("Colors:View/ForegroundLink", b.link),
    }
}
struct State {
    prefs: Map,
    available: BTreeMap<String, PathBuf>,
    current: String,
    palette: Palette,
    fonts: [String; 2],
    last: Instant,
    revision: u64,
    failed: bool,
}
impl State {
    fn new() -> Self {
        let mut state = Self {
            prefs: read(&settings()),
            available: Default::default(),
            current: String::new(),
            palette: breeze(false),
            fonts: Default::default(),
            last: Instant::now(),
            revision: 0,
            failed: false,
        };
        state.reload();
        state
    }
    fn reload(&mut self) {
        self.last = Instant::now();
        let globals = read(&config().join("kdeglobals"));
        self.available = schemes();
        self.current = globals
            .get("General/ColorScheme")
            .cloned()
            .unwrap_or_default();
        let choice = self.prefs.get("scheme").filter(|n| {
            self.available.contains_key(*n) || matches!(n.as_str(), "BreezeLight" | "BreezeDark")
        });
        let name = choice.unwrap_or(&self.current);
        let mut roles = self
            .available
            .get(name)
            .map(|p| read(p))
            .unwrap_or_default();
        if choice.is_none() {
            roles.extend(globals.clone());
        }
        let p = resolve(&roles, name.contains("Dark"));
        let fonts = ["General/font", "General/fixed"]
            .map(|key| globals.get(key).cloned().unwrap_or_default());
        if p != self.palette || fonts != self.fonts {
            self.revision += 1;
            self.palette = p;
            self.fonts = fonts
        }
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::new());}
pub fn palette() -> Palette {
    STATE.with_borrow(|s| s.palette)
}
pub fn get(key: &str) -> Option<String> {
    STATE.with_borrow(|s| s.prefs.get(key).cloned())
}
pub fn set(key: &str, value: impl ToString) {
    let value = value.to_string();
    STATE.with_borrow_mut(|state| {
        if state.prefs.get(key) == Some(&value) {
            return;
        }
        state.prefs.insert(key.into(), value);
        if !cfg!(test) {
            let path = settings();
            let parent = path.parent().unwrap();
            let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
            // Another window may have saved an unrelated option since launch.
            let mut disk = read(&path);
            disk.insert(key.to_owned(), state.prefs[key].clone());
            let data: String = disk.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
            state.failed = fs::create_dir_all(parent)
                .and_then(|_| fs::write(&tmp, data))
                .and_then(|_| fs::rename(tmp, path))
                .is_err();
        }
        if key == "scheme" {
            state.reload()
        }
    });
}
fn load_fonts(specs: &[String; 2]) -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    for (i, family) in [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
        .into_iter()
        .enumerate()
    {
        let name = specs[i]
            .split(',')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(if i == 0 { "sans-serif" } else { "monospace" });
        let Ok(result) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", "--", name])
            .output()
        else {
            continue;
        };
        let Ok(file) = String::from_utf8(result.stdout) else {
            continue;
        };
        if !result.status.success() || !file.ends_with(".ttf") && !file.ends_with(".otf") {
            continue;
        }
        if let Ok(data) = fs::read(file) {
            let key = format!("kde-{i}");
            defs.font_data
                .insert(key.clone(), egui::FontData::from_owned(data).into());
            defs.families.entry(family).or_default().insert(0, key);
        }
    }
    defs
}
pub fn scale() -> u16 {
    get("scale")
        .and_then(|s| s.parse().ok())
        .unwrap_or(100u16)
        .clamp(85, 140)
}
pub fn apply(ctx: &Context) {
    let (rev, p) = STATE.with_borrow_mut(|state| {
        if state.last.elapsed() >= Duration::from_secs(2) {
            state.reload()
        }
        (state.revision, state.palette)
    });
    ctx.request_repaint_after(Duration::from_secs(2));
    let id = egui::Id::unique("desktop-palette");
    if ctx.data(|d| d.get_temp::<u64>(id)) == Some(rev) {
        return;
    }
    let specs = STATE.with_borrow(|s| s.fonts.clone());
    if !cfg!(test) {
        let font_key = id.with("fonts");
        if ctx.data(|d| d.get_temp::<[String; 2]>(font_key)).as_ref() != Some(&specs) {
            ctx.set_fonts(load_fonts(&specs));
            ctx.data_mut(|d| d.insert_temp(font_key, specs.clone()));
        }
    }
    if ctx.data(|d| d.get_temp::<u64>(id)).is_none() {
        ctx.set_zoom_factor(scale() as f32 / 100.);
    }
    ctx.data_mut(|d| d.insert_temp(id, rev));
    ctx.set_theme(if p.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|s| {
        let mut v = if p.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.interact_cursor = None;
        v.panel_fill = p.window;
        v.window_fill = p.window;
        v.extreme_bg_color = p.view;
        v.faint_bg_color = p.alternate;
        v.hyperlink_color = p.link;
        v.weak_text_color = Some(p.muted);
        v.selection.bg_fill = p.selection;
        v.selection.stroke = egui::Stroke::new(1., p.selected_text);
        v.text_cursor.stroke = egui::Stroke::new(1.5, p.text);
        v.window_corner_radius = 10.into();
        v.menu_corner_radius = 7.into();
        let edge = p.window.lerp_to_gamma(p.text, 0.22);
        v.window_stroke = egui::Stroke::new(1., edge);
        let w = &mut v.widgets;
        for (widget, fill, ink, border) in [
            (&mut w.noninteractive, p.window, p.text, edge),
            (
                &mut w.inactive,
                p.button,
                p.button_text,
                p.window.lerp_to_gamma(p.text, 0.13),
            ),
            (
                &mut w.hovered,
                p.button.lerp_to_gamma(p.hover, 0.55),
                p.button_text,
                p.accent,
            ),
            // egui also uses the active foreground for headings on the window.
            (
                &mut w.active,
                p.button.lerp_to_gamma(p.selection, 0.45),
                p.text,
                p.accent,
            ),
            (&mut w.open, p.selection, p.selected_text, p.accent),
        ] {
            widget.fg_stroke = egui::Stroke::new(1.2, ink);
            widget.bg_stroke = egui::Stroke::new(1., border);
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.corner_radius = 5.into();
            widget.expansion = 0.;
        }
        s.visuals = v;
        s.animation_time = 0.08;
        s.interaction.interact_radius = 0.;
        s.spacing.interact_size.y = 24.;
        s.spacing.item_spacing = egui::vec2(8., 4.);
        let size = specs[0]
            .split(',')
            .nth(1)
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(13., |pt| (pt * 4. / 3.).clamp(12., 19.));
        for style in [egui::TextStyle::Body, egui::TextStyle::Button] {
            if let Some(font) = s.text_styles.get_mut(&style) {
                font.size = size;
            }
        }
    });
    ctx.request_repaint();
}
fn scheme_title(name: &str) -> &str {
    match name {
        "BreezeLight" => "Breeze Light",
        "BreezeDark" => "Breeze Dark",
        "" => "Follow KDE",
        _ => name,
    }
}
pub fn preferences(ui: &mut Ui) -> bool {
    let (current, mut names, failed) = STATE.with_borrow(|s| {
        (
            s.current.clone(),
            s.available.keys().cloned().collect::<Vec<_>>(),
            s.failed,
        )
    });
    for n in ["BreezeLight", "BreezeDark"] {
        if !names.iter().any(|v| v == n) {
            names.push(n.into())
        }
    }
    let old = get("scheme")
        .filter(|name| names.contains(name))
        .unwrap_or_default();
    let mut choice = old.clone();
    let mut zoom = scale();
    ui.horizontal_wrapped(|ui| {
        ui.label("Colors");
        egui::ComboBox::from_id_salt("kde-scheme")
            .width(146.)
            .selected_text(scheme_title(&choice))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut choice,
                    String::new(),
                    if current.is_empty() {
                        "Follow KDE".into()
                    } else {
                        format!("Follow KDE ({current})")
                    },
                );
                for name in names {
                    ui.selectable_value(&mut choice, name.clone(), scheme_title(&name));
                }
            })
            .response
            .on_hover_text(format!("Desktop scheme: {}", scheme_title(&current)));
        ui.label("UI size");
        egui::ComboBox::from_id_salt("interface-scale")
            .width(74.)
            .selected_text(format!("{zoom}%"))
            .show_ui(ui, |ui| {
                for n in [85, 90, 100, 110, 120, 125, 140] {
                    ui.selectable_value(&mut zoom, n, format!("{n}%"));
                }
            });
        if failed {
            ui.label("Settings could not be saved.");
        }
    });
    if zoom != scale() {
        set("scale", zoom);
        ui.ctx().set_zoom_factor(zoom as f32 / 100.);
    }
    if old != choice {
        set("scheme", choice);
        ui.ctx().request_repaint();
        true
    } else {
        false
    }
}

pub fn choices() -> Vec<String> {
    let mut keys = STATE.with_borrow(|s| s.available.keys().cloned().collect::<Vec<_>>());
    keys.extend([
        "BreezeLight".into(),
        "BreezeDark".into(),
        "Follow KDE".into(),
    ]);
    keys.sort();
    keys.dedup();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_kde_roles_override_base_scheme() {
        let mut base = parse(
            "[Colors:Window]\nBackgroundNormal=20,21,22\n[Colors:View]\nBackgroundNormal=255,255,255",
        );
        base.extend(parse("[Colors:View]\nBackgroundNormal=30,31,28\nForegroundNormal=208,209,206\n[Colors:Selection]\nBackgroundNormal=#646b76"));
        let p = resolve(&base, false);
        assert!(p.dark);
        assert_eq!(p.view, C::from_rgb(30, 31, 28));
        assert_eq!(p.text, C::from_rgb(208, 209, 206));
        assert_eq!(p.window, C::from_rgb(20, 21, 22));
        assert_eq!(p.selection, C::from_rgb(100, 107, 118));
    }
    #[test]
    fn malformed_color_keeps_readable_fallback() {
        for dark in [true, false] {
            let p = resolve(
                &parse("[Colors:View]\nBackgroundNormal=300,1,2\nForegroundNormal=#xyz"),
                dark,
            );
            assert_eq!(p.dark, dark);
            assert_ne!(p.text, p.view);
        }
    }
}

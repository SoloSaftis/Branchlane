mod commands;
mod help;
mod kde;
mod layout;
mod log;
mod mcp;
mod offscreen;
mod repo;
use eframe::egui::*;
use repo::*;
use std::{path::PathBuf, process::ExitCode, sync::mpsc};
// Only the painted glyph moves. The pointer target stays fixed.
fn paint_close(p: &Painter, center: Pos2, response: &Response, ink: Color32) {
    let colors = kde::palette();
    let down = response.is_pointer_button_down_on();
    let hover = response.hovered();
    let well = Rect::from_center_size(center, vec2(20., 20.));
    if down {
        p.rect_filled(well, 4, colors.hover);
        p.rect_filled(
            well.translate(vec2(0., 1.)).shrink2(vec2(0., 1.)),
            4,
            colors.accent.gamma_multiply(0.14),
        );
        p.hline(
            well.x_range().shrink(3.),
            well.top() + 1.,
            Stroke::new(1., colors.muted),
        );
        p.hline(
            well.x_range().shrink(3.),
            well.bottom(),
            Stroke::new(1., colors.button),
        );
    } else if hover {
        p.rect_filled(well, 4, ink.gamma_multiply(0.10));
    }
    let center = center + vec2(0., if down { 1.5 } else { 0. });
    let radius = if down { 3.5 } else { 4. };
    for sign in [-1., 1.] {
        let v = vec2(radius, radius * sign);
        p.line_segment(
            [center - v, center + v],
            Stroke::new(if hover || down { 1.8 } else { 1.5 }, ink),
        );
    }
}
fn main() -> ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some("--mcp".as_ref()) {
        mcp::serve();
        return ExitCode::SUCCESS;
    }
    let mut app = App::default();
    let mut args = std::env::args_os().skip(1);
    let mut controlled = false;
    while let Some(a) = args.next() {
        if a == "--mcp-window" {
            controlled = true;
        } else if a == "--log" {
            return log::run();
        } else if a == "--screenshot" {
            app.shot = args.next().map(Into::into)
        } else {
            app.open(a.into())
        }
    }
    if !controlled
        && app.dir.is_none()
        && app.status.is_empty()
        && git(std::path::Path::new("."), &["rev-parse", "--show-toplevel"]).is_ok()
    {
        app.open(".".into())
    }
    let mut viewport = ViewportBuilder::default()
        .with_app_id("branchlane")
        .with_icon(
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                .expect("bundled icon"),
        )
        .with_inner_size([1180., 740.])
        .with_min_inner_size([900., 560.]);
    if app.shot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut opts = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if app.shot.is_some() {
        opts.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    let fallback = (app.shot.clone(), app.dir.clone(), app.status.clone());
    if let Err(e) = eframe::run_native(
        "Branchlane",
        opts,
        Box::new(move |cc| {
            kde::apply(&cc.egui_ctx);
            if controlled {
                app.bridge = Some(mcp::Bridge::start(&cc.egui_ctx));
            }
            Ok(Box::new(app))
        }),
    ) {
        eprintln!("{e}");
        if let (Some(path), dir, status) = fallback {
            let mut preview = App {
                status,
                ..Default::default()
            };
            if let Some(dir) = dir {
                preview.open(dir)
            }
            return offscreen::save(preview, path);
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
#[derive(Default)]
struct App {
    bridge: Option<mcp::Bridge>,
    help: help::Help,
    panes: layout::Panes,
    settings: bool,
    narrow_locations: bool,
    dir: Option<PathBuf>,
    shot: Option<PathBuf>,
    frame: u32,
    status: String,
    branch: String,
    refs: Vec<String>,
    history: Vec<Commit>,
    changes: Vec<Change>,
    status_failed: bool,
    merging: bool,
    selected: String,
    file: Option<Change>,
    patch: String,
    query: String,
    message: String,
    new_branch: String,
    url: String,
    cloning: bool,
    count: usize,
    filter: String,
    confirm: Option<Vec<String>>,
    worker: Option<mpsc::Receiver<Result>>,
    destination: Option<PathBuf>,
    focus_search: bool,
}
fn primary(ui: &mut Ui, label: &str) -> bool {
    let colors = kde::palette();
    ui.add(
        Button::new(RichText::new(label).color(colors.selected_text).strong())
            .corner_radius(6)
            .fill(colors.selection)
            .min_size(vec2(88., 29.)),
    )
    .clicked()
}
fn cap(ui: &mut Ui, s: &str) {
    ui.add_space(9.);
    ui.label(
        RichText::new(s)
            .size(11.)
            .strong()
            .color(kde::palette().muted),
    );
    ui.add_space(4.);
}
fn panel(c: Color32) -> Frame {
    Frame::new().fill(c).inner_margin(12)
}
impl App {
    fn open(&mut self, path: PathBuf) {
        match git(&path, &["rev-parse", "--show-toplevel"]) {
            Ok(root) => {
                self.dir = Some(root.strip_suffix('\n').unwrap_or(&root).into());
                self.count = 300;
                self.selected.clear();
                self.query.clear();
                self.filter.clear();
                self.message.clear();
                self.new_branch.clear();
                self.file = None;
                self.status.clear();
                self.refresh();
                if self.changes.is_empty()
                    && !self.status_failed
                    && !self.merging
                    && let Some(c) = self.history.first()
                {
                    self.select(c.id.clone())
                }
            }
            Err(e) => self.status = e,
        }
    }
    fn pick(&mut self, init: bool) {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            if init && let Err(e) = git(&p, &["init"]) {
                self.status = e;
                return;
            }
            self.open(p)
        }
    }
    fn refresh(&mut self) {
        let Some(d) = &self.dir else { return };
        self.branch = git(d, &["symbolic-ref", "--short", "HEAD"])
            .unwrap_or_else(|_| "Detached HEAD".into())
            .trim()
            .into();
        self.refs = git(
            d,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
                "refs/tags",
                "refs/stash",
            ],
        )
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
        self.history = history(d, self.count, &self.filter);
        self.merging = git(d, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).is_ok();
        self.status_failed = false;
        self.changes = changes(d).unwrap_or_else(|e| {
            self.status_failed = true;
            self.status = e;
            vec![]
        });
        if self.selected.is_empty() {
            self.working(
                self.file
                    .clone()
                    .filter(|c| self.changes.contains(c))
                    .or_else(|| self.changes.iter().find(|c| c.code != '?').cloned()),
            )
        }
    }
    fn working(&mut self, c: Option<Change>) {
        self.selected.clear();
        self.patch = c
            .as_ref()
            .map(|f| diff(self.dir.as_ref().unwrap(), f).unwrap_or_else(|e| e))
            .unwrap_or_default();
        self.file = c;
    }
    fn select(&mut self, id: String) {
        self.selected = id;
        self.file = None;
        self.patch = git(
            self.dir.as_ref().unwrap(),
            &[
                "show",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--format=%s%n%an  <%ae>%n%ad%n%b",
                "--date=short",
                "--diff-merges=first-parent",
                "--stat",
                "-p",
                &self.selected,
            ],
        )
        .unwrap_or_else(|e| e)
    }
    fn finish(&mut self, r: Result) {
        self.status = match r {
            Ok(s) if s.trim().is_empty() => "Done".into(),
            Ok(s) | Err(s) => s.trim().into(),
        };
        self.refresh()
    }
    fn run(&mut self, a: &[&str]) {
        let r = git(self.dir.as_ref().unwrap(), a);
        if r.is_ok() || a[0] == "merge" {
            if a[0] == "commit" {
                self.message.clear()
            }
            self.selected.clear()
        }
        self.finish(r.map(|out| {
            if out.trim().is_empty() {
                format!("Git {} completed", a[0])
            } else {
                out
            }
        }))
    }
    fn refresh_feedback(&mut self) {
        self.refresh();
        if !self.status_failed {
            self.status = format!("Refreshed · {} commits loaded", self.history.len());
        }
    }
    fn ask(&mut self, a: &[&str]) {
        self.confirm = Some(a.iter().map(|s| s.to_string()).collect())
    }
    fn network(&mut self, args: Vec<String>, dir: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        self.status = format!("Running git {}…", args[0]);
        std::thread::spawn(move || {
            let _ = tx.send(git(
                &dir,
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
            ));
        });
    }
    fn welcome(&mut self, ui: &mut Ui) {
        let colors = kde::palette();
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0, colors.window);
        let wide = rect.width() >= 840. && rect.height() >= 460.;
        let size = if wide {
            vec2(804., 432.)
        } else {
            vec2(444., 396.).min(rect.size())
        };
        let r = Rect::from_center_size(rect.center(), size);
        p.rect_filled(r, 12, colors.view);
        if wide {
            let left = Rect::from_min_size(r.min, vec2(345., 432.));
            let banner = colors.header.lerp_to_gamma(colors.accent, 0.09);
            p.rect_filled(
                left,
                CornerRadius {
                    nw: 12,
                    sw: 12,
                    ne: 0,
                    se: 0,
                },
                banner,
            );
            let at = |x, y| left.min + vec2(x, y);
            let label = |x, y, s: &str, n, c| {
                p.text(at(x, y), Align2::LEFT_TOP, s, FontId::proportional(n), c);
            };
            label(36., 41., "Branchlane", 36., colors.text);
            label(38., 94., "A workspace for Git", 17., colors.muted);
            for (k, col) in [
                (0, colors.accent),
                (1, colors.positive),
                (2, colors.negative),
            ] {
                let y = 315.;
                let dy = [0., -79., 66.][k];
                let x = [0., 36., 112.][k];
                let end = [345., 277., 320.][k];
                let pts = (0..=100)
                    .map(|i| {
                        let t = i as f32 / 100.;
                        let f = (t.min(1. - t) * 4.).min(1.);
                        at(x + t * (end - x), y + dy * f * f * (3. - 2. * f))
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(4., col)));
                for t in [0.32, 0.64] {
                    let c = at(x + t * (end - x), y + dy);
                    p.circle_filled(c, 9., banner);
                    p.circle_stroke(c, 8., Stroke::new(4., col));
                }
            }
            for x in [36., 277.] {
                p.circle_filled(at(x, 315.), 8., colors.accent);
            }
        }
        let margin = if wide { vec2(42., 38.) } else { vec2(20., 18.) };
        let content = Rect::from_min_max(
            r.min + margin + vec2(if wide { 345. } else { 0. }, 0.),
            r.max - margin,
        );
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if wide { "Repositories" } else { "Branchlane" })
                        .size(25.)
                        .strong()
                        .color(colors.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.settings_button(ui);
                    self.help_button(ui);
                });
            });
            ui.add_space(6.);
            ui.colored_label(colors.muted, "Choose how you’d like to get started.");
            ui.add_space(if wide { 24. } else { 12. });
            for (i, (title, key)) in [
                ("Open repository", "Ctrl+O"),
                ("Create repository", "Ctrl+N"),
                ("Clone repository", ""),
            ]
            .into_iter()
            .enumerate()
            {
                let ink = if i == 0 {
                    colors.selected_text
                } else {
                    colors.button_text
                };
                let button = Button::new(RichText::new(title).size(16.).color(ink))
                    .corner_radius(8)
                    .right_text(RichText::new(key).color(ink))
                    .fill(if i == 0 {
                        colors.selection
                    } else {
                        colors.button
                    })
                    .min_size(vec2(ui.available_width(), if wide { 52. } else { 42. }));
                if ui.add(button).clicked() {
                    match i {
                        0 => self.pick(false),
                        1 => self.pick(true),
                        _ => self.cloning = true,
                    }
                }
                ui.add_space(8.);
            }
            ui.add_space(8.);
            ui.colored_label(colors.muted, "You can also drop a repository folder here.");
            ui.add(Label::new(RichText::new(&self.status).color(colors.link)).truncate())
                .on_hover_text(&self.status);
        });
    }
    fn file_list(&mut self, ui: &mut Ui) {
        let mut rows = Vec::with_capacity(self.changes.len() + 2);
        for staged in [true, false] {
            let mut first = true;
            for (i, c) in self
                .changes
                .iter()
                .enumerate()
                .filter(|(_, c)| c.staged == staged)
            {
                if first {
                    rows.push((staged, None));
                    first = false;
                }
                rows.push((c.staged, Some(i)));
            }
        }
        let reserve = if self.file.as_ref().is_some_and(|c| c.code == 'U') {
            125.
        } else {
            96.
        };
        let max = (ui.available_height() - reserve).max(60.);
        let height = self.panes.files.size(48., max);
        let mut stage = None;
        let mut preview = None;
        let area = ScrollArea::vertical()
            .id_salt("files")
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .max_height(height)
            .show_rows(ui, 26., rows.len(), |ui, visible| {
                for (staged, index) in &rows[visible] {
                    let Some(index) = index else {
                        let title = if *staged { "STAGED" } else { "UNSTAGED" };
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 26.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(title)
                                        .size(11.)
                                        .strong()
                                        .color(kde::palette().muted),
                                );
                            },
                        );
                        continue;
                    };
                    let c = &self.changes[*index];
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [72., 26.],
                                Button::new(if *staged { "Unstage" } else { "Stage" }),
                            )
                            .clicked()
                        {
                            stage = Some(c.clone());
                        }
                        if ui
                            .add(
                                Button::selectable(
                                    self.file.as_ref() == Some(c),
                                    (format!("{}   {}", c.code, c.file), Atom::grow()),
                                )
                                .truncate()
                                .min_size(vec2(ui.available_width(), 26.)),
                            )
                            .on_hover_text(&c.file)
                            .clicked()
                        {
                            preview = Some(c.clone());
                        }
                    });
                }
            });
        ui.add_space(6.);
        self.panes.files.handle(ui, area.inner_rect, true, 48., max);
        if let Some(c) = stage {
            if !c.staged {
                self.run(&["add", "--", &c.file])
            } else if git(
                self.dir.as_ref().unwrap(),
                &["rev-parse", "--verify", "HEAD"],
            )
            .is_ok()
            {
                self.run(&["restore", "--staged", "--", &c.file])
            } else {
                self.run(&["rm", "--cached", "--", &c.file])
            }
        } else if let Some(c) = preview {
            self.working(Some(c));
        }
    }

    fn workspace(&mut self, ui: &mut Ui) {
        let d = self.dir.clone().unwrap();
        let colors = kde::palette();
        let narrow = ui.available_width() < 730.;
        let compact = ui.available_width() < 850.;
        Panel::top("tools")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(colors.header)
                    .inner_margin(Margin::symmetric(10, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 28.;
                    // Show toolbar wells on hover, focus and press.
                    let idle = &mut ui.visuals_mut().widgets.inactive;
                    idle.weak_bg_fill = Color32::TRANSPARENT;
                    idle.bg_stroke = Stroke::NONE;
                    idle.fg_stroke.color = colors.text;
                    if !compact {
                        ui.label(
                            RichText::new("Branchlane")
                                .color(colors.text)
                                .size(17.)
                                .strong(),
                        );
                        ui.separator();
                    }
                    if ui
                        .button("Open…")
                        .on_hover_text("Open repository  Ctrl+O")
                        .clicked()
                    {
                        self.pick(false);
                    }
                    if narrow
                        && ui
                            .button(if self.narrow_locations {
                                "History"
                            } else {
                                "Locations"
                            })
                            .clicked()
                    {
                        self.narrow_locations = !self.narrow_locations;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.settings_button(ui);
                        ui.separator();
                        let actions = [
                            ("Push", &["push"][..]),
                            ("Pull", &["pull", "--ff-only"][..]),
                            ("Fetch", &["fetch", "--all"][..]),
                            ("Stash", &["stash", "push"][..]),
                        ];
                        if compact {
                            ui.menu_button("Git", |ui| {
                                for (name, args) in actions {
                                    if ui.button(name).clicked() {
                                        self.ask(args);
                                        ui.close();
                                    }
                                }
                            });
                        } else {
                            for (name, args) in actions {
                                if ui.button(name).clicked() {
                                    self.ask(args);
                                }
                            }
                        }
                        if ui
                            .button("Refresh")
                            .on_hover_text("Reload repository  F5")
                            .clicked()
                        {
                            self.refresh_feedback()
                        }
                        self.help_button(ui);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let name = d.file_name().unwrap_or_default().to_string_lossy();
                            ui.add(
                                Label::new(
                                    RichText::new(format!("{name}   /   {}", self.branch))
                                        .strong()
                                        .color(colors.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(format!(
                                "{}\n{}",
                                d.display(),
                                self.branch
                            ));
                        });
                    });
                });
            });
        Panel::bottom("status")
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(colors.window)
                    .inner_margin(Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} change{}",
                        self.changes.len(),
                        if self.changes.len() == 1 { "" } else { "s" }
                    ));
                    ui.separator();
                    let s = if self.status.is_empty() {
                        format!("{} commits loaded   ·   F5 to refresh", self.history.len())
                    } else {
                        self.status.clone()
                    };
                    if self.worker.is_some() {
                        ui.spinner();
                    }
                    ui.add(Label::new(&s).truncate()).on_hover_text(&s);
                });
            });
        if !narrow || self.narrow_locations {
            let max = ui.available_width() - if narrow { 274. } else { 436. };
            let locations = Panel::left("locations")
                .exact_size(self.panes.locations.size(126., max))
                .resizable(false)
                .frame(panel(colors.window))
                .show(ui, |ui| {
                    ui.heading("Locations");
                    ui.add_space(8.);
                    if ui
                        .selectable_label(
                            self.selected.is_empty(),
                            format!("Changes   {}", self.changes.len()),
                        )
                        .clicked()
                    {
                        self.working(None);
                        self.refresh()
                    }
                    if ui
                        .selectable_label(
                            self.filter.is_empty() && !self.selected.is_empty(),
                            "All commits",
                        )
                        .clicked()
                    {
                        self.filter.clear();
                        self.refresh();
                        if let Some(c) = self.history.first() {
                            self.select(c.id.clone())
                        }
                    }
                    ui.separator();
                    ui.add(TextEdit::singleline(&mut self.new_branch).hint_text("New branch name"));
                    if ui.button("+ Create branch").clicked() && !self.new_branch.is_empty() {
                        self.ask(&["switch", "-c", &self.new_branch.clone()])
                    }
                    ScrollArea::vertical().show(ui, |ui| {
                        for (prefix, name) in [
                            ("refs/heads/", "BRANCHES"),
                            ("refs/remotes/", "REMOTES"),
                            ("refs/tags/", "TAGS"),
                            ("refs/stash", "STASH"),
                        ] {
                            cap(ui, name);
                            for full in self.refs.clone() {
                                if let Some(short) = full.strip_prefix(prefix) {
                                    let title = if short.is_empty() { "stash" } else { short };
                                    let res = ui
                                        .add(
                                            Button::selectable(
                                                self.filter == full,
                                                (
                                                    if name == "BRANCHES" && title == self.branch {
                                                        format!("{title}  (current)")
                                                    } else {
                                                        title.to_owned()
                                                    },
                                                    Atom::grow(),
                                                ),
                                            )
                                            .truncate()
                                            .min_size(vec2(ui.available_width(), 26.)),
                                        )
                                        .on_hover_text(title);
                                    if res.clicked() {
                                        self.filter = full.clone();
                                        self.refresh();
                                        if let Some(commit) = self.history.first() {
                                            self.select(commit.id.clone())
                                        }
                                    }
                                    if res.double_clicked() && name == "BRANCHES" {
                                        self.ask(&["switch", "--", short])
                                    }
                                    res.context_menu(|ui| {
                                        if name == "BRANCHES" && title != self.branch {
                                            if ui.button("Switch branch").clicked() {
                                                self.ask(&["switch", "--", short]);
                                                ui.close()
                                            }
                                            if ui.button("Merge into current branch").clicked() {
                                                self.ask(&["merge", "--no-edit", &full]);
                                                ui.close()
                                            }
                                        }
                                        if name == "STASH" && ui.button("Apply stash").clicked() {
                                            self.ask(&["stash", "apply"]);
                                            ui.close()
                                        }
                                    });
                                }
                            }
                        }
                    });
                });
            self.panes
                .locations
                .handle(ui, locations.response.rect, false, 126., max);
        }
        if !narrow || !self.narrow_locations {
            let max = ui.available_width() - 274.;
            let history = Panel::left("history")
                .exact_size(self.panes.history.size(162., max))
                .resizable(false)
                .frame(panel(colors.view))
                .show(ui, |ui| {
                    ui.heading("History");
                    ui.add_space(7.);
                    let input = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .desired_width(f32::INFINITY)
                            .hint_text("Search commits, authors, hashes"),
                    );
                    if std::mem::take(&mut self.focus_search) {
                        input.request_focus()
                    }
                    ui.add_space(6.);
                    if !self.filter.is_empty() {
                        let mark = IdSalt::new("clear-filter");
                        let button =
                            Button::new((Atom::custom(mark, vec2(22., 22.)), self.filter.as_str()))
                                .truncate()
                                .fill(colors.alternate)
                                .atom_ui(ui);
                        if let Some(r) = button.rect(mark) {
                            paint_close(ui.painter(), r.center(), &button.response, colors.text);
                        }
                        if button
                            .response
                            .on_hover_text("Clear history filter")
                            .clicked()
                        {
                            self.filter.clear();
                            self.refresh()
                        }
                    }
                    let q = self.query.to_lowercase();
                    let mut id = None;
                    let filtered = (!q.is_empty()).then(|| {
                        self.history
                            .iter()
                            .filter(|c| {
                                format!("{} {} {} {}", c.id, c.subject, c.refs, c.info)
                                    .to_lowercase()
                                    .contains(&q)
                            })
                            .collect::<Vec<_>>()
                    });
                    let count = filtered.as_ref().map_or(self.history.len(), Vec::len);
                    let more = usize::from(self.history.len() == self.count);
                    let mut load_more = false;
                    let mut list = ScrollArea::vertical().id_salt("history-list");
                    if input.changed() {
                        list = list.vertical_scroll_offset(0.);
                    }
                    list.show_rows(ui, 62., count + more, |ui, rows| {
                        for row in rows {
                            if row == count {
                                load_more = ui.button("Load more").clicked();
                                continue;
                            }
                            let c = filtered
                                .as_ref()
                                .map_or_else(|| &self.history[row], |commits| commits[row]);
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 62.),
                                Sense::click(),
                            );
                            if response.clicked() {
                                id = Some(c.id.clone())
                            }
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let p = ui.painter().with_clip_rect(
                                r.expand2(vec2(0., ui.spacing().item_spacing.y))
                                    .intersect(ui.clip_rect()),
                            );
                            let selected = self.selected == c.id;
                            let ink = |color| {
                                if selected {
                                    colors.selected_text
                                } else {
                                    color
                                }
                            };
                            if selected || response.hovered() {
                                p.rect_filled(
                                    r,
                                    7,
                                    if response.is_pointer_button_down_on() {
                                        colors.selection.lerp_to_gamma(colors.text, 0.12)
                                    } else if self.selected == c.id {
                                        colors.selection
                                    } else {
                                        colors.view.lerp_to_gamma(colors.hover, 0.18)
                                    },
                                );
                                if self.selected == c.id {
                                    p.vline(
                                        r.left(),
                                        r.top() + 7. ..=r.bottom() - 7.,
                                        Stroke::new(3., colors.selected_text),
                                    );
                                }
                            }
                            let point = |i: usize, y| pos2(r.left() + 12. + 14. * i as f32, y);
                            let color = |i: usize| {
                                ink(
                                    [colors.accent, colors.positive, colors.negative, colors.link]
                                        [i % 4],
                                )
                            };
                            let mut lanes = c.lane;
                            if q.is_empty() {
                                for i in 0..c.incoming {
                                    p.line_segment(
                                        [point(i, r.top()), point(i, r.center().y)],
                                        Stroke::new(2., color(i)),
                                    );
                                }
                                for &(i, j) in &c.edges {
                                    lanes = lanes.max(i).max(j);
                                    let st = Stroke::new(2., color(j));
                                    p.line_segment(
                                        [
                                            point(i, r.center().y),
                                            point(j, r.bottom() + ui.spacing().item_spacing.y),
                                        ],
                                        st,
                                    );
                                }
                            }
                            p.circle_filled(point(c.lane, r.center().y), 5., color(c.lane));
                            let x = point(lanes, 0.).x + 16.;
                            for (y, t, size, col) in [
                                (5., c.subject.clone(), 15., ink(colors.text)),
                                (25., c.info.clone(), 12., ink(colors.muted)),
                                (
                                    42.,
                                    format!("{}  {}", &c.id[..8], c.refs),
                                    11.,
                                    ink(colors.link),
                                ),
                            ] {
                                p.text(
                                    pos2(x, r.top() + y),
                                    Align2::LEFT_TOP,
                                    t,
                                    FontId::proportional(size),
                                    col,
                                );
                            }
                            response.on_hover_text(&c.subject);
                        }
                    });
                    if load_more {
                        self.count += 300;
                        self.refresh()
                    }
                    if let Some(id) = id {
                        self.select(id)
                    }
                });
            self.panes
                .history
                .handle(ui, history.response.rect, false, 162., max);
        }
        CentralPanel::default()
            .frame(panel(colors.view))
            .show(ui, |ui| {
                if self.selected.is_empty() {
                    ui.heading("Working tree");
                    let conflicts = self.changes.iter().any(|c| c.code == 'U');
                    let staged = self.changes.iter().any(|c| c.staged);
                    let bulk_ready = !self.status_failed && !conflicts;
                    let ready = bulk_ready && (self.merging || staged);
                    let shortcut = ui.is_enabled()
                        && ready
                        && !self.message.trim().is_empty()
                        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                    let limit =
                        (ui.available_height() - if conflicts { 235. } else { 190. }).max(30.);
                    let height = self.panes.message.size(30., limit);
                    let message = ScrollArea::vertical()
                        .id_salt("commit-message")
                        .auto_shrink([false, false])
                        .min_scrolled_height(0.)
                        .max_height(height)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut self.message)
                                    .min_size(vec2(0., height - 5.))
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Commit message"),
                            );
                        });
                    self.panes
                        .message
                        .handle(ui, message.inner_rect, true, 30., limit);
                    ui.add_space(3.);
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(ready && !self.message.trim().is_empty(), |ui| {
                            if primary(ui, "Commit") || shortcut {
                                self.run(&["commit", "-m", &self.message.clone()])
                            }
                        });
                        let reason = if conflicts {
                            "Resolve conflicts and stage each conflicted file individually."
                        } else {
                            "Refresh to read the working tree before changing the index."
                        };
                        if ui
                            .add_enabled(bulk_ready, Button::new("Stage all"))
                            .on_disabled_hover_text(reason)
                            .clicked()
                        {
                            self.ask(&["add", "-A"])
                        }
                        if staged
                            && ui
                                .add_enabled(bulk_ready, Button::new("Unstage all"))
                                .on_disabled_hover_text(reason)
                                .clicked()
                        {
                            // A reset without a path also cancels an in-progress merge.
                            self.ask(&["reset", "--", "."])
                        }
                    });
                    if self.status_failed {
                        ui.label("Could not read changes. Check the status below.");
                    } else if self.merging {
                        ui.label(if ready {
                            "Ready to finish the merge."
                        } else {
                            "Resolve conflicts and stage each file to finish the merge."
                        });
                    } else if self.changes.is_empty() {
                        ui.label("Working tree is clean.");
                    }
                    if !self.changes.is_empty() {
                        self.file_list(ui);
                    }
                    if let Some(c) = self.file.clone().filter(|c| c.code == 'U') {
                        ui.horizontal(|ui| {
                            ui.label("Resolve, then stage");
                            for mode in ["--ours", "--theirs"] {
                                if ui.button(format!("Use {}", &mode[2..])).clicked() {
                                    self.ask(&["checkout", mode, "--", &c.file])
                                }
                            }
                        });
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.heading("Commit");
                        if ui.button("Copy ID").clicked() {
                            ui.ctx().copy_text(self.selected.clone());
                            self.status = "Commit ID copied".into()
                        }
                        if ui.button("Cherry-pick").clicked() {
                            self.ask(&["cherry-pick", &self.selected.clone()])
                        }
                        if ui.button("Revert").clicked() {
                            self.ask(&["revert", "--no-edit", &self.selected.clone()])
                        }
                    });
                }
                if self.selected.is_empty()
                    && !self.changes.is_empty()
                    && self.file.as_ref().is_none_or(|f| f.code != 'U')
                {
                    ui.add_space(6.);
                } else {
                    ui.separator();
                }
                let mut action = None;
                ScrollArea::both()
                    .id_salt((
                        "patch",
                        &self.selected,
                        &self.file.as_ref().map(|c| &c.file),
                    ))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        let parts = if self.file.as_ref().is_some_and(|c| c.code == 'M') {
                            hunks(&self.patch)
                        } else {
                            vec![]
                        };
                        if let Some(c) = self.file.as_ref().filter(|c| {
                            c.code == 'M' && !parts.is_empty() && !self.patch.contains("old mode ")
                        }) {
                            for (h, body) in parts {
                                if ui
                                    .button(if c.staged {
                                        "Unstage hunk"
                                    } else {
                                        "Stage hunk"
                                    })
                                    .clicked()
                                {
                                    action = Some((body, c.staged))
                                }
                                draw(ui, h)
                            }
                        } else {
                            draw(ui, &self.patch)
                        }
                    });
                if let Some((body, rev)) = action {
                    self.finish(apply(&d, &body, rev))
                }
            });
    }
}
fn draw(ui: &mut Ui, s: &str) {
    let colors = kde::palette();
    let diff = |color| {
        (
            colors.text.lerp_to_gamma(color, 0.55),
            colors.view.lerp_to_gamma(color, 0.14),
        )
    };
    let height = ui.text_style_height(&TextStyle::Monospace);
    let step = height + ui.spacing().item_spacing.y;
    let count = s.lines().count();
    let start = (((ui.clip_rect().top() - ui.cursor().top()) / step).max(0.) as usize).min(count);
    let end = (start + (ui.clip_rect().height() / step).ceil() as usize + 2).min(count);
    ui.add_space(start as f32 * step);
    for line in s.lines().skip(start).take(end - start) {
        let (color, bg) = match line.as_bytes().first() {
            Some(b'+') => diff(colors.positive),
            Some(b'-') => diff(colors.negative),
            Some(b'@') => (colors.link, colors.alternate),
            _ => (colors.text, Color32::TRANSPARENT),
        };
        ui.add(
            Label::new(
                RichText::new(line)
                    .monospace()
                    .color(color)
                    .background_color(bg),
            )
            .extend(),
        );
    }
    ui.add_space((count - end) as f32 * step);
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if let Some(bridge) = self.bridge.take() {
            bridge.poll(|tool, args| commands::dispatch(self, ui.ctx(), tool, args));
            self.bridge = Some(bridge);
        }
        self.draw(ui)
    }
}
impl App {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        kde::apply(&ctx);
        if let Some(path) = &self.shot {
            self.frame += 1;
            ctx.request_repaint();
            if self.frame == 120 {
                let path = path.clone();
                let win = ctx.clone();
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(
                    move |image| {
                        let bytes: Vec<_> =
                            image.pixels.iter().flat_map(|p| p.to_array()).collect();
                        image::save_buffer(
                            path,
                            &bytes,
                            image.width() as u32,
                            image.height() as u32,
                            image::ColorType::Rgba8,
                        )
                        .unwrap();
                        win.send_viewport_cmd(ViewportCommand::Close);
                        win.request_repaint();
                    },
                )));
            }
        }
        if let Some(rx) = &self.worker {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            if let Ok(r) = rx.try_recv() {
                self.worker = None;
                let dest = self.destination.take();
                if let Some(d) = dest.filter(|_| r.is_ok()) {
                    self.open(d)
                } else {
                    self.finish(r)
                }
            }
        }
        let idle = self.help.page.is_empty()
            && self.confirm.is_none()
            && !self.cloning
            && self.worker.is_none();
        if idle && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.settings = !self.settings;
        }
        if idle && !self.settings && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.help.open("User Guide");
        }
        let free = idle && !self.settings && self.help.page.is_empty();
        if free {
            if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()))
            {
                self.open(p)
            }
            if ctx.input(|i| i.key_pressed(Key::F5)) {
                self.refresh_feedback()
            }
            for (k, init) in [(Key::O, false), (Key::N, true)] {
                if ctx.input(|i| i.modifiers.command && i.key_pressed(k)) {
                    self.pick(init)
                }
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                self.narrow_locations = false;
                self.focus_search = true
            }
        }
        ui.add_enabled_ui(free, |ui| {
            if self.dir.is_none() {
                self.welcome(ui)
            } else {
                self.workspace(ui)
            }
        });
        self.help.show(&ctx);
        if self.settings {
            self.settings_dialog(&ctx);
        }
        if self.cloning {
            Window::new("Clone repository")
                .collapsible(false)
                .show(&ctx, |ui| {
                    ui.label("Repository address");
                    ui.text_edit_singleline(&mut self.url);
                    if ui.button("Choose empty destination…").clicked()
                        && !self.url.is_empty()
                        && let Some(d) = rfd::FileDialog::new().pick_folder()
                    {
                        self.destination = Some(d.clone());
                        self.network(
                            vec!["clone".into(), "--".into(), self.url.clone(), ".".into()],
                            d,
                        );
                        self.cloning = false
                    }
                    if ui.button("Cancel").clicked() {
                        self.cloning = false
                    }
                });
        }
        if let Some(a) = self.confirm.clone() {
            Window::new("Confirm Git operation")
                .collapsible(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.label(format!("git {}", a.join(" ")));
                    if a[0] == "checkout" {
                        ui.label("This replaces edits in the conflicted file.");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.confirm = None
                        }
                        if primary(ui, "Continue") {
                            self.confirm = None;
                            if matches!(a[0].as_str(), "push" | "pull" | "fetch") {
                                self.network(a, self.dir.clone().unwrap())
                            } else {
                                self.run(&a.iter().map(String::as_str).collect::<Vec<_>>())
                            }
                        }
                    });
                });
        }
    }
}

#[cfg(test)]
mod workflow_tests;

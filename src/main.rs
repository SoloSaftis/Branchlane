mod log;
mod offscreen;
mod repo;
use eframe::egui::*;
use repo::*;
use std::{path::PathBuf, process::ExitCode, sync::mpsc};
const BLUE: Color32 = Color32::from_rgb(98, 61, 185);
const INK: Color32 = Color32::from_rgb(40, 30, 68);
const GRAY: Color32 = Color32::from_rgb(95, 111, 130);
const PAPER: Color32 = Color32::from_rgb(247, 245, 253);
const MINT: Color32 = Color32::from_rgb(93, 229, 194);
// Only the painted glyph moves. The pointer target stays fixed.
fn paint_close(p: &Painter, center: Pos2, response: &Response, ink: Color32) {
    let down = response.is_pointer_button_down_on();
    let hover = response.hovered();
    let well = Rect::from_center_size(center, vec2(20., 20.));
    if down {
        p.rect_filled(well, 4, Color32::from_black_alpha(52));
        p.rect_filled(
            well.translate(vec2(0., 1.)).shrink2(vec2(0., 1.)),
            4,
            Color32::from_black_alpha(20),
        );
        p.hline(
            well.x_range().shrink(3.),
            well.top() + 1.,
            Stroke::new(1., Color32::from_black_alpha(100)),
        );
        p.hline(
            well.x_range().shrink(3.),
            well.bottom(),
            Stroke::new(1., Color32::from_white_alpha(85)),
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
    let mut app = App::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        if a == "--log" {
            return log::run();
        } else if a == "--screenshot" {
            app.shot = args.next().map(Into::into)
        } else {
            app.open(a.into())
        }
    }
    if app.dir.is_none()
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
            cc.egui_ctx.set_visuals(Visuals::light());
            cc.egui_ctx.global_style_mut(|s| {
                s.animation_time = 0.08;
                let w = &mut s.visuals.widgets;
                w.hovered.weak_bg_fill = Color32::from_rgb(226, 216, 255);
                w.active.weak_bg_fill = Color32::from_rgb(195, 175, 250);
                w.active.expansion = 0.;
                w.hovered.expansion = 1.;
                w.active.bg_stroke = Stroke::new(1.5, BLUE);
            });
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
    ui.add(
        Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(BLUE)
            .min_size(vec2(88., 29.)),
    )
    .clicked()
}
fn cap(ui: &mut Ui, s: &str) {
    ui.add_space(9.);
    ui.label(RichText::new(s).size(11.).strong().color(GRAY));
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
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0, PAPER);
        let size = vec2(804., 432.);
        let r = Rect::from_center_size(rect.center(), size);
        p.rect_filled(r.translate(vec2(0., 5.)), 16, Color32::from_black_alpha(9));
        p.rect_filled(r, 16, Color32::WHITE);
        let left = Rect::from_min_size(r.min, vec2(345., 432.));
        p.rect_filled(
            left,
            CornerRadius {
                nw: 16,
                sw: 16,
                ..Default::default()
            },
            INK,
        );
        let at = |x, y| left.min + vec2(x, y);
        let label = |x, y, s: &str, n, c| {
            p.text(at(x, y), Align2::LEFT_TOP, s, FontId::proportional(n), c);
        };
        label(36., 41., "Branchlane", 36., Color32::WHITE);
        label(
            38.,
            94.,
            "A workspace for Git",
            17.,
            Color32::from_rgb(184, 163, 235),
        );
        for (k, col) in [
            (0, MINT),
            (1, Color32::from_rgb(158, 128, 253)),
            (2, Color32::from_rgb(248, 180, 90)),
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
                p.circle_filled(c, 9., INK);
                p.circle_stroke(c, 8., Stroke::new(4., col));
            }
        }
        for x in [36., 277.] {
            p.circle_filled(at(x, 315.), 8., MINT);
        }
        ui.scope_builder(
            UiBuilder::new().max_rect(Rect::from_min_size(at(389., 45.), vec2(370., 360.))),
            |ui| {
                ui.label(RichText::new("Repositories").size(27.).strong().color(INK));
                ui.add_space(6.);
                ui.label(
                    RichText::new("Choose how you’d like to get started.")
                        .size(15.)
                        .color(GRAY),
                );
                ui.add_space(28.);
                for (i, title) in [
                    "Open repository                      Ctrl+O",
                    "Create repository                   Ctrl+N",
                    "Clone repository",
                ]
                .iter()
                .enumerate()
                {
                    let b = Button::new(RichText::new(*title).size(16.).color(if i == 0 {
                        Color32::WHITE
                    } else {
                        INK
                    }))
                    .fill(if i == 0 { BLUE } else { PAPER })
                    .corner_radius(7);
                    if ui.add_sized([370., 52.], b).clicked() {
                        match i {
                            0 => self.pick(false),
                            1 => self.pick(true),
                            _ => self.cloning = true,
                        }
                    }
                    ui.add_space(8.);
                }
                ui.add_space(10.);
                ui.colored_label(GRAY, "You can also drop a repository folder here.");
                ui.colored_label(BLUE, &self.status);
            },
        );
    }
    fn workspace(&mut self, ui: &mut Ui) {
        let d = self.dir.clone().unwrap();
        Panel::top("tools").frame(panel(INK)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("BRANCHLANE")
                        .color(Color32::WHITE)
                        .size(17.)
                        .strong(),
                );
                ui.separator();
                if ui.button("Open…").clicked() {
                    self.pick(false)
                }
                ui.colored_label(MINT, d.file_name().unwrap_or_default().to_string_lossy());
                ui.colored_label(Color32::WHITE, &self.branch);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (name, args) in [
                        ("Push", vec!["push"]),
                        ("Pull", vec!["pull", "--ff-only"]),
                        ("Fetch", vec!["fetch", "--all"]),
                        ("Stash", vec!["stash", "push"]),
                    ] {
                        if ui.button(name).clicked() {
                            self.ask(&args)
                        }
                    }
                    if ui.button("Refresh").clicked() {
                        self.refresh_feedback()
                    }
                });
            });
        });
        Panel::bottom("status").frame(panel(PAPER)).show(ui, |ui| {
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
        Panel::left("locations")
            .default_size(192.)
            .frame(panel(PAPER))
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
                                let res = ui.selectable_label(
                                    self.filter == full,
                                    if title == self.branch {
                                        format!("{title}  (current)")
                                    } else {
                                        format!("    {title}")
                                    },
                                );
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
        Panel::left("history")
            .default_size(355.)
            .frame(panel(Color32::WHITE))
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
                            .fill(PAPER)
                            .atom_ui(ui);
                    if let Some(r) = button.rect(mark) {
                        paint_close(ui.painter(), r.center(), &button.response, INK);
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
                ScrollArea::vertical().show(ui, |ui| {
                    for c in &self.history {
                        if !q.is_empty()
                            && !format!("{} {} {} {}", c.id, c.subject, c.refs, c.info)
                                .to_lowercase()
                                .contains(&q)
                        {
                            continue;
                        }
                        let (r, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
                        if response.clicked() {
                            id = Some(c.id.clone())
                        }
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let p = ui
                            .painter()
                            .with_clip_rect(r.expand2(vec2(0., ui.spacing().item_spacing.y)));
                        if self.selected == c.id || response.hovered() {
                            p.rect_filled(
                                r,
                                4,
                                if response.is_pointer_button_down_on() {
                                    Color32::from_rgb(198, 176, 253)
                                } else if self.selected == c.id {
                                    Color32::from_rgb(232, 223, 255)
                                } else {
                                    PAPER
                                },
                            );
                            if self.selected == c.id {
                                p.vline(r.left(), r.y_range(), Stroke::new(3., BLUE));
                            }
                        }
                        let point = |i: usize, y| pos2(r.left() + 12. + 14. * i as f32, y);
                        let color =
                            |i: usize| [BLUE, MINT, Color32::ORANGE, Color32::PURPLE][i % 4];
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
                            (5., c.subject.clone(), 15., INK),
                            (25., c.info.clone(), 12., GRAY),
                            (42., format!("{}  {}", &c.id[..8], c.refs), 11., BLUE),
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
                    if self.history.len() == self.count && ui.button("Load more").clicked() {
                        self.count += 300;
                        self.refresh()
                    }
                });
                if let Some(id) = id {
                    self.select(id)
                }
            });
        CentralPanel::default()
            .frame(panel(Color32::WHITE))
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
                    ui.add(
                        TextEdit::multiline(&mut self.message)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("Commit message"),
                    );
                    ui.horizontal(|ui| {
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
                    ScrollArea::vertical()
                        .id_salt("files")
                        .max_height(190.)
                        .show(ui, |ui| {
                            for staged in [true, false] {
                                let files: Vec<_> = self
                                    .changes
                                    .iter()
                                    .filter(|c| c.staged == staged)
                                    .cloned()
                                    .collect();
                                if files.is_empty() {
                                    continue;
                                }
                                cap(ui, if staged { "STAGED" } else { "UNSTAGED" });
                                for c in files {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button(if staged { "Unstage" } else { "Stage" })
                                            .clicked()
                                        {
                                            if !staged {
                                                self.run(&["add", "--", &c.file])
                                            } else if git(&d, &["rev-parse", "--verify", "HEAD"])
                                                .is_ok()
                                            {
                                                self.run(&["restore", "--staged", "--", &c.file])
                                            } else {
                                                self.run(&["rm", "--cached", "--", &c.file])
                                            }
                                        }
                                        if ui
                                            .selectable_label(
                                                self.file.as_ref() == Some(&c),
                                                format!("{}   {}", c.code, c.file),
                                            )
                                            .clicked()
                                        {
                                            self.working(Some(c.clone()))
                                        }
                                    });
                                }
                            }
                        });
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
                    ui.horizontal(|ui| {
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
                ui.separator();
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
    let height = ui.text_style_height(&TextStyle::Monospace);
    let step = height + ui.spacing().item_spacing.y;
    let count = s.lines().count();
    let start = (((ui.clip_rect().top() - ui.cursor().top()) / step).max(0.) as usize).min(count);
    let end = (start + (ui.clip_rect().height() / step).ceil() as usize + 2).min(count);
    ui.add_space(start as f32 * step);
    for line in s.lines().skip(start).take(end - start) {
        let (color, bg) = match line.as_bytes().first() {
            Some(b'+') => (
                Color32::from_rgb(14, 104, 74),
                Color32::from_rgb(219, 248, 233),
            ),
            Some(b'-') => (
                Color32::from_rgb(171, 48, 63),
                Color32::from_rgb(255, 230, 232),
            ),
            Some(b'@') => (BLUE, PAPER),
            _ => (INK, Color32::TRANSPARENT),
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
        let ctx = ui.ctx().clone();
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
        let free = self.confirm.is_none() && !self.cloning && self.worker.is_none();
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

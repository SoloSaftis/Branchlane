use super::*;
pub type Entry = (&'static str, &'static str, &'static str, &'static str);
const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGES: [&str; 4] = ["User Guide", "Keyboard Shortcuts", "MCP Server", ABOUT];
#[derive(Default)]
pub struct Help {
    pub page: String,
    query: String,
    pub local: crate::local::Panel,
}
impl Help {
    pub fn open(&mut self, page: &str) {
        self.page = page.into();
        self.query.clear();
    }
    pub fn show(&mut self, c: &Context) {
        if self.page.is_empty() {
            return;
        }
        let about = self.page == ABOUT;
        let mut done = false;
        let dialog = Modal::new(Id::unique("guide"))
            .frame(
                Frame::window(&c.global_style())
                    .corner_radius(9)
                    .inner_margin(16),
            )
            .show(c, |ui| {
                ui.set_width(
                    (c.content_rect().width() - 60.).clamp(200., if about { 392. } else { 680. }),
                );
                if !about {
                    ui.set_height((c.content_rect().height() - 100.).clamp(130., 540.));
                }
                ui.horizontal(|ui| {
                    ui.heading(if about { TITLE } else { &self.page });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        done = ui.button("Close").clicked();
                    });
                });
                ui.separator();
                if about {
                    ui.add_space(6.);
                    ui.strong(format!("Version {VERSION}"));
                    ui.label(SUMMARY);
                    ui.add_space(8.);
                    ui.label(URL);
                    if ui.button("Copy project link").clicked() {
                        c.copy_text(URL.into());
                    }
                    return;
                }
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Search by action, shortcut or keyword"),
                );
                let q = self.query.trim().to_lowercase();
                ScrollArea::vertical()
                    .id_salt((&self.page, &q))
                    .max_height((c.content_rect().height() - 154.).clamp(75., 480.))
                    .min_scrolled_height(0.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.;
                        if self.page == "MCP Server" {
                            if q.is_empty() {
                                self.local.show(ui);
                            }
                            for tool in crate::mcp::tools() {
                                let name = tool["name"].as_str().unwrap();
                                let desc = tool["description"].as_str().unwrap();
                                if format!("{name} {desc}").to_lowercase().contains(&q) {
                                    ui.separator();
                                    ui.strong(name);
                                    ui.label(desc);
                                }
                            }
                            return;
                        }
                        let mut last = "";
                        for &(group, name, key, desc) in entries() {
                            if self.page == "Keyboard Shortcuts" && key.is_empty() {
                                continue;
                            }
                            if !format!("{group} {name} {key} {desc}")
                                .to_lowercase()
                                .contains(&q)
                            {
                                continue;
                            }
                            if group != last {
                                ui.add_space(6.);
                                ui.separator();
                                ui.heading(group);
                                last = group;
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(name);
                                if !key.is_empty() {
                                    ui.monospace(key);
                                }
                            });
                            ui.label(desc);
                            ui.add_space(5.);
                        }
                        if last.is_empty() {
                            ui.label("No matching commands");
                        }
                    });
            });
        if done || dialog.should_close() {
            self.page.clear();
        }
    }
}
#[test]
fn complete_help() {
    for &(group, name, _, text) in entries() {
        assert!(text.len() > 20, "{group} / {name}");
    }
    for page in PAGES {
        assert!(entries().iter().any(|r| r.1 == page));
    }
}

const TITLE: &str = "Branchlane";
const ABOUT: &str = "About Branchlane";
const URL: &str = "https://github.com/SoloSaftis/Branchlane";
const SUMMARY: &str =
    "A desktop Git client for reviewing history, staging changes and managing branches.";
pub fn entries() -> &'static [Entry] {
    static ITEMS: std::sync::LazyLock<Vec<Entry>> = std::sync::LazyLock::new(|| {
        include_str!("guide.txt")
            .lines()
            .map(|s| {
                let mut r = s.splitn(4, '|');
                (
                    r.next().unwrap(),
                    r.next().unwrap(),
                    r.next().unwrap(),
                    r.next().unwrap(),
                )
            })
            .collect()
    });
    &ITEMS
}
impl App {
    pub fn help_button(&mut self, ui: &mut Ui) {
        ui.menu_button("Help", |ui| {
            for page in PAGES {
                if ui.button(page).clicked() {
                    self.help.open(page);
                    ui.close();
                }
            }
        });
    }
}

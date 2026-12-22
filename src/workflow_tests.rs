use super::*;
use std::fs;
fn setup() -> (tempfile::TempDir, App) {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    git(p, &["init", "-b", "main"]).unwrap();
    git(p, &["config", "user.name", "Tester"]).unwrap();
    git(p, &["config", "user.email", "test@example.org"]).unwrap();
    let mut app = App::default();
    app.open(p.into());
    (tmp, app)
}
fn shortcut(app: &mut App, enabled: bool) {
    let ctx = Context::default();
    let modifiers = Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180., 740.))),
            events: vec![
                Event::ModifiersChanged(modifiers),
                Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ],
            ..Default::default()
        },
        |ui| {
            ui.add_enabled_ui(enabled, |ui| app.workspace(ui));
        },
    );
    out.textures_delta.clear();
}
#[test]
fn disabled_window_blocks_commit_shortcut() {
    let (tmp, mut app) = setup();
    fs::write(tmp.path().join("note"), "first").unwrap();
    app.run(&["add", "-A"]);
    app.message = "First commit".into();
    shortcut(&mut app, false);
    assert!(app.history.is_empty());
    shortcut(&mut app, true);
    assert_eq!(app.history[0].subject, "First commit");
    assert!(app.message.is_empty());
}
#[test]
fn literal_paths_and_unborn_branch() {
    let (tmp, mut app) = setup();
    let p = tmp.path();
    for file in ["-*.txt", "-other.txt", "å space.txt"] {
        fs::write(p.join(file), file).unwrap()
    }
    app.run(&["add", "--", "-*.txt"]);
    assert_eq!(app.changes.iter().filter(|c| c.staged).count(), 1);
    app.run(&["rm", "--cached", "--", "-*.txt"]);
    assert!(app.changes.iter().all(|c| c.code == '?'));
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Create files"]);
    assert!(app.changes.is_empty());
    fs::remove_file(p.join("å space.txt")).unwrap();
    app.refresh();
    assert_eq!(app.changes[0].code, 'D');
    assert!(app.patch.contains("deleted file mode"));
}
#[test]
fn local_clone_fetch_pull_push() {
    let (tmp, mut app) = setup();
    let p = tmp.path();
    fs::write(p.join("note"), "first").unwrap();
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Initial"]);
    let remote = tempfile::tempdir().unwrap();
    let url = remote.path().canonicalize().unwrap();
    git(p, &["clone", "--bare", ".", url.to_str().unwrap()]).unwrap();
    let other = tempfile::tempdir().unwrap();
    git(other.path(), &["clone", "--", url.to_str().unwrap(), "."]).unwrap();
    git(p, &["remote", "add", "origin", url.to_str().unwrap()]).unwrap();
    fs::write(p.join("note"), "second").unwrap();
    app.run(&["commit", "-am", "Update"]);
    app.network(
        vec!["push".into(), "origin".into(), "main".into()],
        p.into(),
    );
    app.worker
        .take()
        .unwrap()
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap()
        .unwrap();
    git(other.path(), &["fetch", "--all"]).unwrap();
    git(other.path(), &["pull", "--ff-only"]).unwrap();
    assert_eq!(
        fs::read_to_string(other.path().join("note")).unwrap(),
        "second"
    );
}
#[test]
fn merge_review_shows_incoming_changes() {
    let (tmp, mut app) = setup();
    let p = tmp.path();
    for (name, branch) in [("base", ""), ("feature-file", "feature"), ("local", "main")] {
        if branch == "feature" {
            app.run(&["switch", "-c", branch])
        }
        if branch == "main" {
            app.run(&["switch", "--", branch])
        }
        fs::write(p.join(name), name).unwrap();
        app.run(&["add", "-A"]);
        app.run(&["commit", "-m", name]);
    }
    app.run(&["merge", "--no-edit", "feature"]);
    app.select(app.history[0].id.clone());
    assert!(app.patch.contains("+feature-file"));
    app.filter = "refs/heads/feature".into();
    app.refresh();
    assert_eq!(app.history.len(), 2);
}

#[test]
fn keep_current_version_and_finish_merge() {
    let (tmp, mut app) = setup();
    let p = tmp.path();
    for branch in ["base", "feature", "main"] {
        match branch {
            "feature" => app.run(&["switch", "-c", branch]),
            "main" => app.run(&["switch", "--", branch]),
            _ => (),
        }
        fs::write(p.join("note"), branch).unwrap();
        app.run(&["add", "-A"]);
        app.run(&["commit", "-m", branch]);
    }
    app.select(app.history[0].id.clone());
    app.run(&["merge", "--no-edit", "feature"]);
    assert!(app.merging && app.selected.is_empty());
    assert!(!app.status.is_empty());
    assert_eq!(app.changes[0].code, 'U');
    app.message = "Keep main".into();
    shortcut(&mut app, true);
    assert!(app.merging);
    app.run(&["checkout", "--ours", "--", "note"]);
    app.run(&["add", "--", "note"]);
    assert!(app.changes.is_empty());
    shortcut(&mut app, true);
    assert!(!app.merging);
    assert_eq!(app.history[0].subject, "Keep main");
    assert_eq!(fs::read_to_string(p.join("note")).unwrap(), "main");
}

#[test]
fn stash_and_restore_from_nested_folder() {
    let (tmp, mut app) = setup();
    let nested = tmp.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let file = nested.join("notes");
    fs::write(&file, "original").unwrap();
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Original"]);
    fs::write(&file, "work in progress").unwrap();
    app.open(nested);
    assert!(app.patch.contains("+work in progress"));
    app.run(&["stash", "push"]);
    assert!(app.changes.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "original");
    app.run(&["stash", "apply"]);
    assert_eq!(fs::read_to_string(file).unwrap(), "work in progress");
}
#[test]
fn missing_repository_never_reports_clean() {
    let (tmp, mut app) = setup();
    app.dir = Some(tmp.path().join("missing"));
    app.refresh();
    assert!(app.status_failed && !app.status.is_empty());
}

#[test]
fn refresh_large_worktree_and_unicode_paths() {
    let (tmp, mut app) = setup();
    for i in 0..512 {
        fs::write(tmp.path().join(format!("北 {i} [draft].txt")), "first\n").unwrap();
    }
    for _ in 0..5 {
        app.refresh();
        assert_eq!(app.changes.len(), 512);
    }
    app.run(&["add", "--", "北 1 [draft].txt"]);
    assert_eq!(app.changes.iter().filter(|f| f.staged).count(), 1);
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Bulk import"]);
    assert!(!app.status_failed && app.changes.is_empty());
    assert_eq!(app.history.len(), 1);
}

fn click_workspace_button(app: &mut App, label: &str) {
    let ctx = Context::default();
    let mut frame = |events| {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180., 740.))),
                events,
                ..Default::default()
            },
            |ui| app.workspace(ui),
        );
        out.textures_delta.clear();
        out.shapes
    };
    frame(vec![]);
    let pos = frame(vec![])
        .into_iter()
        .find_map(|s| match s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    for pressed in [true, false] {
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
}

#[test]
fn bulk_actions_preserve_pending_merge() {
    let (tmp, mut app) = setup();
    let p = tmp.path();
    fs::write(p.join("castle"), "keep").unwrap();
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Found the kingdom"]);
    app.run(&["switch", "-c", "dragons"]);
    fs::write(p.join("castle"), "dragon").unwrap();
    fs::write(p.join("scroll"), "spell").unwrap();
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Summon a dragon"]);
    app.run(&["switch", "--", "main"]);
    fs::write(p.join("castle"), "wyvern").unwrap();
    app.run(&["commit", "-am", "Summon a wyvern"]);
    app.run(&["merge", "--no-edit", "dragons"]);
    assert!(app.merging && app.changes.iter().any(|c| c.code == 'U'));
    for label in ["Stage all", "Unstage all"] {
        click_workspace_button(&mut app, label);
        assert!(
            app.confirm.is_none(),
            "{label} must not clear unresolved conflicts"
        );
    }
    fs::write(p.join("castle"), "dragon and wyvern").unwrap();
    app.run(&["add", "--", "castle"]);
    click_workspace_button(&mut app, "Unstage all");
    let action = app.confirm.take().unwrap();
    app.run(&action.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(app.merging);
    assert!(app.changes.iter().all(|c| !c.staged));
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "Unite the kingdom"]);
    assert_eq!(
        git(p, &["rev-list", "--parents", "-1", "HEAD"])
            .unwrap()
            .split_whitespace()
            .count(),
        3
    );
}

#[cfg(unix)]
#[test]
fn opening_repository_preserves_trailing_newline() {
    let root = tempfile::tempdir().unwrap();
    let mut app = App::default();
    for name in ["realm", "realm\n"] {
        let dir = root.path().join(name);
        fs::create_dir(&dir).unwrap();
        git(&dir, &["init", "-b", "main"]).unwrap();
        app.open(dir.clone());
        assert_eq!(app.dir.as_ref(), Some(&dir.canonicalize().unwrap()));
    }
}

fn render(app: &mut App, ctx: &Context, size: Vec2, events: Vec<Event>) -> FullOutput {
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| app.draw(ui),
    );
    out.textures_delta.clear();
    out
}

fn button_center(out: &FullOutput, name: &str) -> Pos2 {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn drag(app: &mut App, ctx: &Context, start: Pos2, end: Pos2) {
    for (pos, state) in [(start, Some(true)), (end, None), (end, Some(false))] {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = state {
            events.push(Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            });
        }
        render(app, ctx, vec2(1180., 740.), events);
    }
}

#[test]
fn settings_and_resizable_workspace() {
    let (tmp, mut app) = setup();
    fs::write(tmp.path().join("tome"), "magic").unwrap();
    app.refresh();
    let ctx = Context::default();
    let size = vec2(1180., 740.);
    render(&mut app, &ctx, size, vec![]);
    let mut original = vec![];
    for (key, delta) in [
        ("locations_width", vec2(32., 0.)),
        ("history_width", vec2(32., 0.)),
        ("message_height", vec2(0., 40.)),
        ("files_height", vec2(0., 32.)),
    ] {
        let id = Id::unique(("divider", key));
        render(&mut app, &ctx, size, vec![]);
        let pos = ctx.read_response(id).unwrap().rect.center();
        original.push((id, pos));
        drag(&mut app, &ctx, pos, pos + delta);
        render(&mut app, &ctx, size, vec![]);
        let moved = ctx.read_response(id).unwrap().rect.center();
        assert!(
            ((moved - pos).dot(delta.normalized()) - delta.length()).abs() <= 1.,
            "{key} {pos:?} {moved:?}"
        );
    }
    let settings = button_center(&render(&mut app, &ctx, size, vec![]), "Settings");
    drag(&mut app, &ctx, settings, settings);
    assert!(app.settings);
    render(&mut app, &ctx, size, vec![]);
    let reset = button_center(&render(&mut app, &ctx, size, vec![]), "Reset layout");
    drag(&mut app, &ctx, reset, reset);
    let done = button_center(&render(&mut app, &ctx, size, vec![]), "Done");
    drag(&mut app, &ctx, done, done);
    assert!(!app.settings);
    render(&mut app, &ctx, size, vec![]);
    assert_eq!(
        ctx.read_response(original[0].0).unwrap().rect.center().x,
        204.
    );
    assert_eq!(
        ctx.read_response(original[1].0).unwrap().rect.center().x,
        564.
    );
}

#[test]
fn compact_toolbar_and_welcome_keep_settings_reachable() {
    let (_tmp, app) = setup();
    for mut view in [app, App::default()] {
        let ctx = Context::default();
        for size in [vec2(900., 560.), vec2(643., 400.)] {
            render(&mut view, &ctx, size, vec![]);
            let out = render(&mut view, &ctx, size, vec![]);
            let pos = button_center(&out, "Settings");
            assert!(Rect::from_min_size(Pos2::ZERO, size).contains(pos));
            if view.dir.is_some() {
                assert!(button_center(&out, "Commit").x < size.x);
            }
        }
    }
}
#[test]
fn help_pages_on_welcome_and_workspace() {
    let (_dir, workspace) = setup();
    for mut app in [App::default(), workspace] {
        let ctx = Context::default();
        let size = vec2(1180., 740.);
        for page in help::PAGES {
            for label in ["Help", page, "Close"] {
                render(&mut app, &ctx, size, vec![]);
                let out = render(&mut app, &ctx, size, vec![]);
                let pos = button_center(&out, label);
                if label == "Close" {
                    assert_eq!(app.help.page, page);
                    if page == "About Branchlane" {
                        assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text().contains(env!("CARGO_PKG_VERSION")))));
                    }
                }
                drag(&mut app, &ctx, pos, pos);
            }
            assert!(app.help.page.is_empty(), "{page}");
        }
    }
}
#[test]
fn compact_git_menu_and_reference_context_menus() {
    let (tmp, mut app) = setup();
    let spell = tmp.path().join("spell");
    fs::write(&spell, "snow").unwrap();
    app.run(&["add", "-A"]);
    app.run(&["commit", "-m", "First"]);
    app.run(&["branch", "dragons"]);
    fs::write(&spell, "frost").unwrap();
    app.run(&["stash", "push"]);
    for (menu, entry, expected) in [
        ("Git", "Fetch", "fetch --all"),
        ("Git", "Pull", "pull --ff-only"),
        ("Git", "Push", "push"),
        ("Git", "Stash", "stash push"),
        ("dragons", "Switch branch", "switch -- dragons"),
        (
            "dragons",
            "Merge into current branch",
            "merge --no-edit refs/heads/dragons",
        ),
        ("stash", "Apply stash", "stash apply"),
    ] {
        let ctx = Context::default();
        let size = if menu == "Git" {
            vec2(810., 720.)
        } else {
            vec2(1180., 740.)
        };
        for (name, button) in [
            (
                menu,
                if menu == "Git" {
                    PointerButton::Primary
                } else {
                    PointerButton::Secondary
                },
            ),
            (entry, PointerButton::Primary),
        ] {
            render(&mut app, &ctx, size, vec![]);
            let pos = button_center(&render(&mut app, &ctx, size, vec![]), name);
            for pressed in [true, false] {
                render(
                    &mut app,
                    &ctx,
                    size,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        assert_eq!(app.confirm.take().unwrap().join(" "), expected);
    }
}

#[test]
fn combine_markers_and_reject_stale_file() {
    let (tmp, _) = setup();
    let d = tmp.path();
    let file = d.join("quest.txt");
    for (branch, text) in [("main", "Base"), ("dragon", "Fire"), ("main", "Snow")] {
        if text == "Fire" {
            git(d, &["switch", "-c", branch]).unwrap();
        }
        if text == "Snow" {
            git(d, &["switch", branch]).unwrap();
        }
        fs::write(&file, format!("before\n{text}\nafter\n")).unwrap();
        git(d, &["add", "."]).unwrap();
        git(d, &["commit", "-m", text]).unwrap();
    }
    assert!(git(d, &["merge", "dragon"]).is_err());
    let mut review = resolve::Resolver::open(d, "quest.txt").unwrap();
    let original = fs::read_to_string(&file).unwrap();
    let args = serde_json::json!({"original":original,"confirm":true,"resolutions":serde_json::json!(["Snow\nFire\n"]).to_string()});
    fs::write(&file, "manual edit").unwrap();
    assert!(review.api(d, &args).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "manual edit");
    fs::write(&file, &original).unwrap();
    review.api(d, &args).unwrap();
    assert_eq!(
        git(d, &["show", ":quest.txt"]).unwrap(),
        "before\nSnow\nFire\nafter\n"
    );
    assert!(git(d, &["ls-files", "-u"]).unwrap().is_empty());
}

#[test]
fn history_search_beyond_page() {
    let (tmp, _) = setup();
    let d = tmp.path();
    for text in ["Frost", "Twilight", "Dawn"] {
        fs::write(d.join("ice.md"), text).unwrap();
        git(d, &["add", "."]).unwrap();
        git(d, &["commit", "-m", text]).unwrap();
    }
    let result = repo::search(d, 1, "", "author:Tester path:*.md content:Frost frost").unwrap();
    assert_eq!(result[0].subject, "Frost");
    assert!(repo::search(d, 1, "", "path:gone").unwrap().is_empty());
}

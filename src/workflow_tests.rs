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

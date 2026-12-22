//! Derive one index-only patch from selected changes in a unified diff.
use super::*;
pub fn partial(
    patch: &str,
    hunk: usize,
    reverse: bool,
    selected: &std::collections::BTreeSet<usize>,
) -> Result {
    let blocks = hunks(patch);
    let (block, full) = blocks.get(hunk).ok_or("Missing hunk")?;
    let mut lines = block.split_inclusive('\n');
    let mut header = lines.next().ok_or("Empty hunk")?.split_whitespace().skip(1);
    let mut coord =
        || -> Option<usize> { header.next()?.get(1..)?.split(',').next()?.parse().ok() };
    let old = coord().ok_or("Bad start")?;
    let new = coord().ok_or("Bad start")?;
    let mut body = String::new();
    let (mut a, mut b, mut picked) = (0, 0, 0);
    let mut keep = true;
    for (index, line) in lines.enumerate() {
        let sign = line.as_bytes()[0];
        if sign == b'\\' {
            if keep {
                body.push_str(line)
            }
            continue;
        }
        keep = true;
        match sign {
            b' ' => {
                a += 1;
                b += 1;
                body.push_str(line)
            }
            b'+' | b'-' => {
                if selected.contains(&index) {
                    picked += 1;
                    if sign == b'+' {
                        b += 1
                    } else {
                        a += 1
                    }
                    body.push_str(line)
                } else if (sign == b'-') != reverse {
                    a += 1;
                    b += 1;
                    body.push(' ');
                    body.push_str(&line[1..])
                } else {
                    keep = false
                }
            }
            _ => return Err("Unexpected diff format".into()),
        }
    }
    if picked == 0 || picked != selected.len() {
        return Err("Select changed lines in one hunk".into());
    }
    let base = if reverse { new } else { old };
    let start = if (if reverse { b } else { a }) == 0 {
        base + 1
    } else {
        base
    };
    let pos = |n| {
        if n == 0 {
            start.saturating_sub(1)
        } else {
            start
        }
    };
    Ok(format!(
        "{}@@ -{},{} +{},{} @@\n{body}",
        &full[..full.len() - block.len()],
        pos(a),
        a,
        pos(b),
        b
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_adjacent_edits() {
        let root = tempfile::tempdir().unwrap();
        let d = root.path();
        git(d, &["init", "-b", "main"]).unwrap();
        let f = d.join("game.rs");
        std::fs::write(&f, "first\nold\nlast\n").unwrap();
        git(d, &["add", "."]).unwrap();
        git(
            d,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "-m",
                "base",
            ],
        )
        .unwrap();
        let text = "first\nnew\nmore\nlast\n";
        std::fs::write(&f, text).unwrap();
        let raw = diff(d, &changes(d).unwrap()[0]).unwrap();
        let part = partial(&raw, 0, false, &[1, 2].into()).unwrap();
        apply(d, &part, false).unwrap();
        assert_eq!(git(d, &["show", ":game.rs"]).unwrap(), "first\nnew\nlast\n");
        let raw = diff(d, &changes(d).unwrap()[0]).unwrap();
        apply(d, &partial(&raw, 0, true, &[2].into()).unwrap(), true).unwrap();
        assert_eq!(git(d, &["show", ":game.rs"]).unwrap(), "first\nlast\n");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
    }
}

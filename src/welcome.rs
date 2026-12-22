//! Illustrative commit history. No repository is read on the welcome screen.
use super::*;

pub fn graph(p: &Painter, r: Rect, theme: kde::Palette) {
    let at = |x, y| r.min + vec2(x, y);
    let (trunk, feature) = if theme.dark {
        (
            Color32::from_rgb(177, 158, 255),
            Color32::from_rgb(91, 211, 190),
        )
    } else {
        (
            Color32::from_rgb(100, 68, 190),
            Color32::from_rgb(0, 118, 112),
        )
    };
    let surface = theme
        .view
        .lerp_to_gamma(trunk, if theme.dark { 0.075 } else { 0.09 });
    let ink = theme.text;
    let secondary = surface.lerp_to_gamma(ink, 0.68);
    p.rect_filled(
        r,
        CornerRadius {
            nw: 12,
            sw: 12,
            ne: 0,
            se: 0,
        },
        surface,
    );
    let curve = |a: Pos2, b: Pos2, color: Color32, weight: f32| {
        let mid = (a.y + b.y) * 0.5;
        p.add(epaint::CubicBezierShape::from_points_stroke(
            [a, pos2(a.x, mid), pos2(b.x, mid), b],
            false,
            Color32::TRANSPARENT,
            Stroke::new(weight, color),
        ));
    };
    // The fork in the app icon, drawn at the current display scale.
    p.line_segment([at(40., 44.), at(40., 70.)], Stroke::new(3., trunk));
    curve(at(40., 68.), at(62., 48.), trunk, 3.);
    for pt in [at(40., 44.), at(40., 70.), at(62., 48.)] {
        p.circle(pt, 4., surface, Stroke::new(2.7, trunk));
    }
    p.text(
        at(82., 56.),
        Align2::LEFT_CENTER,
        "Branchlane",
        FontId::proportional(30.),
        ink,
    );
    p.hline(
        r.left() + 34. ..=r.right() - 34.,
        at(0., 104.).y,
        Stroke::new(1., surface.lerp_to_gamma(ink, 0.13)),
    );

    // Newest first. A feature forks at the oldest commit and merges at HEAD.
    let main_x = 43.;
    let branch_x = 71.;
    let y = |i: usize| 151. + i as f32 * 57.;
    let node = |i, lane| at(lane, y(i));
    p.line_segment([node(0, main_x), node(4, main_x)], Stroke::new(2., trunk));
    curve(node(0, main_x), node(1, branch_x), feature, 2.);
    p.line_segment(
        [node(1, branch_x), node(3, branch_x)],
        Stroke::new(2., feature),
    );
    curve(node(3, branch_x), node(4, main_x), feature, 2.);
    for (i, (title, sha, branch)) in [
        ("Merge route search", "b43a7ef", "main"),
        ("Add search tests", "e8d2b49", "feature/search"),
        ("Update the map legend", "c791a03", ""),
        ("Index trail names", "62dbdf5", ""),
        ("Import trail data", "a1f5b89", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, col) = if i == 1 || i == 3 {
            (branch_x, feature)
        } else {
            (main_x, trunk)
        };
        let center = node(i, x);
        if i == 0 {
            p.circle_filled(center, 12., surface.lerp_to_gamma(col, 0.22));
            p.circle(center, 7., col, Stroke::new(2., surface));
        } else {
            p.circle(center, 5., surface, Stroke::new(2., col));
        }
        p.text(
            at(99., y(i) - 10.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.),
            ink,
        );
        let hash = p.text(
            at(99., y(i) + 11.),
            Align2::LEFT_CENTER,
            sha,
            FontId::monospace(12.),
            secondary,
        );
        if !branch.is_empty() {
            let text = p.layout_no_wrap(branch.to_owned(), FontId::monospace(11.), col);
            let pos = hash.right_center() + vec2(15., -text.size().y / 2.);
            p.rect_filled(
                Rect::from_min_size(pos, text.size()).expand2(vec2(6., 2.)),
                4,
                surface.lerp_to_gamma(col, 0.12),
            );
            p.galley(pos, text, col);
        }
    }
}

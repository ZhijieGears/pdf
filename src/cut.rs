//! Cuts what is drawn with lines and filled shapes so that nothing of it is left within some boxes.

use kurbo::{BezPath, PathEl, Point, Rect, Shape};

/// How far a curve that is cut may be from what it was, in points.
const NEAR: f64 = 0.05;

/// The lines of a path, one list of points for each part that hangs together, and whether it closes.
fn lines(path: &[PathEl]) -> Vec<(Vec<Point>, bool)> {
    let mut all: Vec<(Vec<Point>, bool)> = Vec::new();
    kurbo::flatten(path.iter().copied(), NEAR, |part| match part {
        PathEl::MoveTo(p) => all.push((vec![p], false)),
        PathEl::LineTo(p) => {
            // After it closed, a path goes on from where it began.
            if let Some((points, true)) = all.last()
                && let Some(first) = points.first().copied()
            {
                all.push((vec![first], false));
            }
            if let Some((points, _)) = all.last_mut() {
                points.push(p);
            }
        }
        PathEl::ClosePath => {
            if let Some((points, closes)) = all.last_mut() {
                *closes = true;
                if let Some(first) = points.first().copied() {
                    points.push(first);
                }
            }
        }
        // There are none left.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    all
}

/// The parts of a path that hang together.
fn parts(path: &BezPath) -> Vec<&[PathEl]> {
    let all = path.elements();
    let mut starts: Vec<usize> = (0..all.len())
        .filter(|n| matches!(all.get(*n), Some(PathEl::MoveTo(_))))
        .collect();
    starts.push(all.len());
    let each = starts
        .windows(2)
        .filter_map(|w| all.get(*w.first()?..*w.get(1)?));
    each.collect()
}

/// Which part of a line lies in a box, from 0 at its beginning to 1 at its end.
fn inside(from: Point, to: Point, rect: Rect) -> Option<(f64, f64)> {
    let way = to - from;
    let (mut first, mut last) = (0.0_f64, 1.0_f64);
    for (start, step, low, high) in [
        (from.x, way.x, rect.x0, rect.x1),
        (from.y, way.y, rect.y0, rect.y1),
    ] {
        if step.abs() < 1e-9 {
            if start <= low || start >= high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - start) / step, (high - start) / step);
        first = first.max(a.min(b));
        last = last.min(a.max(b));
    }
    (first < last).then_some((first, last))
}

fn touches(path: &[PathEl], boxes: &[Rect]) -> bool {
    let around = path.bounding_box();
    let near: Vec<&Rect> = boxes.iter().filter(|b| meets(around, **b)).collect();
    !near.is_empty()
        && lines(path).iter().any(|(points, _)| {
            let mut pairs = points
                .windows(2)
                .filter_map(|w| Some((*w.first()?, *w.get(1)?)));
            let one = matches!(&points[..], [p] if near.iter().any(|b| b.contains(*p)));
            one || pairs.any(|(a, b)| {
                near.iter()
                    .any(|r| inside(a, b, **r).is_some() || (a == b && r.contains(a)))
            })
        })
}

/// Whether two boxes have something in common; one without width or height is a line.
pub(crate) fn meets(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// A path that is drawn as a line, without what of it lies in some boxes; none if nothing does.
pub(crate) fn cut_line(path: &BezPath, boxes: &[Rect]) -> Option<BezPath> {
    if !touches(path.elements(), boxes) {
        return None;
    }
    let mut out = BezPath::new();
    for part in parts(path) {
        if !touches(part, boxes) {
            out.extend(part.iter().copied());
            continue;
        }
        for (points, _) in lines(part) {
            let mut at = None;
            for pair in points.windows(2) {
                let (Some(&from), Some(&to)) = (pair.first(), pair.get(1)) else {
                    continue;
                };
                let mut gone: Vec<(f64, f64)> =
                    boxes.iter().filter_map(|b| inside(from, to, *b)).collect();
                gone.sort_by(|a, b| a.0.total_cmp(&b.0));
                gone.push((1.0, 1.0));
                let mut done = 0.0;
                for (first, last) in gone {
                    if first > done {
                        let (a, b) = (from.lerp(to, done), from.lerp(to, first));
                        if at != Some(a) {
                            out.move_to(a);
                        }
                        out.line_to(b);
                        at = Some(b);
                    }
                    done = f64::max(done, last);
                }
            }
        }
    }
    Some(out)
}

/// What is left of a box without some others, in boxes that do not lie over each other.
fn around(whole: Rect, boxes: &[Rect]) -> Vec<Rect> {
    let own: Vec<Rect> = boxes
        .iter()
        .filter(|b| meets(whole, **b))
        .copied()
        .collect();
    let mut levels: Vec<f64> = own
        .iter()
        .flat_map(|b| [b.y0, b.y1])
        .chain([whole.y0, whole.y1])
        .collect();
    levels.retain(|y| (whole.y0..=whole.y1).contains(y));
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let mut out: Vec<Rect> = Vec::new();
    for pair in levels.windows(2) {
        let (Some(&low), Some(&high)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        let mut gone: Vec<(f64, f64)> = own
            .iter()
            .filter(|b| b.y0 < high && b.y1 > low)
            .map(|b| (b.x0, b.x1))
            .collect();
        gone.sort_by(|a, b| a.0.total_cmp(&b.0));
        gone.push((whole.x1, whole.x1));
        let mut done = whole.x0;
        for (first, last) in gone {
            if first > done {
                out.push(Rect::new(done, low, first.min(whole.x1), high));
            }
            done = f64::max(done, last);
        }
    }
    out
}

/// What of a shape lies in a box.
fn within(points: &[Point], rect: Rect) -> Vec<Point> {
    let mut all = points.to_vec();
    let sides: [fn(Point, Rect) -> f64; 4] = [
        |p, r| p.x - r.x0,
        |p, r| r.x1 - p.x,
        |p, r| p.y - r.y0,
        |p, r| r.y1 - p.y,
    ];
    for side in sides {
        let mut out = Vec::with_capacity(all.len() + 4);
        let mut last = all.last().copied();
        for &point in &all {
            if let Some(before) = last {
                let (a, b) = (side(before, rect), side(point, rect));
                if (a < 0.0) != (b < 0.0) {
                    out.push(before.lerp(point, a / (a - b)));
                }
                if b >= 0.0 {
                    out.push(point);
                }
            }
            last = Some(point);
        }
        all = out;
    }
    all.dedup();
    all
}

/// A shape that is filled, without what of it lies in some boxes; none if its edge touches no box: what lies there is one color then and tells nothing. If that color is a pattern it may tell something, and the shape is cut all the same.
pub(crate) fn cut_shape(path: &BezPath, boxes: &[Rect], tells: bool) -> Option<BezPath> {
    let whole = path.bounding_box();
    if !(whole.is_finite() && boxes.iter().any(|b| meets(whole, *b)))
        || !(tells || touches(path.elements(), boxes))
    {
        return None;
    }
    let mut out = BezPath::new();
    let all: Vec<(Rect, Vec<PathEl>, Vec<Vec<Point>>)> = parts(path)
        .into_iter()
        .map(|part| {
            let points = lines(part).into_iter().map(|(points, _)| points).collect();
            (part.bounding_box(), part.to_vec(), points)
        })
        .collect();
    for room in around(whole, boxes) {
        for (own, part, points) in &all {
            let has = |r: Rect| {
                room.contains(Point::new(r.x0, r.y0)) && room.x1 >= r.x1 && room.y1 >= r.y1
            };
            if has(*own) {
                out.extend(part.iter().copied());
            } else if own.x0 <= room.x1
                && own.x1 >= room.x0
                && own.y0 <= room.y1
                && own.y1 >= room.y0
            {
                for points in points {
                    let left = within(points, room);
                    if let [first, rest @ ..] = &left[..]
                        && rest.len() > 1
                    {
                        out.move_to(*first);
                        rest.iter().for_each(|p| out.line_to(*p));
                        out.close_path();
                    }
                }
            }
        }
    }
    Some(out)
}

/// Whether it is one box that stands straight: that tells nothing but where something else may be seen.
pub(crate) fn is_box(path: &BezPath) -> bool {
    let points: Vec<Point> = path
        .elements()
        .iter()
        .filter_map(PathEl::end_point)
        .collect();
    let straight =
        |w: &[Point]| matches!(w, [a, b] if (a.x - b.x).abs() < 0.01 || (a.y - b.y).abs() < 0.01);
    let curved = |e: &PathEl| matches!(e, PathEl::QuadTo(..) | PathEl::CurveTo(..));
    let moves = path
        .elements()
        .iter()
        .filter(|e| matches!(e, PathEl::MoveTo(_)))
        .count();
    moves == 1
        && points.len() <= 6
        && points.windows(2).all(straight)
        && !path.elements().iter().any(curved)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    const BOX: Rect = Rect::new(4.0, 4.0, 6.0, 6.0);

    #[test]
    fn nothing_of_a_shape_is_left_in_a_box() {
        // One around it all, a hole in it, and one far away.
        let mut path = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        assert_eq!(cut_shape(&path, &[BOX], false), None);
        let cut = cut_shape(&path, &[BOX], true).unwrap();
        assert!((cut.area() - 96.0).abs() < 1e-9);
        path.extend(kurbo::Circle::new((5.0, 5.0), 1.2).to_path(0.01));
        let cut = cut_shape(&path, &[BOX], false).unwrap();
        assert!(!touches(cut.elements(), &[BOX.inflate(-1e-6, -1e-6)]));
        assert!(
            // The four parts of the circle that reach over the box.
            (cut.area() - 96.0 - 0.72).abs() < 0.2,
            "{}",
            cut.area()
        );
        assert_eq!(
            cut_shape(&path, &[Rect::new(20.0, 0.0, 30.0, 5.0)], true),
            None
        );
        let gone = cut_shape(&Rect::new(4.5, 4.5, 5.0, 5.0).to_path(0.1), &[BOX], false).unwrap();
        assert!(gone.is_empty());
    }

    #[test]
    fn lines_end_at_the_edges_of_boxes() {
        let line = BezPath::from_svg("M0 5 L10 5 M0 0 L10 0").unwrap();
        let boxes = [BOX, Rect::new(5.0, 4.0, 7.0, 6.0)];
        assert_eq!(
            cut_line(&line, &boxes).unwrap().to_svg(),
            "M0,5 L4,5 M7,5 L10,5 M0,0 L10,0"
        );
        assert_eq!(cut_line(&line, &[Rect::new(0.0, 6.0, 9.0, 9.0)]), None);
        // Along the edge is not in it.
        assert_eq!(cut_line(&line, &[Rect::new(0.0, 5.0, 9.0, 9.0)]), None);
        assert!(is_box(&BOX.to_path(0.1)));
        assert!(!is_box(&line));
    }
}

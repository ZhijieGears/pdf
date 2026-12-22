//! Where things are on a page: in millimetres from its edges as people see it, whichever way the file has it turned.

use crate::error::Error;
use crate::object::{Dict, Object};
use crate::read::{File, Leaf};

pub(crate) const MM: f64 = 72.0 / 25.4;

/// Six numbers that move, turn and stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Matrix(pub [f64; 6]);

impl Matrix {
    pub fn moved(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    pub fn stretched(x: f64, y: f64) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// First this, then the other.
    pub fn then(self, other: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, other.0);
        Self([
            a * g + b * i,
            a * h + b * j,
            c * g + d * i,
            c * h + d * j,
            e * g + f * i + k,
            e * h + f * j + l,
        ])
    }

    pub fn point(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// As it stands on a page.
    pub fn write(self, out: &mut String) {
        for n in self.0 {
            out.push_str(&number(n));
            out.push(' ');
        }
        out.push_str("cm ");
    }
}

pub(crate) fn number(n: f64) -> String {
    let text = format!("{n:.5}");
    let short = text.trim_end_matches('0').trim_end_matches('.');
    if short == "-0" {
        "0".to_owned()
    } else {
        short.to_owned()
    }
}

/// What a page is, by the numbers in the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    /// Left, bottom, right, top of what is seen.
    pub seen: [f64; 4],
    /// Quarters to the right it is shown turned by.
    pub turn: u8,
    /// Points that one of its units is.
    pub unit: f64,
}

impl Shape {
    pub fn blank(width: f64, height: f64) -> Self {
        Self {
            seen: [0.0, 0.0, width, height],
            turn: 0,
            unit: 1.0,
        }
    }

    pub fn of(file: &File, leaf: &Leaf) -> Self {
        let rect = |object: Object<'_>| -> Option<[f64; 4]> {
            let object = file.follow(&object);
            let all: Vec<f64> = object
                .list()?
                .iter()
                .filter_map(|o| file.follow(o).number())
                .collect();
            let [a, b, c, d] = <[f64; 4]>::try_from(all).ok()?;
            let fine = [a, b, c, d].iter().all(|n| n.is_finite() && n.abs() < 1e6);
            let rect = [a.min(c), b.min(d), a.max(c), b.max(d)];
            (fine && c != a && d != b).then_some(rect)
        };
        let paper = rect(file.handed(leaf, 1)).unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let seen = rect(file.handed(leaf, 2)).map(|[a, b, c, d]| {
            let [e, f, g, h] = paper;
            [a.max(e), b.max(f), c.min(g), d.min(h)]
        });
        let seen = seen.filter(|[a, b, c, d]| c > a && d > b).unwrap_or(paper);
        let turn = file.follow(&file.handed(leaf, 3)).number().unwrap_or(0.0);
        let turn = (turn / 90.0).round().rem_euclid(4.0) as u8;
        let page = file.get(leaf.number);
        let unit = page.dict().and_then(|d| file.find(d, "UserUnit").number());
        Self {
            seen,
            turn,
            unit: unit.filter(|u| *u > 0.0 && *u <= 75_000.0).unwrap_or(1.0),
        }
    }

    /// Width and height as it is shown, in points.
    pub fn size(&self) -> (f64, f64) {
        let [a, b, c, d] = self.seen;
        let (w, h) = ((c - a) * self.unit, (d - b) * self.unit);
        if self.turn.is_multiple_of(2) {
            (w, h)
        } else {
            (h, w)
        }
    }

    /// From points as it is shown, from its lower left corner, to its own numbers.
    pub fn inwards(&self) -> Matrix {
        let [a, b, c, d] = self.seen;
        let turned = match self.turn {
            0 => Matrix([1.0, 0.0, 0.0, 1.0, a, b]),
            1 => Matrix([0.0, 1.0, -1.0, 0.0, c, b]),
            2 => Matrix([-1.0, 0.0, 0.0, -1.0, c, d]),
            _ => Matrix([0.0, -1.0, 1.0, 0.0, a, d]),
        };
        Matrix::stretched(1.0 / self.unit, 1.0 / self.unit).then(turned)
    }

    /// The other way.
    pub fn outwards(&self) -> Matrix {
        let [a, b, c, d] = self.seen;
        let turned = match self.turn {
            0 => Matrix([1.0, 0.0, 0.0, 1.0, -a, -b]),
            1 => Matrix([0.0, -1.0, 1.0, 0.0, -b, c]),
            2 => Matrix([-1.0, 0.0, 0.0, -1.0, c, d]),
            _ => Matrix([0.0, 1.0, -1.0, 0.0, d, -a]),
        };
        turned.then(Matrix::stretched(self.unit, self.unit))
    }
}

/// Which corner, edge or middle of a page something is held to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "each says what it is")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// Where on a page something is put, how large, and how it is seen. Lengths are millimetres; the page is as people see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// What of the page it is held to.
    pub anchor: Anchor,
    /// How far from the edge to its side; from the middle, to the right.
    pub x: f64,
    /// How far from the edge above or below; from the middle, down.
    pub y: f64,
    /// How wide at most. Never distorted: with a height as well, as large as fits both.
    pub width: Option<f64>,
    /// How high at most.
    pub height: Option<f64>,
    /// Degrees it is turned to the left about its middle.
    pub turn: f64,
    /// How much of it is seen, from 0 to 1.
    pub opacity: f64,
    /// Whether it is behind what is on the page.
    pub behind: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            anchor: Anchor::Center,
            x: 0.0,
            y: 0.0,
            width: None,
            height: None,
            turn: 0.0,
            opacity: 1.0,
            behind: false,
        }
    }
}

impl Place {
    /// How something of this size stands on a page of that size, both in points: from its unit square to the page as shown.
    pub(crate) fn matrix(&self, own: (f64, f64), page: (f64, f64)) -> Result<Matrix, Error> {
        let fine = |n: f64| n.is_finite() && n.abs() < 1e5;
        let long = |n: Option<f64>| n.is_none_or(|n| fine(n) && n > 0.0);
        if !fine(self.x)
            || !fine(self.y)
            || !fine(self.turn)
            || !fine(self.opacity)
            || !long(self.width)
            || !long(self.height)
        {
            return Err(Error::BadSize);
        }
        let by = |most: Option<f64>, own: f64| most.map(|m| m * MM / own);
        let stretch = match (by(self.width, own.0), by(self.height, own.1)) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => 1.0,
        };
        let (w, h) = (own.0 * stretch, own.1 * stretch);
        let (x, y) = (self.x * MM, self.y * MM);
        let left = match self.anchor {
            Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => x,
            Anchor::Top | Anchor::Center | Anchor::Bottom => (page.0 - w) / 2.0 + x,
            Anchor::TopRight | Anchor::Right | Anchor::BottomRight => page.0 - w - x,
        };
        let low = match self.anchor {
            Anchor::TopLeft | Anchor::Top | Anchor::TopRight => page.1 - h - y,
            Anchor::Left | Anchor::Center | Anchor::Right => (page.1 - h) / 2.0 - y,
            Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => y,
        };
        let (sin, cos) = match self.turn.rem_euclid(360.0) {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            turn => turn.to_radians().sin_cos(),
        };
        Ok(Matrix::stretched(w, h)
            .then(Matrix::moved(-w / 2.0, -h / 2.0))
            .then(Matrix([cos, sin, -sin, cos, 0.0, 0.0]))
            .then(Matrix::moved(left + w / 2.0, low + h / 2.0)))
    }
}

/// How many states of drawing a page leaves open at its end, and how many more it closes than it opened.
pub(crate) fn balance(content: &[u8]) -> (usize, usize) {
    let (mut open, mut lacking) = (0_usize, 0_usize);
    let mut at = 0;
    let regular = |b: u8| !crate::object::is_space(b) && !b"()<>[]{}/%".contains(&b);
    while let Some(&b) = content.get(at) {
        match b {
            b'(' => {
                let mut deep = 0;
                while let Some(&b) = content.get(at) {
                    match b {
                        b'\\' => at += 1,
                        b'(' => deep += 1,
                        b')' => deep -= 1,
                        _ => {}
                    }
                    at += 1;
                    if deep == 0 {
                        break;
                    }
                }
            }
            b'%' => {
                let rest = content.get(at..).unwrap_or_default();
                at += memchr::memchr2(b'\n', b'\r', rest).unwrap_or(rest.len());
            }
            b'/' => {
                at += 1;
                while content.get(at).copied().is_some_and(regular) {
                    at += 1;
                }
            }
            _ if regular(b) => {
                let from = at;
                while content.get(at).copied().is_some_and(regular) {
                    at += 1;
                }
                match content.get(from..at).unwrap_or_default() {
                    b"q" => open += 1,
                    b"Q" if open == 0 => lacking += 1,
                    b"Q" => open -= 1,
                    // A picture in the page itself: any bytes, up to its end.
                    b"ID" => {
                        let rest = content.get(at..).unwrap_or_default();
                        let end = memchr::memmem::find_iter(rest, b"EI").find(|n| {
                            let before = n.checked_sub(1).and_then(|n| rest.get(n)).copied();
                            let after = rest.get(n + 2).copied();
                            before.is_some_and(crate::object::is_space)
                                && after.is_none_or(|b| !regular(b))
                        });
                        at += end.map_or(rest.len(), |n| n + 2);
                    }
                    _ => {}
                }
            }
            _ => at += 1,
        }
    }
    (open, lacking)
}

pub(crate) fn rect([a, b, c, d]: [f64; 4]) -> Object<'static> {
    Object::List([a, b, c, d].map(Object::Num).to_vec())
}

/// The four corners of a rectangle, moved: what it takes then.
pub(crate) fn around(matrix: Matrix, [a, b, c, d]: [f64; 4]) -> [f64; 4] {
    let all = [(a, b), (c, b), (a, d), (c, d)].map(|(x, y)| matrix.point(x, y));
    all.iter().fold(
        [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        |[l, b, r, t], (x, y)| [l.min(*x), b.min(*y), r.max(*x), t.max(*y)],
    )
}

pub(crate) fn numbers(file: &File, dict: &Dict<'_>, name: &str) -> Option<Vec<f64>> {
    let object = file.find(dict, name);
    let all = object.list()?.iter().map(|o| file.follow(o).number());
    all.collect::<Option<Vec<f64>>>()
        .filter(|all| all.iter().all(|n| n.is_finite()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_page_goes_there_and_back() {
        for turn in 0..4 {
            let shape = Shape {
                seen: [10.0, 20.0, 110.0, 220.0],
                turn,
                unit: 2.0,
            };
            let (w, h) = shape.size();
            assert_eq!(
                (w, h),
                if turn % 2 == 0 {
                    (200.0, 400.0)
                } else {
                    (400.0, 200.0)
                }
            );
            // The lower left corner as shown is one of the corners.
            let corner = [(10.0, 20.0), (110.0, 20.0), (110.0, 220.0), (10.0, 220.0)];
            assert_eq!(
                Some(&shape.inwards().point(0.0, 0.0)),
                corner.get(usize::from(turn))
            );
            let (x, y) = shape.inwards().then(shape.outwards()).point(30.0, 40.0);
            assert!((x - 30.0).abs() < 1e-9 && (y - 40.0).abs() < 1e-9);
        }
    }

    #[test]
    fn states_that_are_left_open_are_counted() {
        for (text, is) in [
            ("q 1 0 0 1 0 0 cm Q", (0, 0)),
            ("q q Q", (1, 0)),
            ("Q Q q", (1, 2)),
            ("(q \\) q) Tj /q gs % q\nq", (1, 0)),
            ("BI /W 1 ID q q\x01 EI q", (1, 0)),
            ("[(Q)] TJ qq", (0, 0)),
        ] {
            assert_eq!(balance(text.as_bytes()), is, "{text}");
        }
    }
}

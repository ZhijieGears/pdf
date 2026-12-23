//! What a page is drawn by: a row of words, with names and texts before them.

use crate::object::is_space;

/// One thing in a page.
#[cfg_attr(
    not(any(feature = "preview", feature = "read")),
    expect(
        dead_code,
        reason = "names and texts are looked at only where pages are drawn or read"
    )
)]
pub(crate) enum Part<'a> {
    Word(&'a [u8]),
    Name(&'a [u8]),
    /// A text to be shown, by its length in bytes.
    Text(usize),
}

/// Goes through what a page is drawn by.
pub(crate) fn parts<'a>(content: &'a [u8], mut each: impl FnMut(Part<'a>)) {
    let mut at = 0;
    let regular = |b: u8| !is_space(b) && !b"()<>[]{}/%".contains(&b);
    let word = |from: usize| {
        let rest = content.get(from..).unwrap_or_default();
        let end = rest.iter().position(|b| !regular(*b));
        rest.get(..end.unwrap_or(rest.len())).unwrap_or_default()
    };
    while let Some(&b) = content.get(at) {
        match b {
            b'(' => {
                let (from, mut deep) = (at, 0);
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
                each(Part::Text(at - from));
            }
            b'<' => {
                let rest = content.get(at + 1..).unwrap_or_default();
                let end = rest.iter().position(|b| matches!(b, b'<' | b'>'));
                let end = end.unwrap_or(rest.len());
                each(Part::Text(end / 2 + 1));
                at += end + 2;
            }
            b'%' => {
                let rest = content.get(at..).unwrap_or_default();
                at += memchr::memchr2(b'\n', b'\r', rest).unwrap_or(rest.len());
            }
            b'/' => {
                let name = word(at + 1);
                each(Part::Name(name));
                at += 1 + name.len();
            }
            _ if regular(b) => {
                let name = word(at);
                at += name.len();
                each(Part::Word(name));
                // A picture in the page itself: any bytes, up to its end.
                if name == b"ID" {
                    let rest = content.get(at..).unwrap_or_default();
                    let end = memchr::memmem::find_iter(rest, b"EI").find(|n| {
                        let before = n.checked_sub(1).and_then(|n| rest.get(n)).copied();
                        let after = rest.get(n + 2).copied();
                        before.is_some_and(is_space) && after.is_none_or(|b| !regular(b))
                    });
                    at += end.map_or(rest.len(), |n| n + 2);
                }
            }
            _ => at += 1,
        }
    }
}

/// How many states of drawing a page leaves open at its end, and how many more it closes than it opened.
pub(crate) fn balance(content: &[u8]) -> (usize, usize) {
    let (mut open, mut lacking) = (0_usize, 0_usize);
    parts(content, |part| match part {
        Part::Word(b"q") => open += 1,
        Part::Word(b"Q") if open == 0 => lacking += 1,
        Part::Word(b"Q") => open -= 1,
        Part::Word(_) | Part::Name(_) | Part::Text(_) => {}
    });
    (open, lacking)
}

#[cfg(test)]
mod tests {
    use super::*;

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

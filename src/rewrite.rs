//! Writes a page anew without what goes: letters, lines, shapes and pictures.

use std::collections::{HashMap, HashSet};

use kurbo::{BezPath, Point, Rect, Shape as _};

use crate::blank::blank;
use crate::build::around_content;
use crate::check::check;
use crate::content::balance;
use crate::cut::{cut_line, cut_shape, is_box, meets};
use crate::error::Error;
use crate::filter::{Budget, unpack};
use crate::object::{Dict, Object};
use crate::ops::{Op, Ops};
use crate::page::{Shape, number};
use crate::pdf::dict_of;
use crate::reader::{Reader, Spot, With, interpret};
use crate::sheets::{Engine, Mark, Paper, State, Uses, Walk, fresh, named, told};

/// What is said in place of a part of a page.
pub(crate) const SAID: [&str; 4] = ["ActualText", "Alt", "E", "T"];

/// Something that goes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Zone {
    /// What of letters and lines goes.
    pub rect: Rect,
    /// What of pictures goes, and is painted over.
    pub wide: Rect,
    /// Letters go that are partly in it, not only those that stand in it.
    pub parts: bool,
}

impl Zone {
    pub fn takes(&self, spot: &Spot) -> bool {
        let own = spot.ink.unwrap_or_else(|| spot.around());
        if self.parts && spot.ink.is_some() {
            meets(own.inflate(-0.01, -0.01), self.rect)
        } else {
            self.rect.contains(own.center())
        }
    }
}

/// What a paper has become.
pub(crate) struct Done<'p> {
    pub content: Vec<u8>,
    pub uses: Dict<'p>,
}

impl<'p> Engine<'p> {
    /// Finds out what of the lines, shapes and pictures of a paper goes.
    pub fn cut(&mut self, paper: &mut Paper<'p>, zones: &[Zone], dots: u64) -> Result<(), Error> {
        if zones.is_empty() {
            return Ok(());
        }
        for at in 0..paper.sheets.len() {
            self.cut_sheet(paper, at, zones, dots)?;
        }
        Ok(())
    }

    fn cut_sheet(
        &mut self,
        paper: &mut Paper<'p>,
        at: usize,
        zones: &[Zone],
        dots: u64,
    ) -> Result<(), Error> {
        let rects: Vec<Rect> = zones.iter().map(|z| z.rect).collect();
        let wides: Vec<Rect> = zones.iter().map(|z| z.wide).collect();
        let Some(sheet) = paper.sheets.get_mut(at) else {
            return Ok(());
        };
        let content = std::mem::take(&mut sheet.content);
        let uses = sheet.uses.clone();
        let mut edits = std::mem::take(&mut sheet.edits);
        let mut added = Vec::new();
        let mut walk = Walk::new(sheet.start.clone());
        let mut fonts = std::mem::take(&mut paper.fonts);
        // The path that is being made, from which step on, and whether it bounds what follows.
        let mut path = BezPath::new();
        let mut first = None;
        let mut bounds: Option<bool> = None;
        for op in Ops::new(&content) {
            walk.step(&op, &uses, self, &mut fonts)?;
            let now = &mut walk.now;
            let is_open = !path.elements().is_empty();
            match op.verb {
                b"m" | b"l" | b"c" | b"v" | b"y" | b"re" | b"h" => {
                    first = first.or(Some(op.number));
                    build(&mut path, &op);
                }
                b"W" | b"W*" => bounds = Some(op.verb == b"W*"),
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                    if matches!(op.verb, b"s" | b"b" | b"b*") && is_open {
                        path.close_path();
                    }
                    let mut whole = std::mem::take(&mut path);
                    whole.apply_affine(now.to);
                    let from = first.take().unwrap_or(op.number);
                    let how = Paint {
                        fills: match op.verb {
                            b"f" | b"F" | b"B" | b"b" => Some(false),
                            b"f*" | b"B*" | b"b*" => Some(true),
                            _ => None,
                        },
                        draws: matches!(op.verb, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*"),
                        bounds: bounds.take(),
                    };
                    if let Some(new) = how.cut(&whole, &rects, now) {
                        for step in from..op.number {
                            edits.insert(step, Vec::new());
                        }
                        edits.insert(op.number, new);
                        paper.gone.push((at, op.number));
                    }
                    if how.bounds.is_some() {
                        now.clip = now.clip.intersect(whole.bounding_box());
                    }
                }
                b"sh" => {
                    let own = op.name().and_then(|n| uses.find("Shading", n));
                    let own = own.map(|o| self.pdf.file.follow(o)).unwrap_or_default();
                    if self.is_mesh(&own) && wides.iter().any(|z| meets(*z, now.clip)) {
                        edits.insert(op.number, Vec::new());
                        paper.gone.push((at, op.number));
                    }
                }
                b"Do" | b"BI" => {
                    let object = match (op.picture, op.told.first()) {
                        (Some(data), Some(Object::Dict(dict))) => {
                            Object::Stream(self.spaces(dict, &uses), data.to_vec().into())
                        }
                        _ => {
                            let found = op.name().and_then(|n| uses.find("XObject", n));
                            found.cloned().unwrap_or_default()
                        }
                    };
                    let is_picture = self
                        .pdf
                        .file
                        .follow(&object)
                        .dict()
                        .is_some_and(|d| op.picture.is_some() || d.is("Subtype", "Image"));
                    let place = now.to.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0));
                    if !is_picture || !wides.iter().any(|z| meets(*z, place)) {
                        continue;
                    }
                    if let Some(n) = object.reference() {
                        self.old.insert(n);
                    }
                    let mut new = Vec::new();
                    let is_whole = wides.iter().any(|z| z.union(place) == *z);
                    if !is_whole
                        && let Some((picture, mask)) =
                            blank(self.pdf, &object, now.to, &wides, dots, self.free())?
                    {
                        let name = fresh('P', op.number);
                        new = format!("/{name} Do\n").into_bytes();
                        let mut picture = picture;
                        if let Some(mask) = mask
                            && let Object::Stream(dict, _) = &mut picture
                        {
                            let number = self.number();
                            self.changed.insert(number, mask);
                            dict.set("SMask", Object::Ref(number));
                        }
                        let number = self.number();
                        self.changed.insert(number, picture);
                        added.push(("XObject", name, Object::Ref(number)));
                    }
                    edits.insert(op.number, new);
                    paper.gone.push((at, op.number));
                }
                _ => {}
            }
        }
        paper.fonts = fonts;
        if let Some(sheet) = paper.sheets.get_mut(at) {
            sheet.content = content;
            sheet.edits = edits;
            sheet.added = added;
        }
        Ok(())
    }

    /// What a picture in a content says of itself, with the colors that the page has a name for.
    fn spaces(&self, dict: &Dict<'_>, uses: &Uses<'p>) -> Dict<'p> {
        let mut own = dict_of(Object::Dict(dict.clone()).owned());
        own.set("Subtype", Object::name("Image"));
        let found = |o: &Object<'p>| match o {
            Object::Name(name) => uses
                .find("ColorSpace", std::str::from_utf8(name).ok()?)
                .cloned(),
            _ => None,
        };
        match own.get("ColorSpace").cloned() {
            Some(Object::List(all)) => {
                let all = all.into_iter().map(|o| found(&o).unwrap_or(o));
                own.set("ColorSpace", Object::List(all.collect()));
            }
            Some(one) => {
                if let Some(space) = found(&one) {
                    own.set("ColorSpace", space);
                }
            }
            None => {}
        }
        own
    }
}

/// Goes on with a path.
fn build(path: &mut BezPath, op: &Op<'_>) {
    let at = |x: f64, y: f64| Point::new(x, y);
    let last = path.elements().last().and_then(kurbo::PathEl::end_point);
    let is_open = !path.elements().is_empty();
    match (op.verb, last) {
        (b"m", _) => {
            if let Some([x, y]) = op.numbers() {
                path.move_to(at(x, y));
            }
        }
        (b"re", _) => {
            if let Some([x, y, w, h]) = op.numbers() {
                path.move_to(at(x, y));
                path.line_to(at(x + w, y));
                path.line_to(at(x + w, y + h));
                path.line_to(at(x, y + h));
                path.close_path();
            }
        }
        (b"h", _) if is_open => path.close_path(),
        (b"l", _) => {
            if let Some([x, y]) = op.numbers() {
                if is_open {
                    path.line_to(at(x, y));
                } else {
                    path.move_to(at(x, y));
                }
            }
        }
        (b"c", _) if is_open => {
            if let Some([a, b, c, d, e, f]) = op.numbers() {
                path.curve_to(at(a, b), at(c, d), at(e, f));
            }
        }
        (b"v", _) if is_open => {
            if let Some([c, d, e, f]) = op.numbers() {
                path.curve_to(last.unwrap_or(at(c, d)), at(c, d), at(e, f));
            }
        }
        (b"y", _) if is_open => {
            if let Some([a, b, e, f]) = op.numbers() {
                path.curve_to(at(a, b), at(e, f), at(e, f));
            }
        }
        _ => {}
    }
}

/// How a path is painted; each says whether what lies twice within it is outside.
struct Paint {
    fills: Option<bool>,
    draws: bool,
    bounds: Option<bool>,
}

impl Paint {
    /// The steps that paint what is left of a path; none if it stays as it is.
    fn cut(&self, path: &BezPath, zones: &[Rect], now: &State<'_>) -> Option<Vec<u8>> {
        let fill = self
            .fills
            .and_then(|_| cut_shape(path, zones, now.tells[0]));
        let line = if self.draws {
            cut_line(path, zones)
        } else {
            None
        };
        let bound = self
            .bounds
            .filter(|_| !is_box(path))
            .and_then(|_| cut_shape(path, zones, false));
        if fill.is_none() && line.is_none() && bound.is_none() {
            return None;
        }
        let back = now.to.inverse();
        let mut out = Vec::new();
        let mut write = |path: &BezPath, verb: &str| {
            if path.is_finite() && back.is_finite() {
                put(&(back * path), &mut out);
                out.extend_from_slice(verb.as_bytes());
                out.push(b'\n');
            }
        };
        if let Some(twice) = self.fills {
            let size = path.bounding_box().size();
            let verb = if twice { "f*" } else { "f" };
            match &fill {
                // Thin ones each by itself: programs draw one with care, and two in one go without. All others in one go: else a line is seen between them.
                Some(left) if is_box(path) && size.min_side() < 3.0 => {
                    let parts = left
                        .elements()
                        .chunk_by(|_, next| !matches!(next, kurbo::PathEl::MoveTo(_)));
                    parts.for_each(|part| write(&part.iter().copied().collect(), verb));
                }
                _ => write(fill.as_ref().unwrap_or(path), verb),
            }
        }
        if self.draws {
            write(line.as_ref().unwrap_or(path), "S");
        }
        if let Some(twice) = self.bounds {
            let own = bound.as_ref().unwrap_or(path);
            if own.elements().is_empty() {
                out.extend_from_slice(b"0 0 0 0 re W n\n");
            } else {
                write(own, if twice { "W* n" } else { "W n" });
            }
        }
        Some(out)
    }
}

/// Writes a path.
fn put(path: &BezPath, out: &mut Vec<u8>) {
    use kurbo::PathEl;
    let mut last = Point::ZERO;
    let mut say = |points: &[Point], verb: &str| {
        for p in points {
            out.extend_from_slice(format!("{} {} ", number(p.x), number(p.y)).as_bytes());
        }
        out.extend_from_slice(verb.as_bytes());
        out.push(b'\n');
    };
    let mut rest = path.elements();
    while let Some((part, more)) = rest.split_first() {
        // A box as such: programs draw thin ones with more care.
        if let [
            PathEl::MoveTo(a),
            PathEl::LineTo(b),
            PathEl::LineTo(c),
            PathEl::LineTo(d),
            PathEl::ClosePath,
            ..,
        ] = rest
        {
            let far = |p: f64, q: f64| (p - q).abs() > 1e-6;
            let across = !far(a.y, b.y) && !far(b.x, c.x) && !far(c.y, d.y) && !far(d.x, a.x);
            let down = !far(a.x, b.x) && !far(b.y, c.y) && !far(c.x, d.x) && !far(d.y, a.y);
            if across || down {
                // It goes across first, and must go round the same way as before.
                let (from, to) = if across { (a, c) } else { (b, d) };
                say(&[*from, Point::new(to.x - from.x, to.y - from.y)], "re");
                rest = rest.get(5..).unwrap_or_default();
                continue;
            }
        }
        rest = more;
        match *part {
            PathEl::MoveTo(p) => say(&[p], "m"),
            PathEl::LineTo(p) => say(&[p], "l"),
            PathEl::QuadTo(a, b) => say(&[last.lerp(a, 2.0 / 3.0), b.lerp(a, 2.0 / 3.0), b], "c"),
            PathEl::CurveTo(a, b, c) => say(&[a, b, c], "c"),
            PathEl::ClosePath => say(&[], "h"),
        }
        last = part.end_point().unwrap_or(last);
    }
}

/// How wide letters are, in thousandths of their size, by their typeface and their code.
type Widths = HashMap<(usize, Vec<u8>), f64>;

/// Writes letters that stay to where they stood.
struct Pen<'w> {
    widths: &'w Widths,
    out: Vec<u8>,
    /// A place that was given, and none was written at yet.
    place: Option<Vec<u8>>,
    /// How far on from there, or from the beginning of the last line.
    moved: Option<(f64, f64)>,
    /// How far on along the line, in its own numbers.
    gap: f64,
}

impl Pen<'_> {
    /// Goes to where it has been told to.
    fn go(&mut self) {
        if let Some(place) = self.place.take() {
            self.out.extend_from_slice(&place);
        }
        if let Some((x, y)) = self.moved.take() {
            self.out
                .extend_from_slice(format!("{} {} Td\n", number(x), number(y)).as_bytes());
        }
    }

    fn show(&mut self, op: &Op<'_>, now: &State<'_>, gone: &[bool]) {
        let (Some(font), true) = (&now.font, gone.contains(&true) || self.gap != 0.0) else {
            if !gone.contains(&true) {
                self.go();
                self.gap = 0.0;
                let all = Object::List(told(op).to_vec());
                all.write(&mut self.out);
                self.out.extend_from_slice(b" TJ\n");
            }
            return;
        };
        let scale = now.size * now.wide;
        let mut gap = if scale == 0.0 {
            0.0
        } else {
            -self.gap * 1000.0 / scale
        };
        let mut left: Vec<Object<'static>> = Vec::new();
        let mut text: Vec<u8> = Vec::new();
        let mut gone = gone.iter();
        for object in told(op) {
            let Some(own) = object.text() else {
                if let Some(n) = object.number() {
                    if !text.is_empty() {
                        left.push(Object::Text(std::mem::take(&mut text).into()));
                    }
                    gap += n;
                }
                continue;
            };
            for code in font.split(own) {
                if gone.next() == Some(&true) {
                    if !text.is_empty() {
                        left.push(Object::Text(std::mem::take(&mut text).into()));
                    }
                    let width = self
                        .widths
                        .get(&(font.key, code.to_vec()))
                        .copied()
                        .unwrap_or(0.0);
                    let more = now.letter + if code == b" " { now.word } else { 0.0 };
                    gap -= width
                        + if now.size == 0.0 {
                            0.0
                        } else {
                            more * 1000.0 / now.size
                        };
                } else {
                    if gap != 0.0 {
                        left.push(Object::Num(gap));
                        gap = 0.0;
                    }
                    text.extend_from_slice(code);
                }
            }
        }
        if !text.is_empty() {
            left.push(Object::Text(text.into()));
        }
        if left.iter().any(|o| o.text().is_some()) {
            self.go();
            Object::List(left).write(&mut self.out);
            self.out.extend_from_slice(b" TJ\n");
        }
        self.gap = -gap * scale / 1000.0;
    }
}

impl<'p> Engine<'p> {
    /// How wide the letters are that go: each is drawn twice, and the second stands so far from the first.
    fn widths(&self, paper: &Paper<'p>) -> Result<Widths, Error> {
        let mut asked: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut known = HashSet::new();
        for sheet in &paper.sheets {
            let is_asked = |n: &usize| paper.shown.get(*n).is_some_and(|s| s.gone.contains(&true));
            if !sheet.shown.values().any(is_asked) {
                continue;
            }
            let mut walk = Walk::new(sheet.start.clone());
            let mut fonts = paper.fonts.clone();
            for op in Ops::new(&sheet.content) {
                walk.step(&op, &sheet.uses, self, &mut fonts)?;
                let shown = sheet
                    .shown
                    .get(&op.number)
                    .and_then(|n| paper.shown.get(*n));
                let (Some(shown), Some(font)) = (shown, &walk.now.font) else {
                    continue;
                };
                let codes = told(&op)
                    .iter()
                    .filter_map(Object::text)
                    .flat_map(|t| font.split(t));
                for (code, _) in codes.zip(&shown.gone).filter(|(_, gone)| **gone) {
                    let one = (font.key, code.to_vec());
                    if known.insert(one.clone()) {
                        asked.push(one);
                    }
                }
            }
        }
        let mut widths = Widths::new();
        if asked.is_empty() {
            return Ok(widths);
        }
        let mut fonts = Dict::default();
        for font in &paper.fonts {
            fonts.0.push((
                fresh('T', font.key).into_bytes().into(),
                font.object.clone(),
            ));
        }
        let mut out = b"BT\n".to_vec();
        for (n, (font, code)) in asked.iter().enumerate() {
            out.extend_from_slice(
                format!(
                    "/X <</MCID {n}>> BDC /{} 1000 Tf 1 0 0 1 0 0 Tm ",
                    fresh('T', *font)
                )
                .as_bytes(),
            );
            Object::Text([&code[..], &code[..]].concat().into()).write(&mut out);
            out.extend_from_slice(b" Tj EMC\n");
        }
        out.extend_from_slice(b"ET\n");
        let page = Dict::default()
            .with(
                "Resources",
                Object::Dict(Dict::default().with("Font", Object::Dict(fonts))),
            )
            .with("Contents", Object::Ref(self.free()));
        let shape = Shape::blank(1000.0, 1000.0);
        let changed = HashMap::from([(self.free(), Object::Stream(Dict::default(), out.into()))]);
        let bytes = self.alone(page, shape, changed)?;
        check(&bytes, None, self.read.unpacked)?;
        let mut reader = Reader::new(usize::MAX, With::Spots);
        interpret(bytes, Rect::new(0.0, 0.0, 1000.0, 1000.0), &mut reader)?;
        for pair in reader.spots.windows(2) {
            if let [a, b] = pair
                && (a.by.0, a.by.1, b.by.1) == (b.by.0, 1, 2)
                && let Some(key) = usize::try_from(a.by.0).ok().and_then(|n| asked.get(n))
            {
                let way = b.from - a.from;
                // Across to the right, or down, where one goes down by less than nothing.
                let width = if way.x.abs() >= way.y.abs() {
                    way.x
                } else {
                    -way.y
                };
                widths.insert(key.clone(), width);
            }
        }
        Ok(widths)
    }

    /// Writes a paper anew; none if nothing of it went.
    pub fn rewrite(&mut self, paper: &mut Paper<'p>) -> Result<Option<Done<'p>>, Error> {
        for (sheet, _) in &paper.gone {
            if let Some(sheet) = paper.sheets.get_mut(*sheet) {
                sheet.touched = true;
            }
        }
        // Those that use others come before them.
        for at in (0..paper.sheets.len()).rev() {
            let sheet = paper.sheets.get(at);
            if let Some((_, above, _)) = sheet.filter(|s| s.touched).and_then(|s| s.from)
                && let Some(above) = paper.sheets.get_mut(above)
            {
                above.touched = true;
            }
        }
        if !paper.sheets.first().is_some_and(|s| s.touched) {
            return Ok(None);
        }
        let widths = self.widths(paper)?;
        let first = self.numbers(paper.sheets.len())?;
        let mut done = None;
        for at in 0..paper.sheets.len() {
            let Some(sheet) = paper.sheets.get(at) else {
                break;
            };
            if !sheet.touched && !sheet.leans {
                continue;
            }
            let (content, uses) = self.write(paper, at, &widths, first)?;
            match paper.sheets.get(at).and_then(|s| s.dict.clone()) {
                None => done = Some(Done { content, uses }),
                Some(mut dict) => {
                    for name in [
                        "Filter",
                        "DecodeParms",
                        "Length",
                        "Metadata",
                        "PieceInfo",
                        "LastModified",
                        "OPI",
                        "Ref",
                    ] {
                        dict.remove(name);
                    }
                    dict.set("Resources", Object::Dict(uses));
                    self.changed
                        .insert(first + at as u32, Object::Stream(dict, content.into()));
                }
            }
        }
        Ok(done)
    }

    /// Writes one content anew, with what it uses. Others within it have their numbers from the first on.
    fn write(
        &mut self,
        paper: &Paper<'p>,
        at: usize,
        widths: &Widths,
        first: u32,
    ) -> Result<(Vec<u8>, Dict<'p>), Error> {
        let Some(sheet) = paper.sheets.get(at) else {
            return Ok(Default::default());
        };
        let mut uses: Dict<'p> = Dict::default();
        let mut use_it = |sort: &'static str, name: &[u8], object: &Object<'p>| {
            if uses.get(sort).is_none() {
                uses.set(sort, Object::Dict(Dict::default()));
            }
            let own = uses.0.iter_mut().find(|(n, _)| **n == *sort.as_bytes());
            if let Some((_, Object::Dict(own))) = own
                && !own.0.iter().any(|(n, _)| **n == *name)
            {
                own.0.push((name.to_vec().into(), object.clone()));
            }
        };
        for name in ["DefaultGray", "DefaultRGB", "DefaultCMYK"] {
            if let Some(space) = sheet.uses.find("ColorSpace", name) {
                use_it("ColorSpace", name.as_bytes(), space);
            }
        }
        for (sort, name, object) in &sheet.added {
            use_it(sort, name.as_bytes(), object);
        }
        // Marked parts of which something went, or that tell of it.
        let mut marks: HashMap<usize, &Mark<'p>> = HashMap::new();
        let own = || {
            paper
                .gone
                .iter()
                .filter(|(s, _)| *s == at)
                .map(|(_, step)| *step)
        };
        let through = sheet
            .kids
            .iter()
            .filter(|(_, k)| paper.sheets.get(**k).is_some_and(|s| s.touched));
        let steps: Vec<usize> = own().chain(through.map(|(step, _)| *step)).collect();
        for mark in paper.marks.iter().filter(|m| m.sheet == at) {
            if steps.iter().any(|s| (mark.from..=mark.to).contains(s)) {
                marks.insert(mark.from, mark);
            }
        }
        let mut pen = Pen {
            widths,
            out: Vec::with_capacity(sheet.content.len()),
            place: None,
            moved: None,
            gap: 0.0,
        };
        let mut walk = Walk::new(sheet.start.clone());
        let mut fonts = paper.fonts.clone();
        for op in Ops::new(&sheet.content) {
            walk.step(&op, &sheet.uses, self, &mut fonts)?;
            let now = &walk.now;
            if let Some(new) = sheet.edits.get(&op.number) {
                pen.out.extend_from_slice(new);
                continue;
            }
            if let Some(kid) = sheet.kids.get(&op.number)
                && let Some(own) = paper.sheets.get(*kid)
                && (own.touched || own.leans)
            {
                let new = Object::Ref(first + *kid as u32);
                if op.verb == b"Do" {
                    let name = fresh('F', *kid);
                    use_it("XObject", name.as_bytes(), &new);
                    pen.out
                        .extend_from_slice(format!("/{name} Do\n").as_bytes());
                } else {
                    let state = op.name().and_then(|n| sheet.uses.find("ExtGState", n));
                    let mut state =
                        dict_of(state.map(|o| self.pdf.file.follow(o)).unwrap_or_default());
                    let mask = dict_of(self.pdf.file.find(&state, "SMask"));
                    state.set("SMask", Object::Dict(mask.with("G", new)));
                    let name = fresh('G', *kid);
                    use_it("ExtGState", name.as_bytes(), &Object::Dict(state));
                    pen.out
                        .extend_from_slice(format!("/{name} gs\n").as_bytes());
                }
                continue;
            }
            if let Some(mark) = marks.get(&op.number)
                && SAID.iter().any(|n| mark.said.get(n).is_some())
            {
                let mut said = mark.said.clone();
                for name in SAID {
                    said.remove(name);
                }
                let name = fresh('M', op.number);
                use_it("Properties", name.as_bytes(), &Object::Dict(said));
                op.told.first().unwrap_or(&Object::Null).write(&mut pen.out);
                pen.out
                    .extend_from_slice(format!(" /{name} BDC\n").as_bytes());
                continue;
            }
            match op.verb {
                b"BT" | b"ET" => {
                    (pen.place, pen.moved, pen.gap) = (None, None, 0.0);
                    op.write(&mut pen.out);
                }
                b"Tm" => {
                    let mut place = Vec::new();
                    op.write(&mut place);
                    (pen.place, pen.moved, pen.gap) = (Some(place), None, 0.0);
                }
                b"Td" | b"TD" | b"T*" | b"'" | b"\"" | b"Tj" | b"TJ" => {
                    let [x, y] = match op.verb {
                        b"Td" | b"TD" => op.numbers().unwrap_or_default(),
                        b"Tj" | b"TJ" => [0.0, 0.0],
                        _ => [0.0, -now.lead],
                    };
                    if !matches!(op.verb, b"Tj" | b"TJ") {
                        let (a, b) = pen.moved.unwrap_or_default();
                        pen.moved = Some((a + x, b + y));
                        pen.gap = 0.0;
                    }
                    if op.verb == b"TD" {
                        pen.out
                            .extend_from_slice(format!("{} TL\n", number(now.lead)).as_bytes());
                    }
                    if op.verb == b"\"" {
                        let own = format!("{} Tw {} Tc\n", number(now.word), number(now.letter));
                        pen.out.extend_from_slice(own.as_bytes());
                    }
                    if let Some(shown) = sheet
                        .shown
                        .get(&op.number)
                        .and_then(|n| paper.shown.get(*n))
                    {
                        pen.show(&op, now, &shown.gone);
                    }
                }
                b"q" | b"Q" | b"cm" => {
                    pen.go();
                    op.write(&mut pen.out);
                }
                // A point that is marked: only what is said of it could matter.
                b"DP" | b"MP" => {}
                _ => {
                    for (sort, name) in named(&op) {
                        let known = sheet
                            .uses
                            .find(sort, std::str::from_utf8(name).unwrap_or_default());
                        if let Some(object) = known {
                            use_it(sort, name, object);
                        }
                    }
                    op.write(&mut pen.out);
                }
            }
        }
        Ok((pen.out, uses))
    }
}

impl<'p> Engine<'p> {
    /// Takes out of the lists of what something uses that of which a part went elsewhere, if it does not use it.
    pub fn prune(&mut self, number: u32, object: &mut Object<'p>) -> Result<(), Error> {
        let pdf = self.pdf;
        let Some(dict) = object.dict() else {
            return Ok(());
        };
        let mut uses = dict_of(pdf.file.find(dict, "Resources"));
        let mut own = dict_of(pdf.file.find(&uses, "XObject"));
        let is_old = |o: &Object<'p>| o.reference().is_some_and(|n| self.old.contains(&n));
        if !own.0.iter().any(|(_, o)| is_old(o)) {
            return Ok(());
        }
        let budget = Budget::new(self.read.unpacked);
        let mut used: HashSet<Vec<u8>> = HashSet::new();
        let mut see = |content: &[u8]| {
            for op in Ops::new(content).filter(|op| op.verb == b"Do") {
                used.extend(named(&op).into_iter().map(|(_, n)| n.to_vec()));
            }
        };
        match object {
            Object::Stream(dict, data) if dict.get("Type").is_none_or(|t| !t.is_name("Page")) => {
                see(&unpack(dict, data, &budget)?.unwrap_or_default());
            }
            _ => {
                let page = pdf.file.leaves.iter().position(|l| l.number == number);
                match page {
                    // What was written anew has only what it uses.
                    Some(page) if *object == pdf.file.get(number) => {
                        see(&self.source(page)?.content)
                    }
                    _ => return Ok(()),
                }
            }
        }
        for (_, o) in &own.0 {
            if let Object::Stream(dict, data) = pdf.file.follow(o)
                && dict.get("Resources").is_none()
                && dict.is("Subtype", "Form")
            {
                see(&unpack(&dict, &data, &budget)?.unwrap_or_default());
            }
        }
        own.0
            .retain(|(name, o)| !is_old(o) || used.contains(&**name));
        uses.set("XObject", Object::Dict(own));
        if let Object::Dict(dict) | Object::Stream(dict, _) = object {
            dict.set("Resources", Object::Dict(uses));
        }
        Ok(())
    }
}

/// A content with boxes over it.
pub(crate) fn boxed(content: &[u8], zones: &[Zone], shape: &Shape, color: [u8; 3]) -> Vec<u8> {
    let (open, close) = around_content(balance(content));
    let mut end = close;
    end.push_str("q ");
    shape.inwards().write(&mut end);
    for part in color {
        end.push_str(&number(f64::from(part) / 255.0));
        end.push(' ');
    }
    end.push_str("rg\n");
    let height = shape.size().1;
    for zone in zones {
        let own = zone.wide;
        for n in [own.x0, height - own.y1, own.width(), own.height()] {
            end.push_str(&number(n));
            end.push(' ');
        }
        end.push_str("re\n");
    }
    end.push_str("f Q\n");
    [open.as_bytes(), content, end.as_bytes()].concat()
}

//! Writes pictures as JPEG: baseline, with colors at half the size, and with tables made for the picture.

/// The order in which the 64 numbers of a square are written.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// How coarse each number may be, as the standard proposes it: for light, and for color.
const COARSE: [[u16; 64]; 2] = [
    [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69,
        56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81,
        104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ],
    [
        17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99,
        99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];

/// The numbers of a square, the way they are written.
type Square = [i16; 64];

/// One of the colors of a picture: rows of numbers from 0 to 255.
struct Plane {
    width: usize,
    dots: Vec<f32>,
}

impl Plane {
    /// Half as wide and high.
    fn halved(&self) -> Self {
        let width = self.width.div_ceil(2);
        let mut dots = Vec::with_capacity(self.dots.len() / 4 + width);
        for rows in self.dots.chunks(self.width * 2) {
            let (above, below) = rows.split_at(self.width.min(rows.len()));
            let below = if below.is_empty() { above } else { below };
            for (a, b) in above.chunks(2).zip(below.chunks(2)) {
                let sum: f32 = a.iter().chain(b).sum();
                dots.push(sum / (a.len() + b.len()) as f32);
            }
        }
        Self { width, dots }
    }

    /// Eight rows of eight, from this place; past an edge its last dots go on.
    fn square(&self, across: usize, down: usize, out: &mut [[f32; 8]; 8]) {
        let height = self.dots.len() / self.width;
        for (n, row) in out.iter_mut().enumerate() {
            let y = (down * 8 + n).min(height - 1);
            let own = self.dots.get(y * self.width..(y + 1) * self.width);
            let own = own.unwrap_or_default();
            let from = across * 8;
            if let Some(whole) = own.get(from..from + 8) {
                for (to, dot) in row.iter_mut().zip(whole) {
                    *to = dot - 128.0;
                }
            } else {
                let last = own.last().copied().unwrap_or(128.0);
                for (k, to) in row.iter_mut().enumerate() {
                    *to = own.get(from + k).copied().unwrap_or(last) - 128.0;
                }
            }
        }
    }
}

type Waves = [[f32; 8]; 8];

fn waves() -> Waves {
    std::array::from_fn(|u| {
        let scale = if u == 0 { 0.125_f32.sqrt() } else { 0.5 };
        std::array::from_fn(|x| {
            let turn = std::f32::consts::PI * (2 * x + 1) as f32 * u as f32 / 16.0;
            scale * turn.cos()
        })
    })
}

/// Rows of one times columns of the other, turned over: twice this is there and back.
fn times(waves: &Waves, square: &Waves) -> Waves {
    let mut out = [[0.0; 8]; 8];
    for (row, own) in square.iter().enumerate() {
        for (to, wave) in out.iter_mut().zip(waves) {
            let sum = wave.iter().zip(own).map(|(a, b)| a * b).sum();
            if let Some(to) = to.get_mut(row) {
                *to = sum;
            }
        }
    }
    out
}

/// How often each byte is written, and with which bits.
struct Table {
    count: [u32; 257],
    /// How many of each length, and which, by their length.
    lengths: [u8; 16],
    bytes: Vec<u8>,
    bits: Vec<(u16, u8)>,
}

impl Table {
    fn new() -> Self {
        Self {
            count: [0; 257],
            lengths: [0; 16],
            bytes: Vec::new(),
            bits: vec![(0, 0); 256],
        }
    }

    fn seen(&mut self, byte: u8) {
        if let Some(count) = self.count.get_mut(usize::from(byte)) {
            *count += 1;
        }
    }

    /// Finds the shortest bits, none longer than 16, as the standard describes it in its annex K.2.
    fn settle(&mut self) {
        // One more, so that no byte has bits that are all ones.
        self.count[256] = 1;
        let mut size = [0_usize; 257];
        let mut groups: Vec<(u64, usize, Vec<usize>)> = (0..)
            .zip(self.count)
            .filter(|(_, n)| *n > 0)
            .map(|(byte, n)| (u64::from(n), byte, vec![byte]))
            .collect();
        // The rarest two are put together, over and over again.
        let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize, usize)>> = groups
            .iter()
            .enumerate()
            .map(|(at, (n, byte, _))| std::cmp::Reverse((*n, 512 - byte, at)))
            .collect();
        while let (Some(a), Some(b)) = (heap.pop(), heap.pop()) {
            let (std::cmp::Reverse((n, _, a)), std::cmp::Reverse((m, order, b))) = (a, b);
            let mut own = groups
                .get_mut(a)
                .map(|g| std::mem::take(&mut g.2))
                .unwrap_or_default();
            own.extend(
                groups
                    .get_mut(b)
                    .map(|g| std::mem::take(&mut g.2))
                    .unwrap_or_default(),
            );
            for byte in &own {
                if let Some(size) = size.get_mut(*byte) {
                    *size += 1;
                }
            }
            heap.push(std::cmp::Reverse((n + m, order, groups.len())));
            groups.push((n + m, order, own));
        }
        let mut lengths = [0_u32; 258];
        for size in size.iter().filter(|s| **s > 0) {
            if let Some(count) = lengths.get_mut(*size) {
                *count += 1;
            }
        }
        // Two that are too long make room by lengthening a shorter one.
        for long in (17..lengths.len()).rev() {
            while lengths.get(long).is_some_and(|n| *n > 0) {
                let short = (1..long - 1)
                    .rev()
                    .find(|n| lengths.get(*n).is_some_and(|c| *c > 0));
                let Some(short) = short else { break };
                for (at, by) in [(long, -2), (long - 1, 1), (short + 1, 2), (short, -1)] {
                    if let Some(n) = lengths.get_mut(at) {
                        *n = n.saturating_add_signed(by);
                    }
                }
            }
        }
        // The one that was added is among the longest.
        if let Some(last) = lengths.iter_mut().take(17).rfind(|n| **n > 0) {
            *last -= 1;
        }
        for (to, n) in self.lengths.iter_mut().zip(lengths.iter().skip(1)) {
            *to = *n as u8;
        }
        let mut bytes: Vec<(usize, u8)> = (0..=255_u8)
            .map(|b| (size.get(usize::from(b)).copied().unwrap_or(0), b))
            .filter(|(size, _)| *size > 0)
            .collect();
        bytes.sort_unstable();
        self.bytes = bytes.into_iter().map(|(_, b)| b).collect();
        let mut code = 0_u16;
        let mut rest = self.bytes.iter();
        for (length, count) in (1..).zip(self.lengths) {
            for byte in rest.by_ref().take(usize::from(count)) {
                if let Some(to) = self.bits.get_mut(usize::from(*byte)) {
                    *to = (code, length);
                }
                code = code.wrapping_add(1);
            }
            code = code.wrapping_shl(1);
        }
    }
}

struct Bits {
    out: Vec<u8>,
    waiting: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, bits: u16, length: u8) {
        self.waiting = self.waiting << length | u64::from(bits);
        self.count += u32::from(length);
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.waiting >> self.count) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0);
            }
        }
    }
}

/// How many bits a number needs, and those.
fn bits(n: i16) -> (u8, u16) {
    let length = 16 - n.unsigned_abs().leading_zeros() as u8;
    let own = if n < 0 { n.wrapping_sub(1) } else { n } as u16;
    (length, own & ((1_u32 << length) - 1) as u16)
}

/// Goes through a square as it is written: for each step its byte, and the bits behind it.
fn steps(square: &Square, before: i16, mut each: impl FnMut(bool, u8, u8, u16)) {
    let Some((first, rest)) = square.split_first() else {
        return;
    };
    let (length, own) = bits(first.wrapping_sub(before));
    each(true, length, length, own);
    let mut zeros = 0_u8;
    for n in rest {
        if *n == 0 {
            zeros += 1;
            continue;
        }
        while zeros >= 16 {
            each(false, 0xF0, 0, 0);
            zeros -= 16;
        }
        let (length, own) = bits(*n);
        each(false, zeros << 4 | length, length, own);
        zeros = 0;
    }
    if zeros > 0 {
        each(false, 0, 0, 0);
    }
}

/// Writes a picture: rows of dots, with one number for each if it is gray and else with three. The quality is from 1 to 100, as most programs count it.
pub(crate) fn encode(
    dots: &[u8],
    width: u32,
    height: u32,
    is_gray: bool,
    quality: u8,
) -> Option<Vec<u8>> {
    let (wide, high) = (width as usize, height as usize);
    let each = if is_gray { 1 } else { 3 };
    let fits = |n: u32| (1..=65_535).contains(&n);
    if !fits(width) || !fits(height) || dots.len() != wide * high * each {
        return None;
    }
    let quality = i32::from(quality.clamp(1, 100));
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - quality * 2
    };
    let coarse =
        COARSE.map(|table| table.map(|n| ((i32::from(n) * scale + 50) / 100).clamp(1, 255) as u8));
    // Colors in half the size are seen only where the rest is very good.
    let halved = !is_gray && quality < 90;
    let mut planes: Vec<Plane> = Vec::new();
    if is_gray {
        planes.push(Plane {
            width: wide,
            dots: dots.iter().map(|b| f32::from(*b)).collect(),
        });
    } else {
        for [r, g, b, more] in [
            [0.299, 0.587, 0.114, 0.0],
            [-0.168_736, -0.331_264, 0.5, 128.0],
            [0.5, -0.418_688, -0.081_312, 128.0],
        ] {
            let own =
                dots.as_chunks::<3>().0.iter().map(|[x, y, z]| {
                    f32::from(*x) * r + f32::from(*y) * g + f32::from(*z) * b + more
                });
            let own = Plane {
                width: wide,
                dots: own.collect(),
            };
            planes.push(if halved && more > 0.0 {
                own.halved()
            } else {
                own
            });
        }
    }
    let unit = if halved { 16 } else { 8 };
    let (across, down) = (wide.div_ceil(unit), high.div_ceil(unit));
    let waves = waves();
    // Which color each square is of, in the order they are written.
    let mut squares: Vec<(u8, Square)> = Vec::with_capacity(across * down * planes.len() * 2);
    for y in 0..down {
        for x in 0..across {
            for (color, plane) in (0..).zip(&planes) {
                let side = if halved && color == 0 { 2 } else { 1 };
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    if dy >= side || dx >= side {
                        continue;
                    }
                    let mut own = [[0.0; 8]; 8];
                    plane.square(x * side + dx, y * side + dy, &mut own);
                    let own = times(&waves, &times(&waves, &own));
                    let steps = if color == 0 { &coarse[0] } else { &coarse[1] };
                    let mut square = [0_i16; 64];
                    for (to, at) in square.iter_mut().zip(ZIGZAG) {
                        let n = own
                            .get(at / 8)
                            .and_then(|r| r.get(at % 8))
                            .copied()
                            .unwrap_or(0.0);
                        let step = steps.get(at).copied().unwrap_or(1);
                        *to = (n / f32::from(step)).round().clamp(-1023.0, 1023.0) as i16;
                    }
                    squares.push((color, square));
                }
            }
        }
    }
    let mut tables = [Table::new(), Table::new(), Table::new(), Table::new()];
    let mut before = [0_i16; 3];
    let mut turn = |color: u8, square: &Square| {
        let own = before.get_mut(usize::from(color));
        own.map_or(0, |b| std::mem::replace(b, square[0]))
    };
    let table = |color: u8, is_first: bool| usize::from(color > 0) * 2 + usize::from(!is_first);
    for (color, square) in &squares {
        steps(square, turn(*color, square), |is_first, byte, _, _| {
            if let Some(t) = tables.get_mut(table(*color, is_first)) {
                t.seen(byte);
            }
        });
    }
    tables.iter_mut().for_each(Table::settle);

    let mut out = vec![0xFF, 0xD8];
    let mut part = |kind: u8, body: &[u8]| {
        out.extend_from_slice(&[0xFF, kind]);
        out.extend_from_slice(&(body.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(body);
    };
    part(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let sorts = if is_gray { 1 } else { 2 };
    for (n, own) in (0..sorts).zip(&coarse) {
        let mut body = vec![n];
        body.extend(ZIGZAG.iter().filter_map(|at| own.get(*at)));
        part(0xDB, &body);
    }
    let mut frame = vec![8];
    frame.extend_from_slice(&(height as u16).to_be_bytes());
    frame.extend_from_slice(&(width as u16).to_be_bytes());
    frame.push(planes.len() as u8);
    let mut scan = vec![planes.len() as u8];
    for color in 0..planes.len() as u8 {
        let size = if halved && color == 0 { 0x22 } else { 0x11 };
        let own = u8::from(color > 0);
        frame.extend_from_slice(&[color + 1, size, own]);
        scan.extend_from_slice(&[color + 1, own << 4 | own]);
    }
    part(0xC0, &frame);
    for (n, table) in (0_u8..sorts * 2).zip(&tables) {
        let mut body = vec![((n % 2) << 4) | (n / 2)];
        body.extend_from_slice(&table.lengths);
        body.extend_from_slice(&table.bytes);
        part(0xC4, &body);
    }
    scan.extend_from_slice(&[0, 63, 0]);
    part(0xDA, &scan);

    let mut bits = Bits {
        out,
        waiting: 0,
        count: 0,
    };
    let mut before = [0_i16; 3];
    for (color, square) in &squares {
        let own = before.get_mut(usize::from(*color));
        let last = own.map_or(0, |b| std::mem::replace(b, square[0]));
        steps(square, last, |is_first, byte, length, more| {
            let own = tables
                .get(table(*color, is_first))
                .and_then(|t| t.bits.get(usize::from(byte)));
            let (code, size) = own.copied().unwrap_or_default();
            bits.put(code, size);
            bits.put(more, length);
        });
    }
    // The last byte is filled up with ones.
    bits.put(0x7F, 7);
    let mut out = bits.out;
    out.extend_from_slice(&[0xFF, 0xD9]);
    Some(out)
}

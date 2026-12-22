//! What the letters of a form are called, where its typefaces have them, and how wide they are in those every program has.
//! The names come from the Adobe Glyph List, see the file NOTICE.

/// Letters of western Europe: what each is, its name in a typeface, and its width in Helvetica, Helvetica bold, Times, Times bold,
/// Times italic and Times bold italic, in thousandths of the height of a letter.
#[rustfmt::skip]
pub(crate) const LETTERS: &[(char, &str, [u16; 6])] = &[
    (' ', "space", [278, 278, 250, 250, 250, 250]), ('!', "exclam", [278, 333, 333, 333, 333, 389]),
    ('"', "quotedbl", [355, 474, 408, 555, 420, 555]), ('#', "numbersign", [556, 556, 500, 500, 500, 500]),
    ('$', "dollar", [556, 556, 500, 500, 500, 500]), ('%', "percent", [889, 889, 833, 1000, 833, 833]),
    ('&', "ampersand", [667, 722, 778, 833, 778, 778]), ('\'', "quotesingle", [191, 238, 180, 278, 214, 278]),
    ('(', "parenleft", [333, 333, 333, 333, 333, 333]), (')', "parenright", [333, 333, 333, 333, 333, 333]),
    ('*', "asterisk", [389, 389, 500, 500, 500, 500]), ('+', "plus", [584, 584, 564, 570, 675, 570]), (',', "comma", [278, 278, 250, 250, 250, 250]),
    ('-', "hyphen", [333, 333, 333, 333, 333, 333]), ('.', "period", [278, 278, 250, 250, 250, 250]), ('/', "slash", [278, 278, 278, 278, 278, 278]),
    ('0', "zero", [556, 556, 500, 500, 500, 500]), ('1', "one", [556, 556, 500, 500, 500, 500]), ('2', "two", [556, 556, 500, 500, 500, 500]),
    ('3', "three", [556, 556, 500, 500, 500, 500]), ('4', "four", [556, 556, 500, 500, 500, 500]), ('5', "five", [556, 556, 500, 500, 500, 500]),
    ('6', "six", [556, 556, 500, 500, 500, 500]), ('7', "seven", [556, 556, 500, 500, 500, 500]), ('8', "eight", [556, 556, 500, 500, 500, 500]),
    ('9', "nine", [556, 556, 500, 500, 500, 500]), (':', "colon", [278, 333, 278, 333, 333, 333]), (';', "semicolon", [278, 333, 278, 333, 333, 333]),
    ('<', "less", [584, 584, 564, 570, 675, 570]), ('=', "equal", [584, 584, 564, 570, 675, 570]), ('>', "greater", [584, 584, 564, 570, 675, 570]),
    ('?', "question", [556, 611, 444, 500, 500, 500]), ('@', "at", [1015, 975, 921, 930, 920, 832]), ('A', "A", [667, 722, 722, 722, 611, 667]),
    ('B', "B", [667, 722, 667, 667, 611, 667]), ('C', "C", [722, 722, 667, 722, 667, 667]), ('D', "D", [722, 722, 722, 722, 722, 722]),
    ('E', "E", [667, 667, 611, 667, 611, 667]), ('F', "F", [611, 611, 556, 611, 611, 667]), ('G', "G", [778, 778, 722, 778, 722, 722]),
    ('H', "H", [722, 722, 722, 778, 722, 778]), ('I', "I", [278, 278, 333, 389, 333, 389]), ('J', "J", [500, 556, 389, 500, 444, 500]),
    ('K', "K", [667, 722, 722, 778, 667, 667]), ('L', "L", [556, 611, 611, 667, 556, 611]), ('M', "M", [833, 833, 889, 944, 833, 889]),
    ('N', "N", [722, 722, 722, 722, 667, 722]), ('O', "O", [778, 778, 722, 778, 722, 722]), ('P', "P", [667, 667, 556, 611, 611, 611]),
    ('Q', "Q", [778, 778, 722, 778, 722, 722]), ('R', "R", [722, 722, 667, 722, 611, 667]), ('S', "S", [667, 667, 556, 556, 500, 556]),
    ('T', "T", [611, 611, 611, 667, 556, 611]), ('U', "U", [722, 722, 722, 722, 722, 722]), ('V', "V", [667, 667, 722, 722, 611, 667]),
    ('W', "W", [944, 944, 944, 1000, 833, 889]), ('X', "X", [667, 667, 722, 722, 611, 667]), ('Y', "Y", [667, 667, 722, 722, 556, 611]),
    ('Z', "Z", [611, 611, 611, 667, 556, 611]), ('[', "bracketleft", [278, 333, 333, 333, 389, 333]),
    ('\\', "backslash", [278, 278, 278, 278, 278, 278]), (']', "bracketright", [278, 333, 333, 333, 389, 333]),
    ('^', "asciicircum", [469, 584, 469, 581, 422, 570]), ('_', "underscore", [556, 556, 500, 500, 500, 500]),
    ('`', "grave", [333, 333, 333, 333, 333, 333]), ('a', "a", [556, 556, 444, 500, 500, 500]), ('b', "b", [556, 611, 500, 556, 500, 500]),
    ('c', "c", [500, 556, 444, 444, 444, 444]), ('d', "d", [556, 611, 500, 556, 500, 500]), ('e', "e", [556, 556, 444, 444, 444, 444]),
    ('f', "f", [278, 333, 333, 333, 278, 333]), ('g', "g", [556, 611, 500, 500, 500, 500]), ('h', "h", [556, 611, 500, 556, 500, 556]),
    ('i', "i", [222, 278, 278, 278, 278, 278]), ('j', "j", [222, 278, 278, 333, 278, 278]), ('k', "k", [500, 556, 500, 556, 444, 500]),
    ('l', "l", [222, 278, 278, 278, 278, 278]), ('m', "m", [833, 889, 778, 833, 722, 778]), ('n', "n", [556, 611, 500, 556, 500, 556]),
    ('o', "o", [556, 611, 500, 500, 500, 500]), ('p', "p", [556, 611, 500, 556, 500, 500]), ('q', "q", [556, 611, 500, 556, 500, 500]),
    ('r', "r", [333, 389, 333, 444, 389, 389]), ('s', "s", [500, 556, 389, 389, 389, 389]), ('t', "t", [278, 333, 278, 333, 278, 278]),
    ('u', "u", [556, 611, 500, 556, 500, 556]), ('v', "v", [500, 556, 500, 500, 444, 444]), ('w', "w", [722, 778, 722, 722, 667, 667]),
    ('x', "x", [500, 556, 500, 500, 444, 500]), ('y', "y", [500, 556, 500, 500, 444, 444]), ('z', "z", [500, 500, 444, 444, 389, 389]),
    ('{', "braceleft", [334, 389, 480, 394, 400, 348]), ('|', "bar", [260, 280, 200, 220, 275, 220]),
    ('}', "braceright", [334, 389, 480, 394, 400, 348]), ('~', "asciitilde", [584, 584, 541, 520, 541, 570]),
    ('¡', "exclamdown", [333, 333, 333, 333, 389, 389]), ('¢', "cent", [556, 556, 500, 500, 500, 500]),
    ('£', "sterling", [556, 556, 500, 500, 500, 500]), ('¤', "currency", [556, 556, 500, 500, 500, 500]),
    ('¥', "yen", [556, 556, 500, 500, 500, 500]), ('¦', "brokenbar", [260, 280, 200, 220, 275, 220]),
    ('§', "section", [556, 556, 500, 500, 500, 500]), ('¨', "dieresis", [333, 333, 333, 333, 333, 333]),
    ('©', "copyright", [737, 737, 760, 747, 760, 747]), ('ª', "ordfeminine", [370, 370, 276, 300, 276, 266]),
    ('«', "guillemotleft", [556, 556, 500, 500, 500, 500]), ('¬', "logicalnot", [584, 584, 564, 570, 675, 606]),
    ('®', "registered", [737, 737, 760, 747, 760, 747]), ('¯', "macron", [333, 333, 333, 333, 333, 333]),
    ('°', "degree", [400, 400, 400, 400, 400, 400]), ('±', "plusminus", [584, 584, 564, 570, 675, 570]),
    ('²', "twosuperior", [333, 333, 300, 300, 300, 300]), ('³', "threesuperior", [333, 333, 300, 300, 300, 300]),
    ('´', "acute", [333, 333, 333, 333, 333, 333]), ('µ', "mu", [556, 611, 500, 556, 500, 576]), ('¶', "paragraph", [537, 556, 453, 540, 523, 500]),
    ('·', "periodcentered", [278, 278, 250, 250, 250, 250]), ('¸', "cedilla", [333, 333, 333, 333, 333, 333]),
    ('¹', "onesuperior", [333, 333, 300, 300, 300, 300]), ('º', "ordmasculine", [365, 365, 310, 330, 310, 300]),
    ('»', "guillemotright", [556, 556, 500, 500, 500, 500]), ('¼', "onequarter", [834, 834, 750, 750, 750, 750]),
    ('½', "onehalf", [834, 834, 750, 750, 750, 750]), ('¾', "threequarters", [834, 834, 750, 750, 750, 750]),
    ('¿', "questiondown", [611, 611, 444, 500, 500, 500]), ('À', "Agrave", [667, 722, 722, 722, 611, 667]),
    ('Á', "Aacute", [667, 722, 722, 722, 611, 667]), ('Â', "Acircumflex", [667, 722, 722, 722, 611, 667]),
    ('Ã', "Atilde", [667, 722, 722, 722, 611, 667]), ('Ä', "Adieresis", [667, 722, 722, 722, 611, 667]),
    ('Å', "Aring", [667, 722, 722, 722, 611, 667]), ('Æ', "AE", [1000, 1000, 889, 1000, 889, 944]), ('Ç', "Ccedilla", [722, 722, 667, 722, 667, 667]),
    ('È', "Egrave", [667, 667, 611, 667, 611, 667]), ('É', "Eacute", [667, 667, 611, 667, 611, 667]),
    ('Ê', "Ecircumflex", [667, 667, 611, 667, 611, 667]), ('Ë', "Edieresis", [667, 667, 611, 667, 611, 667]),
    ('Ì', "Igrave", [278, 278, 333, 389, 333, 389]), ('Í', "Iacute", [278, 278, 333, 389, 333, 389]),
    ('Î', "Icircumflex", [278, 278, 333, 389, 333, 389]), ('Ï', "Idieresis", [278, 278, 333, 389, 333, 389]),
    ('Ð', "Eth", [722, 722, 722, 722, 722, 722]), ('Ñ', "Ntilde", [722, 722, 722, 722, 667, 722]), ('Ò', "Ograve", [778, 778, 722, 778, 722, 722]),
    ('Ó', "Oacute", [778, 778, 722, 778, 722, 722]), ('Ô', "Ocircumflex", [778, 778, 722, 778, 722, 722]),
    ('Õ', "Otilde", [778, 778, 722, 778, 722, 722]), ('Ö', "Odieresis", [778, 778, 722, 778, 722, 722]),
    ('×', "multiply", [584, 584, 564, 570, 675, 570]), ('Ø', "Oslash", [778, 778, 722, 778, 722, 722]),
    ('Ù', "Ugrave", [722, 722, 722, 722, 722, 722]), ('Ú', "Uacute", [722, 722, 722, 722, 722, 722]),
    ('Û', "Ucircumflex", [722, 722, 722, 722, 722, 722]), ('Ü', "Udieresis", [722, 722, 722, 722, 722, 722]),
    ('Ý', "Yacute", [667, 667, 722, 722, 556, 611]), ('Þ', "Thorn", [667, 667, 556, 611, 611, 611]),
    ('ß', "germandbls", [611, 611, 500, 556, 500, 500]), ('à', "agrave", [556, 556, 444, 500, 500, 500]),
    ('á', "aacute", [556, 556, 444, 500, 500, 500]), ('â', "acircumflex", [556, 556, 444, 500, 500, 500]),
    ('ã', "atilde", [556, 556, 444, 500, 500, 500]), ('ä', "adieresis", [556, 556, 444, 500, 500, 500]),
    ('å', "aring", [556, 556, 444, 500, 500, 500]), ('æ', "ae", [889, 889, 667, 722, 667, 722]), ('ç', "ccedilla", [500, 556, 444, 444, 444, 444]),
    ('è', "egrave", [556, 556, 444, 444, 444, 444]), ('é', "eacute", [556, 556, 444, 444, 444, 444]),
    ('ê', "ecircumflex", [556, 556, 444, 444, 444, 444]), ('ë', "edieresis", [556, 556, 444, 444, 444, 444]),
    ('ì', "igrave", [278, 278, 278, 278, 278, 278]), ('í', "iacute", [278, 278, 278, 278, 278, 278]),
    ('î', "icircumflex", [278, 278, 278, 278, 278, 278]), ('ï', "idieresis", [278, 278, 278, 278, 278, 278]),
    ('ð', "eth", [556, 611, 500, 500, 500, 500]), ('ñ', "ntilde", [556, 611, 500, 556, 500, 556]), ('ò', "ograve", [556, 611, 500, 500, 500, 500]),
    ('ó', "oacute", [556, 611, 500, 500, 500, 500]), ('ô', "ocircumflex", [556, 611, 500, 500, 500, 500]),
    ('õ', "otilde", [556, 611, 500, 500, 500, 500]), ('ö', "odieresis", [556, 611, 500, 500, 500, 500]),
    ('÷', "divide", [584, 584, 564, 570, 675, 570]), ('ø', "oslash", [611, 611, 500, 500, 500, 500]), ('ù', "ugrave", [556, 611, 500, 556, 500, 556]),
    ('ú', "uacute", [556, 611, 500, 556, 500, 556]), ('û', "ucircumflex", [556, 611, 500, 556, 500, 556]),
    ('ü', "udieresis", [556, 611, 500, 556, 500, 556]), ('ý', "yacute", [500, 556, 500, 500, 444, 444]),
    ('þ', "thorn", [556, 611, 500, 556, 500, 500]), ('ÿ', "ydieresis", [500, 556, 500, 500, 444, 444]),
    ('ı', "dotlessi", [278, 278, 278, 278, 278, 278]), ('Ł', "Lslash", [556, 611, 611, 667, 556, 611]),
    ('ł', "lslash", [222, 278, 278, 278, 278, 278]), ('Œ', "OE", [1000, 1000, 889, 1000, 944, 944]), ('œ', "oe", [944, 944, 722, 722, 667, 722]),
    ('Š', "Scaron", [667, 667, 556, 556, 500, 556]), ('š', "scaron", [500, 556, 389, 389, 389, 389]),
    ('Ÿ', "Ydieresis", [667, 667, 722, 722, 556, 611]), ('Ž', "Zcaron", [611, 611, 611, 667, 556, 611]),
    ('ž', "zcaron", [500, 500, 444, 444, 389, 389]), ('ƒ', "florin", [556, 556, 500, 500, 500, 500]),
    ('ˆ', "circumflex", [333, 333, 333, 333, 333, 333]), ('ˇ', "caron", [333, 333, 333, 333, 333, 333]),
    ('˘', "breve", [333, 333, 333, 333, 333, 333]), ('˙', "dotaccent", [333, 333, 333, 333, 333, 333]), ('˚', "ring", [333, 333, 333, 333, 333, 333]),
    ('˛', "ogonek", [333, 333, 333, 333, 333, 333]), ('˜', "tilde", [333, 333, 333, 333, 333, 333]),
    ('˝', "hungarumlaut", [333, 333, 333, 333, 333, 333]), ('–', "endash", [556, 556, 500, 500, 500, 500]),
    ('—', "emdash", [1000, 1000, 1000, 1000, 889, 1000]), ('‘', "quoteleft", [222, 278, 333, 333, 333, 333]),
    ('’', "quoteright", [222, 278, 333, 333, 333, 333]), ('‚', "quotesinglbase", [222, 278, 333, 333, 333, 333]),
    ('“', "quotedblleft", [333, 500, 444, 500, 556, 500]), ('”', "quotedblright", [333, 500, 444, 500, 556, 500]),
    ('„', "quotedblbase", [333, 500, 444, 500, 556, 500]), ('†', "dagger", [556, 556, 500, 500, 500, 500]),
    ('‡', "daggerdbl", [556, 556, 500, 500, 500, 500]), ('•', "bullet", [350, 350, 350, 350, 350, 350]),
    ('…', "ellipsis", [1000, 1000, 1000, 1000, 889, 1000]), ('‰', "perthousand", [1000, 1000, 1000, 1000, 1000, 1000]),
    ('‹', "guilsinglleft", [333, 333, 333, 333, 333, 333]), ('›', "guilsinglright", [333, 333, 333, 333, 333, 333]),
    ('⁄', "fraction", [167, 167, 167, 167, 167, 167]), ('€', "Euro", [556, 556, 500, 500, 500, 500]),
    ('™', "trademark", [1000, 1000, 980, 1000, 980, 1000]), ('−', "minus", [584, 584, 564, 570, 675, 606]),
    ('ﬁ', "fi", [500, 611, 556, 556, 500, 556]), ('ﬂ', "fl", [500, 611, 556, 556, 500, 556]),
];

/// More names, each with its letter.
const NAMES: &str = "\
    Amacron Ā amacron ā Abreve Ă abreve ă Aogonek Ą aogonek ą Cacute Ć cacute ć Ccircumflex Ĉ ccircumflex ĉ Cdotaccent Ċ cdotaccent ċ Ccaron Č \
    ccaron č Dcaron Ď dcaron ď Dcroat Đ dcroat đ Emacron Ē emacron ē Ebreve Ĕ ebreve ĕ Edotaccent Ė edotaccent ė Eogonek Ę eogonek ę Ecaron Ě \
    ecaron ě Gcircumflex Ĝ gcircumflex ĝ Gbreve Ğ gbreve ğ Gdotaccent Ġ gdotaccent ġ Hcircumflex Ĥ hcircumflex ĥ Hbar Ħ hbar ħ Itilde Ĩ itilde ĩ \
    Imacron Ī imacron ī Ibreve Ĭ ibreve ĭ Iogonek Į iogonek į Idotaccent İ IJ Ĳ ij ĳ Jcircumflex Ĵ jcircumflex ĵ kgreenlandic ĸ Lacute Ĺ \
    lacute ĺ Lcaron Ľ lcaron ľ Ldot Ŀ ldot ŀ Nacute Ń nacute ń Ncaron Ň ncaron ň napostrophe ŉ Eng Ŋ eng ŋ Omacron Ō omacron ō Obreve Ŏ obreve ŏ \
    Ohungarumlaut Ő ohungarumlaut ő Racute Ŕ racute ŕ Rcaron Ř rcaron ř Sacute Ś sacute ś Scircumflex Ŝ scircumflex ŝ Scedilla Ş scedilla ş \
    Tcaron Ť tcaron ť Tbar Ŧ tbar ŧ Utilde Ũ utilde ũ Umacron Ū umacron ū Ubreve Ŭ ubreve ŭ Uring Ů uring ů Uhungarumlaut Ű uhungarumlaut ű \
    Uogonek Ų uogonek ų Wcircumflex Ŵ wcircumflex ŵ Ycircumflex Ŷ ycircumflex ŷ Zacute Ź zacute ź Zdotaccent Ż zdotaccent ż longs ſ tonos ΄ \
    dieresistonos ΅ Alphatonos Ά anoteleia · Epsilontonos Έ Etatonos Ή Iotatonos Ί Omicrontonos Ό Upsilontonos Ύ Omegatonos Ώ \
    iotadieresistonos ΐ Alpha Α Beta Β Gamma Γ Epsilon Ε Zeta Ζ Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν Xi Ξ Omicron Ο Pi Π Rho Ρ \
    Sigma Σ Tau Τ Upsilon Υ Phi Φ Chi Χ Psi Ψ Iotadieresis Ϊ Upsilondieresis Ϋ alphatonos ά epsilontonos έ etatonos ή iotatonos ί \
    upsilondieresistonos ΰ alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ nu ν xi ξ omicron ο pi π rho ρ \
    sigma1 ς sigma σ tau τ upsilon υ phi φ chi χ psi ψ omega ω iotadieresis ϊ upsilondieresis ϋ omicrontonos ό upsilontonos ύ omegatonos ώ";

/// The letters from 128 on in the encoding of Windows, and in that of old Macs.
const WINDOWS: &str = "€\u{FFFD}‚ƒ„…†‡ˆ‰Š‹Œ\u{FFFD}Ž\u{FFFD}\u{FFFD}‘’“”•–—˜™š›œ\u{FFFD}žŸ\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const MAC: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// The letter a glyph of this name draws.
pub(crate) fn named(name: &[u8]) -> Option<char> {
    let name = std::str::from_utf8(name).ok()?;
    if let Some((c, ..)) = LETTERS.iter().find(|(_, n, _)| *n == name) {
        return Some(*c);
    }
    let mut more = NAMES.split_ascii_whitespace();
    while let (Some(n), Some(c)) = (more.next(), more.next()) {
        if n == name {
            return c.chars().next();
        }
    }
    if let Some(n) = name.strip_prefix("afii").and_then(|n| n.parse().ok()) {
        // Cyrillic, in the order of its alphabet but for one letter.
        let code: u32 = match n {
            10017..=10022 => 0x0410 + n - 10017,
            10023 => 0x0401,
            10024..=10049 => 0x0416 + n - 10024,
            10065..=10070 => 0x0430 + n - 10065,
            10071 => 0x0451,
            10072..=10097 => 0x0436 + n - 10072,
            _ => return None,
        };
        return char::from_u32(code);
    }
    let digits = name
        .strip_prefix("uni")
        .or_else(|| name.strip_prefix('u'))?;
    let fine = (4..=6).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_hexdigit());
    fine.then(|| {
        u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32)
    })?
}

/// The letters of an encoding, by their codes; without a name only those that are the same in all.
pub(crate) fn encoding(name: Option<&[u8]>) -> [Option<char>; 256] {
    let high = match name {
        Some(b"WinAnsiEncoding") => WINDOWS,
        Some(b"MacRomanEncoding") => MAC,
        _ => "",
    };
    let mut all = [None; 256];
    for (code, to) in (0..=255_u8).zip(&mut all) {
        let same = high.is_empty() && matches!(code, b'\'' | b'`');
        if (b' '..=b'~').contains(&code) && !same {
            *to = Some(char::from(code));
        }
    }
    let high = high.chars().map(|c| (c != '\u{FFFD}').then_some(c));
    all.iter_mut()
        .skip(128)
        .zip(high)
        .for_each(|(to, c)| *to = c);
    all
}

/// Which of the typefaces every program has goes by this name, or is most like it: its place in [`LETTERS`], or none for
/// one whose letters are all equally wide. The other tells whether it is really one of them.
pub(crate) fn standard(name: &str) -> (Option<usize>, bool) {
    let small = name.to_ascii_lowercase();
    let bold = small.contains("bold") || small.contains("black");
    let slanted = small.contains("italic") || small.contains("oblique");
    let face = if small.contains("courier") || small.contains("mono") {
        None
    } else if ["times", "serif", "georgia", "garamond", "minion"]
        .iter()
        .any(|n| small.contains(n) && !small.contains("sans"))
    {
        Some(2 + usize::from(bold) + 2 * usize::from(slanted))
    } else {
        Some(usize::from(bold))
    };
    let own = [
        "Helvetica",
        "Helvetica-Bold",
        "Helvetica-Oblique",
        "Helvetica-BoldOblique",
        "Times-Roman",
        "Times-Bold",
        "Times-Italic",
        "Times-BoldItalic",
        "Courier",
        "Courier-Bold",
        "Courier-Oblique",
        "Courier-BoldOblique",
    ];
    (face, own.contains(&name))
}

/// How wide a letter is in one of [`standard`].
pub(crate) fn width(face: Option<usize>, letter: char) -> Option<f64> {
    let at = LETTERS.binary_search_by_key(&letter, |(c, ..)| *c).ok()?;
    let (_, _, widths) = LETTERS.get(at)?;
    face.map_or(Some(600.0), |n| widths.get(n).map(|w| f64::from(*w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_have_their_names_and_widths() {
        assert!(LETTERS.is_sorted_by_key(|(c, ..)| *c));
        for (name, is) in [
            ("adieresis", Some('ä')),
            ("Lslash", Some('Ł')),
            ("ccaron", Some('č')),
            ("omegatonos", Some('ώ')),
            ("afii10049", Some('Я')),
            ("afii10097", Some('я')),
            ("uni20AC", Some('€')),
            ("u1F600", Some('😀')),
            ("uniD800", None),
            ("g12", None),
        ] {
            assert_eq!(named(name.as_bytes()), is, "{name}");
        }
        let windows = encoding(Some(b"WinAnsiEncoding"));
        assert_eq!(
            (windows[0x80], windows[0xFF], windows[0x81]),
            (Some('€'), Some('ÿ'), None)
        );
        assert_eq!(encoding(Some(b"MacRomanEncoding"))[0xFF], Some('ˇ'));
        assert_eq!(
            (encoding(None)[0x27], encoding(None)[0x41]),
            (None, Some('A'))
        );
        assert_eq!(standard("Times-BoldItalic"), (Some(5), true));
        assert_eq!(standard("ArialMT"), (Some(0), false));
        assert_eq!(width(standard("Helvetica").0, 'W'), Some(944.0));
        assert_eq!(width(standard("CourierNew").0, 'i'), Some(600.0));
        assert_eq!(width(Some(0), '中'), None);
    }
}

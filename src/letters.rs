//! The encodings every reader has to know, for typefaces a file only names.

use hayro_interpret::hayro_cmap::{CMapName, load_embedded};

/// A code an encoding has no letter for takes as many bytes as any other. What draws a page would go on after the first
/// of them, and take all letters that follow for others: those of `⊗壹佰圆整` on an invoice, say. So each is told that
/// all others are letter 0, which is none.
macro_rules! encodings {
    ($($name:literal $of:literal $codes:ident,)*) => {
        &[$(
            (concat!($name, "H"), encodings!(@ $name, "H", $of, "0", $codes)),
            (concat!($name, "V"), encodings!(@ $name, "V", $of, "1", $codes)),
        )*]
    };
    (@ $name:literal, $way:literal, $of:literal, $mode:literal, $codes:ident) => {
        concat!(
            "/Registry (Adobe) def /Ordering (", $of, ") def /Supplement 0 def /WMode ", $mode, " def ",
            "/own.", $name, $way, " usecmap ", encodings!($codes),
        )
    };
    (UCS2) => { "1 beginnotdefrange <0000> <FFFF> 0 endnotdefrange" };
    (UTF16) => { "2 beginnotdefrange <0000> <D7FF> 0 <E000> <FFFF> 0 endnotdefrange" };
    (EUC) => { "1 beginnotdefrange <8140> <FEFE> 0 endnotdefrange" };
}

/// By name, what goes before the encoding of that name.
const ENCODINGS: &[(&str, &str)] = encodings![
    "UniGB-UCS2-" "GB1" UCS2,
    "UniGB-UTF16-" "GB1" UTF16,
    "UniCNS-UCS2-" "CNS1" UCS2,
    "UniCNS-UTF16-" "CNS1" UTF16,
    "UniJIS-UCS2-" "Japan1" UCS2,
    "UniJIS-UTF16-" "Japan1" UTF16,
    "UniKS-UCS2-" "Korea1" UCS2,
    "UniKS-UTF16-" "Korea1" UTF16,
    "UniJIS-UCS2-HW-" "Japan1" UCS2,
    "GB-EUC-" "GB1" EUC,
    "GBK-EUC-" "GB1" EUC,
    "GBKp-EUC-" "GB1" EUC,
    "GBpc-EUC-" "GB1" EUC,
    "B5pc-" "CNS1" EUC,
    "ETen-B5-" "CNS1" EUC,
    "ETenms-B5-" "CNS1" EUC,
    "HKscs-B5-" "CNS1" EUC,
    "KSC-EUC-" "Korea1" EUC,
    "KSCms-UHC-" "Korea1" EUC,
    "KSCms-UHC-HW-" "Korea1" EUC,
];

/// An encoding by its name.
pub(crate) fn encoding(name: CMapName<'_>) -> Option<&'static [u8]> {
    let asked = name.to_bytes();
    if let Some(own) = asked.strip_prefix(b"own.") {
        return load_embedded(CMapName::from_bytes(own));
    }
    let found = ENCODINGS.iter().find(|(n, _)| n.as_bytes() == asked);
    found.map_or_else(|| load_embedded(name), |(_, text)| Some(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use hayro_interpret::hayro_cmap::CMap;

    #[test]
    fn a_code_without_a_letter_takes_its_bytes() {
        for (name, _) in ENCODINGS {
            let name = CMapName::from_bytes(name.as_bytes());
            let own = CMap::parse(load_embedded(name).unwrap(), load_embedded).unwrap();
            let ours = CMap::parse(encoding(name).unwrap(), encoding).unwrap();
            // Before the space there are no letters, and the encodings say so themselves.
            for code in 0x20..=0xFFFF {
                let (own, ours) = (own.lookup_cid_code(code, 2), ours.lookup_cid_code(code, 2));
                assert!(
                    ours == own || (own, ours) == (None, Some(0)),
                    "{name:?} {code}"
                );
            }
            assert_eq!(own.lookup_cid_code(0x41, 1), ours.lookup_cid_code(0x41, 1));
            let family = |c: &CMap| c.metadata().character_collection.clone().map(|c| c.family);
            assert_eq!(family(&own), family(&ours), "{name:?}");
            let mode = |c: &CMap| c.metadata().writing_mode;
            assert!(
                mode(&own) == mode(&ours) || mode(&own).is_none(),
                "{name:?}"
            );
        }
    }
}

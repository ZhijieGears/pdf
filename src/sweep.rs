//! Goes through all there is in an object of a file, to change it or to take things out.

use std::collections::HashSet;

use crate::object::{Dict, Object};

/// Something on the way.
pub(crate) enum Swept<'s, 'p> {
    /// A text; it is no number for programs.
    Text(&'s mut Object<'p>),
    /// A dictionary, before what is in it.
    Dict(&'s mut Dict<'p>),
}

/// Keys of texts that are only numbers for programs.
pub(crate) const DUMB: [&str; 8] = ["ID", "O", "U", "OE", "UE", "CheckSum", "DA", "ByteRange"];

/// Goes through an object, and takes out of it what leads to others that are no more. Whether anything of it stays.
pub(crate) fn sweep<'p>(
    object: &mut Object<'p>,
    removed: &HashSet<u32>,
    each: &mut impl FnMut(Swept<'_, 'p>),
) -> bool {
    match object {
        Object::Ref(n) => return !removed.contains(n),
        Object::Text(_) => each(Swept::Text(object)),
        Object::List(all) => all.retain_mut(|o| sweep(o, removed, each)),
        Object::Dict(dict) | Object::Stream(dict, _) => {
            let of = dict.get("Obj").and_then(Object::reference);
            if dict.is("Type", "OBJR") && of.is_some_and(|n| removed.contains(&n)) {
                return false;
            }
            each(Swept::Dict(dict));
            let is_signature = dict.get("ByteRange").is_some();
            dict.0.retain_mut(|(name, o)| {
                let is_dumb = DUMB.iter().any(|n| n.as_bytes() == &**name)
                    || (is_signature && **name == *b"Contents");
                match o {
                    Object::Text(_) if is_dumb => true,
                    // Pairs of a name and what it leads to.
                    Object::List(all) if matches!(&**name, b"Names" | b"Nums") => {
                        let mut pairs = std::mem::take(all).into_iter();
                        while let (Some(mut key), Some(mut value)) = (pairs.next(), pairs.next()) {
                            if sweep(&mut value, removed, each) {
                                sweep(&mut key, removed, each);
                                all.extend([key, value]);
                            }
                        }
                        true
                    }
                    Object::List(all) if is_dumb => !all.is_empty(),
                    _ => sweep(o, removed, each),
                }
            });
        }
        _ => {}
    }
    true
}

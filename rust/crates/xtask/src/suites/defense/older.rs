//! A case's server on another commit's mod: `KITE_REF=<commit or release>` asks the same of the old code, for before-and-after
//! numbers and to see what a case finds wrong there.
use super::*;

/// The options of a server on `port`, with the mod of `KITE_REF` when one is asked for.
pub(super) fn options(port: u16) -> R<StartOptions> {
    let mut o = StartOptions::port(port);
    if let Some(reference) = crate::case::selector("KITE_REF") {
        let cache = crate::server::private_dir(&[".local", "old-mod"])?;
        o.mod_dir = Some(crate::suites::migration::old_mod_dir(
            &crate::server::root(),
            &cache,
            &reference,
        )?);
    }
    Ok(o)
}

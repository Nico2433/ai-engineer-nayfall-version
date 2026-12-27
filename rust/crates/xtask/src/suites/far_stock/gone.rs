//! A chest of the force's that goes between the view of it and the order that asks: the order is answered all the same.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check};

pub(super) async fn cases(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{FIELD}storage.gone=fed(10.5,0.5,'firearm-magazine',200) rcon.print(1)"
        ))
        .await?;
    // (The view of the base is made, with the chest in it.)
    server
        .lua("__ai-engineer-nayfall__ mod('base_supply').ready(storage.engineers[0]) rcon.print(1)")
        .await?;
    wait_ticks(server, 300).await?;
    // (Destroyed and asked in one tick: the view still has it.)
    let said = server
        .lua(
            "__ai-engineer-nayfall__ mod('base_supply').ready(storage.engineers[0]) storage.gone.destroy() storage.gone=nil \
             local ok,r=pcall(mod('tools').run,0,'defense',{action='arm'}) rcon.print(tostring(ok)..' '..(type(r)=='table' and (r.message or helpers.table_to_json(r)) or tostring(r)))",
        )
        .await?;
    println!("gone: {said}");
    check!(
        "far-stock/gone",
        !said.contains("LuaEntity") && !said.contains("attempt to"),
        "a chest gone since the look raises nothing ({said})"
    );
    Ok(())
}

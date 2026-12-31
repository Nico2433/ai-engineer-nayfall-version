//! The cases that stand on another world than Nauvis: Gleba's nests, Fulgora's storms, Lignumis.
use super::*;

pub(super) async fn run(session: &Session) -> R<()> {
    if wanted("gleba") {
        session
            .server(planets::options("gleba", ports::DEFENSE_GLEBA)?, gleba_nest)
            .await?;
    }
    if wanted("storm") {
        session
            .server(planets::options("fulgora", ports::DEFENSE_LOADOUT)?, storm)
            .await?;
    }
    if wanted("stormunder") {
        session
            .server(
                planets::options("fulgora", ports::DEFENSE_LOADOUT)?,
                storm_under,
            )
            .await?;
    }
    if wanted("stormwork") {
        session
            .server(
                planets::options("fulgora", ports::DEFENSE_LOADOUT)?,
                storm_work,
            )
            .await?;
    }
    if wanted("lignumis") {
        session
            .server(
                planets::options("lignumis", ports::DEFENSE_LIGNUMIS)?,
                lignumis,
            )
            .await?;
    }
    Ok(())
}

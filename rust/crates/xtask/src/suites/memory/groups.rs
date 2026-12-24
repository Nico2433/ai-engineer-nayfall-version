//! `memory chest` at a point several chests are round gives every one of them the role; a place saved with a radius takes in the
//! chests that far. Cleaned up after: the rest of the suite doesn't know of them.
use super::{Game, Server, json_of, lua, memory};
use crate::{R, check, check_eq};
use serde_json::json;

const CASE: &str = "memory/group";

pub(super) async fn group_and_area(server: &Server, app: &Game) -> R<()> {
    // Three chests within 4 tiles of (-20, -19), a fourth 8 tiles off it.
    lua(server, "storage.group = {} for _, p in ipairs({{-20.5, -20.5}, {-18.5, -20.5}, {-20.5, -17.5}, {-19.5, -10.5}}) do table.insert(storage.group, s.create_entity{name = 'wooden-chest', position = p, force = rec.entity.force}) end rcon.print('ok')").await?;
    let out = memory(
        app,
        json!({"action": "chest", "x": -20, "y": -19, "role": "ammo", "name": "depot"}),
    )
    .await?;
    check!(
        CASE,
        out["chests"] == 3 && out["named"].is_string(),
        "all three round the point, the name the nearest one's: {out}"
    );
    check_eq!(
        CASE,
        json_of(
            server,
            "{M.role_of(rec, storage.group[1]) or '-', M.role_of(rec, storage.group[2]) or '-', M.role_of(rec, storage.group[3]) or '-', M.role_of(rec, storage.group[4]) or '-'}"
        )
        .await?,
        json!(["ammo", "ammo", "ammo", "-"]),
        "each of them has the role, the far one none"
    );
    let mut yards = Vec::new();
    for (name, radius) in [("nook", None), ("yard", Some(10))] {
        let mut args = json!({"action": "place", "name": name, "x": -20, "y": -19});
        if let Some(r) = radius {
            args["radius"] = json!(r);
        }
        memory(app, args).await?;
        let found = json_of(server, &format!(
            "{{(function() for _, p in ipairs(rec.memory.places) do if p.name == '{name}' then return #M.place_chests(rec, p) end end return 0 end)()}}"
        ))
        .await?;
        yards.push(found);
    }
    check_eq!(
        CASE,
        yards,
        vec![json!([3]), json!([4])],
        "a place finds the chests inside its radius (4 when none is given)"
    );
    for name in ["ammo", "nook", "yard"] {
        while app
            .tool("memory", json!({"action": "forget", "name": name}))
            .await?
            .ok
        {}
    }
    lua(
        server,
        "for _, c in ipairs(storage.group) do c.destroy() end storage.group = nil rcon.print('ok')",
    )
    .await?;
    Ok(())
}

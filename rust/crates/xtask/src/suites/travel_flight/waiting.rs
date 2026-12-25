//! #14, on the ground under a ship that isn't heading where it wants to go: what its job is called while it waits in the hub.
use super::*;

pub(super) async fn name(server: &Server) -> R<()> {
    // Waiting in the hub, the job is called that, not the rocket ride that brought it there.
    silo_ready(server).await?;
    ok_call(server, 14, "travel", json!({"to": "vulcanus"})).await?;
    let name = server
        .until("#14 to wait in the hub", 300.0, async || {
            let v = m(server, "local j = storage.engineers[14].job rcon.print(helpers.table_to_json({name = j and j.describe or '', stage = j and j.stage or ''}))").await?;
            Ok((v["stage"] == json!("wait_ship")).then_some(v["name"].clone()))
        })
        .await?;
    check_eq!(
        T,
        name,
        json!("aboard Flyer, waiting to reach vulcanus"),
        "the waiting job's name"
    );
    ok_call(server, 14, "stop", json!({})).await?;
    Ok(())
}

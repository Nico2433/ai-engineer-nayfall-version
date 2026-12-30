//! A hung block's parts built again: each is the goal's from the tick it stands.
use super::{lua, until};
use crate::R;
use crate::server::Server;

/// A done block of two chests far apart, both lost. Its goal is hung, so it has no plan of its own.
const BLOCK: &str = "clean_scene() J.stop(rec) storage.goals, rec.auto, storage.parts, storage.blocks = {}, nil, nil, {next = 999, list = {}} \
  local goal = {id = 'g91', item = 'iron-plate', status = 'COMPLETE', surface = s.name, force = f.name, origin = 'PLAYER', hung = {}, trace = {}, \
    made = 0, units = {}, samples = {}, tasks = {}} \
  storage.goals = {[rec.id] = {next = 92, replan_at = 1e12, list = {goal}}} \
  local b = {id = 998, engineer = rec.id, goal = 'iron plate', goal_id = 'g91', phase = 'done', takes = {}, watch = false, force = f.name, \
    bus = {surface = s.index, lines = {}}, todo = {}} \
  storage.blocks.list[998] = b e.insert{name = 'wooden-chest', count = 3} e.teleport({0, 6}) \
  for _, x in ipairs({5.5, 30.5}) do local chest = put('wooden-chest', x - 0.5, 0) mod('parts').bind(rec.id, goal, chest) \
    b.todo[#b.todo + 1] = {name = 'wooden-chest', position = chest.position, dir = 0} chest.die() end rcon.print(1) ";

/// The player takes the first part back while the engineer walks to the second: it stays taken.
pub(super) async fn block_taken(server: &Server) -> R<String> {
    lua(server, BLOCK).await?;
    // (The block's own look, which would bind it within a second, is held back until it has been taken.)
    until(
        server,
        "the mend's job",
        3600,
        "local goal = storage.goals[rec.id].list[1] if rec.job and rec.job.block == 998 then goal.lost, goal.check_at = nil, 1e12 rcon.print('on') else rcon.print('') end",
    )
    .await?;
    until(
        server,
        "the first chest",
        3600,
        "local x = s.find_entity('wooden-chest', {5.5, 0.5}) if x then mod('parts').taken(x.unit_number, nil, x) x.destroy() \
         storage.goals[rec.id].list[1].lost = true rcon.print('taken') else rcon.print('') end",
    )
    .await?;
    until(
        server,
        "the second chest",
        3600,
        "if s.find_entity('wooden-chest', {30.5, 0.5}) and not rec.job then storage.ended = storage.ended or game.tick end \
         if storage.ended and game.tick - storage.ended > 900 then storage.ended = nil rcon.print('done') else rcon.print('') end",
    )
    .await?;
    lua(
        server,
        "local n = s.count_entities_filtered{name = 'wooden-chest', position = {5.5, 0.5}, radius = 0.4} storage.goals, storage.blocks = {}, nil \
         rcon.print(n == 0 and 'stays taken' or 'built again')",
    )
    .await
}

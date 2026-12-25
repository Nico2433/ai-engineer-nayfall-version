//! Nobody gets past the one question (`base_supply.may_take`): what is another engineer's - built by it, or marked for it by a player, its
//! kit's row included - and the engineer's own kit are left alone by orders and by its own work, with the setting on and off.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

const NOTHING: &str = "B.available(rec,'iron-plate','normal')==0 and #B.surplus(rec,8)==0 and S.find(rec,'iron-plate','normal',8)==nil";
const CRAFT: &str = "tool('craft',{recipe='iron-chest',count=1})";
const KEEP: &str = "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-chest',2}},'keep-busy') if a then J.start(rec,a.kind,a.args,{name='x'}) end";

fn scenes() -> Vec<Scene> {
    let scene = |name, on, setup, act, want| Scene {
        name,
        on,
        setup,
        act,
        meanwhile: "",
        want,
    };
    vec![
        scene(
            "a furnace Zed built",
            true,
            "own(Z,made(12,0,'iron-plate',60))",
            CRAFT,
            &[
                "B.withdraw(rec,{entity=thing(12,0),unit=thing(12,0).unit_number,kind='machine'},'iron-plate','normal',10)==nil",
                "at(12,0)==60",
                NOTHING,
            ],
        ),
        scene(
            "a fed chest Zed built",
            true,
            "own(Z,fed(12.5,8.5,'iron-plate',60))",
            CRAFT,
            &["at(12.5,8.5)==60", NOTHING],
        ),
        scene(
            "a fed chest that is Zed's kit",
            true,
            "M.designate(Z,fed(12.5,8.5,'iron-plate',300),'kit')",
            CRAFT,
            &[
                "at(12.5,8.5)==300",
                NOTHING,
                "B.may_take(rec,thing(12.5,8.5))==nil",
            ],
        ),
        scene(
            "a fed chest beside Zed's kit",
            true,
            "fed(12.5,8.5,'iron-plate',300) M.designate(Z,put('steel-chest',13.5,8.5),'kit')",
            CRAFT,
            &[
                "at(12.5,8.5)==300",
                NOTHING,
                "B.may_take(rec,thing(12.5,8.5))==nil",
            ],
        ),
        scene(
            "Zed's storage inside a place it remembers",
            false,
            "M.designate(Z,chest(14.5,8.5,'iron-plate',100),'storage') M.set_place(rec,'yard',{x=14,y=8},s.name,nil,12)",
            CRAFT,
            &["at(14.5,8.5)==100", "B.may_take(rec,thing(14.5,8.5))==nil"],
        ),
        scene(
            "its own fed kit chest, by itself",
            true,
            "M.designate(rec,fed(12.5,8.5,'iron-plate',300),'kit')",
            KEEP,
            &[
                "at(12.5,8.5)==300",
                "B.available(rec,'iron-plate','normal')==0",
            ],
        ),
        scene(
            "the row of its kit chest, by itself",
            false,
            "M.designate(rec,chest(12.5,8.5,'copper-plate',100),'kit') chest(13.5,8.5,'iron-plate',100)",
            "pcall(J.start,rec,'collect',{item='iron-plate',count=20},{name='x'})",
            &[
                "at(13.5,8.5)==100",
                "B.may_take(rec,thing(13.5,8.5),'gear')==true",
            ],
        ),
        // (What stays: a chest it was given is its own whoever built it, and one of the kit's row with a role of its own is no kit.)
        scene(
            "a chest Zed built, given to it",
            false,
            "M.designate(rec,own(Z,chest(12.5,8.5,'iron-plate',100)),'build')",
            CRAFT,
            &[
                "at(12.5,8.5)<100",
                "e.get_item_count('iron-chest')==1",
                "S.find(rec,'iron-plate','normal',8).unit==thing(12.5,8.5).unit_number",
            ],
        ),
        scene(
            "its build chest beside its kit chest, by itself",
            false,
            "M.designate(rec,put('steel-chest',12.5,8.5),'kit') M.designate(rec,chest(13.5,8.5,'iron-plate',100),'build')",
            "pcall(J.start,rec,'collect',{item='iron-plate',count=20},{name='x'})",
            &["at(13.5,8.5)==80"],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/gate", &scenes()).await
}

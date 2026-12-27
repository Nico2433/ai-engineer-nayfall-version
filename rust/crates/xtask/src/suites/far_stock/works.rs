//! With "Take from the force's production" on nobody is asked about the base's works: a chest an arm or a loader empties gives half of what
//! it holds, never its last stack, and none of the ammo or fuel an arm brings from it to a turret or a boiler. A chest nothing fills
//! and nothing empties is somebody's storage. With the setting off all of them are left alone.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

const CRAFT: &str = "tool('craft',{recipe='iron-chest',count=5})";
const MANY: &str = "tool('craft',{recipe='iron-chest',count=40})";

// (An arm that takes from the chest at 20.5,8.5: a burner one with nothing to burn, so what lies there stays what it was. The loader moves
// what fits on itself.)
macro_rules! arm {
    ($n:literal) => {
        concat!(
            "chest(20.5,8.5,'iron-plate',",
            $n,
            ") put('burner-inserter',21.5,8.5,defines.direction.west) put('transport-belt',22.5,8.5)"
        )
    };
}
const LOADER: &str = "chest(20.5,8.5,'iron-plate',400) assert(s.create_entity{name='loader-1x1',position={21.5,8.5},direction=defines.direction.east,type='output',force=f})";
const TURRET: &str = "chest(20.5,8.5,'firearm-magazine',150) put('burner-inserter',21.5,8.5,defines.direction.west) put('gun-turret',23,8) own(rec,put('wooden-chest',5.5,10.5))";
const BOILER: &str = "chest(20.5,8.5,'coal',150) put('burner-inserter',21.5,8.5,defines.direction.west) put('boiler',23.5,8) own(rec,put('wooden-chest',5.5,10.5))";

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
            "a chest an arm empties",
            true,
            arm!(400),
            CRAFT,
            &[
                "at(20.5,8.5)<400 and at(20.5,8.5)>=200",
                "e.get_item_count('iron-chest')==5",
            ],
        ),
        scene(
            "a chest a loader empties",
            true,
            LOADER,
            CRAFT,
            &[
                "at(20.5,8.5)<390 and at(20.5,8.5)>=190",
                "e.get_item_count('iron-chest')==5",
            ],
        ),
        scene(
            "more than its half",
            true,
            arm!(400),
            MANY,
            &[
                "at(20.5,8.5)==200",
                "said:find('200 iron-plate in the chest at (20.5,8.5): the rest stays for what draws on it',1,true)~=nil",
                "said:find('ping it',1,true)==nil",
            ],
        ),
        scene(
            "its last stack",
            true,
            arm!(130),
            MANY,
            &["at(20.5,8.5)==100"],
        ),
        // (What the first took counts: no half of the half.)
        Scene {
            name: "a second order right after",
            on: true,
            setup: arm!(400),
            act: MANY,
            meanwhile: "if rec.job==nil and e.crafting_queue_size==0 and not T.two then T.two=true e.remove_item{name='iron-chest',count=100} tool('craft',{recipe='iron-chest',count=40}) end",
            want: &["T.two", "at(20.5,8.5)==200"],
        },
        scene(
            "a turret's chest",
            true,
            TURRET,
            "tool('insert',{item='firearm-magazine',count=10,x=5.5,y=10.5})",
            &[
                "at(20.5,8.5,'firearm-magazine')==150",
                "S.find(rec,'firearm-magazine','normal',10)==nil",
            ],
        ),
        scene(
            "a boiler's chest",
            true,
            BOILER,
            "tool('insert',{item='coal',count=10,x=5.5,y=10.5})",
            &[
                "at(20.5,8.5,'coal')==150",
                "S.find(rec,'coal','normal',10)==nil",
                "said:find('it feeds a turret or a burner with it',1,true)~=nil",
            ],
        ),
        scene(
            "somebody's storage",
            true,
            "chest(20.5,8.5,'iron-plate',400)",
            CRAFT,
            &[
                "at(20.5,8.5)==400",
                "said:find('somebody\\'s storage: nothing fills or empties it: ping it if I may',1,true)~=nil",
            ],
        ),
        scene(
            "a chest an arm empties, with the setting off",
            false,
            arm!(400),
            CRAFT,
            &[
                "at(20.5,8.5)==400",
                "said:find('not mine to take: ping it, or turn on',1,true)~=nil",
            ],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/works", &scenes()).await
}

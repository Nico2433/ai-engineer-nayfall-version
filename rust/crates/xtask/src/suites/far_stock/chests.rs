//! Which chests are a source with "Take from the force's production" on (owner, 2026-12-30): a logistic chest that gives is judged like
//! a plain one, one that asks never, and a chest nothing fills or empties is taken from last, and named.
use super::scenes::{Scene, run};
use crate::server::Server;
use crate::{R, check};

/// Plates at (20.5,10.5) in a chest of `KIND` between two loaders, and a chest of the engineer's own at (5.5,10.5).
macro_rules! bus {
    ($kind:literal, $n:literal) => {
        concat!(
            "put('transport-belt',18.5,10.5,defines.direction.east) local c=chest(20.5,10.5,'iron-plate',",
            $n,
            ",'",
            $kind,
            "') s.create_entity{name='loader-1x1',position={19.5,10.5},direction=defines.direction.east,type='input',force=f} ",
            "s.create_entity{name='loader-1x1',position={21.5,10.5},direction=defines.direction.east,type='output',force=f} ",
            "own(rec,put('wooden-chest',5.5,10.5)) "
        )
    };
}
/// The output loader has taken a plate for each place on its length by now: the chest is topped up, and nothing more moves.
macro_rules! top {
    () => {
        "do local c=thing(20.5,10.5) c.insert{name='iron-plate',count=200-c.get_item_count('iron-plate')} end "
    };
}
/// A chest at (12.5,10.5) that nothing fills or empties, and the engineer's own.
const LOOSE: &str = "chest(12.5,10.5,'iron-plate',200) own(rec,put('wooden-chest',5.5,10.5)) ";
/// The same beside an inserter-filled chest of 30 plates, which gives 25.
const BOTH: &str = "chest(12.5,10.5,'iron-plate',200) fed(30.5,10.5,'iron-plate',30) own(rec,put('wooden-chest',5.5,10.5)) ";

macro_rules! insert {
    ($n:literal) => {
        concat!(
            "tool('insert',{item='iron-plate',count=",
            $n,
            ",x=5.5,y=10.5})"
        )
    };
}

/// A chest at (20.5,8.5) whose arm feeds an assembler that makes gears of its plates.
macro_rules! feeding {
    ($n:literal) => {
        concat!(
            "local c=chest(20.5,8.5,'iron-plate',",
            $n,
            ") put('inserter',21.5,8.5,defines.direction.west) put('assembling-machine-1',23.5,8.5).set_recipe('iron-gear-wheel') "
        )
    };
}
/// The plates a goal's build takes, by supply's row and by the getting's own turn at the base.
const BY_ROW: &str = "local st={} S.take_steps(rec,'iron-plate',400,st,{row='build',part=true}) pcall(J.start,rec,'steps',{steps=st}) ";
const BY_BASE: &str = "T.looking=true ";
const FROM_BASE: &str = "if T.looking and rec.job==nil then local a=mod('autopilot').from_base(rec,{{'iron-plate',400}},{}) if a then T.looking=false J.start(rec,a.kind,a.args) end end";

/// What a chest keeps for the machine its own arm feeds: half, a stack at least, whoever asks and whatever row it asks by.
fn kept() -> Vec<Scene> {
    let scene = |name, setup, act, meanwhile, want| Scene {
        name,
        on: true,
        setup,
        act,
        meanwhile,
        want,
    };
    vec![
        scene(
            "1000 plates feeding an assembler, by row build",
            feeding!("1000"),
            BY_ROW,
            "",
            &["at(20.5,8.5)==600"],
        ),
        scene(
            "the same, by the getting's turn at the base",
            feeding!("1000"),
            BY_BASE,
            FROM_BASE,
            &["at(20.5,8.5)==600"],
        ),
        scene(
            "less than two stacks, by row build",
            feeding!("150"),
            BY_ROW,
            "",
            &["at(20.5,8.5)==100"],
        ),
        scene(
            "less than two stacks, by the getting's turn at the base",
            feeding!("150"),
            BY_BASE,
            FROM_BASE,
            &["at(20.5,8.5)==100"],
        ),
        scene(
            "a requester chest it built itself is no source of its works",
            "local c=own(rec,chest(6.5,0.5,'iron-plate',500,'requester-chest')) ",
            "T.had=S.have(rec,'build')('iron-plate',100) local st={} S.take_steps(rec,'iron-plate',100,st,{row='build',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &[
                "T.had==0 or T.had",
                "at(6.5,0.5)==500",
                "#B.chests_holding(rec,'iron-plate')==0",
            ],
        ),
        scene(
            "nor of its arming",
            "local c=own(rec,chest(6.5,0.5,'iron-plate',500,'requester-chest')) ",
            "T.had=S.have(rec,'gear')('iron-plate',100) local st={} S.take_steps(rec,'iron-plate',100,st,{row='gear',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &[
                "T.had==0 or T.had",
                "at(6.5,0.5)==500",
                "#B.chests_holding(rec,'iron-plate')==0",
            ],
        ),
        scene(
            "nor of an order",
            "local c=own(rec,chest(6.5,0.5,'iron-plate',500,'requester-chest')) ",
            "T.had=S.have(rec,'order')('iron-plate',100) local st={} S.take_steps(rec,'iron-plate',100,st,{row='order',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &[
                "T.had==0 or T.had",
                "at(6.5,0.5)==500",
                "#B.chests_holding(rec,'iron-plate')==0",
            ],
        ),
        scene(
            "one it built and was pointed at is given",
            "local c=own(rec,chest(6.5,0.5,'iron-plate',500,'requester-chest')) ping(6.5,0.5) ",
            "local st={} S.take_steps(rec,'iron-plate',100,st,{row='order',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &["at(6.5,0.5)==400"],
        ),
        scene(
            "a mall chest an arm fills and nothing draws from gives all of it",
            "local c=own(rec,fed(20.5,8.5,'iron-plate',400)) ",
            "local st={} S.take_steps(rec,'iron-plate',400,st,{row='build',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &["at(20.5,8.5)==0", "e.get_item_count('iron-plate')==400"],
        ),
        scene(
            "a chest of its own: what is counted is what is taken, and half of what would lie there stays",
            concat!(feeding!("1000"), "own(rec,c) "),
            "T.had=S.have(rec,'build')('iron-plate',1000) local st={} S.take_steps(rec,'iron-plate',1000,st,{row='build',part=true}) pcall(J.start,rec,'steps',{steps=st}) ",
            "",
            &[
                "T.had==500 or T.had",
                "at(20.5,8.5)==500",
                "S.have(rec,'build')('iron-plate',1000)==0",
            ],
        ),
    ]
}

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
            "a provider between loaders: taken, half left",
            true,
            bus!("passive-provider-chest", "200"),
            concat!(top!(), insert!("150")),
            &[
                "at(5.5,10.5)==100",
                "at(20.5,10.5)==100",
                "#mod('feeders').loaders(thing(20.5,10.5))==2",
            ],
        ),
        scene(
            "an active provider",
            true,
            bus!("active-provider-chest", "200"),
            concat!(top!(), insert!("20")),
            &["at(5.5,10.5)==20", "at(20.5,10.5)==150"],
        ),
        scene(
            "a storage chest",
            true,
            bus!("storage-chest", "200"),
            concat!(top!(), insert!("20")),
            &["at(5.5,10.5)==20", "at(20.5,10.5)==150"],
        ),
        scene(
            "a buffer that asks for nothing",
            true,
            bus!("buffer-chest", "200"),
            concat!(top!(), insert!("20")),
            &["at(5.5,10.5)==20"],
        ),
        scene(
            "a requester: never",
            true,
            bus!("requester-chest", "200"),
            concat!(top!(), insert!("20")),
            &[
                "at(20.5,10.5)==200",
                "said:find('requester')~=nil",
                "said:find('somebody')==nil",
            ],
        ),
        scene(
            "a buffer with a request: never",
            true,
            concat!(
                bus!("buffer-chest", "200"),
                "c.get_logistic_sections().add_section().set_slot(1,{value={type='item',name='iron-plate',quality='normal',comparator='='},min=50}) "
            ),
            concat!(top!(), insert!("20")),
            &["at(20.5,10.5)==200", "said:find('requester')~=nil"],
        ),
        scene(
            "a loose chest, production has it all",
            true,
            BOTH,
            insert!("20"),
            &["at(12.5,10.5)==200", "at(30.5,10.5)==10"],
        ),
        scene(
            "a loose chest it was told not to take from",
            true,
            concat!(
                "chest(12.5,10.5,'iron-plate',200) own(rec,put('wooden-chest',5.5,10.5)) ",
                "tool('memory',{action='place',name='iron-plate',x=12.5,y=10.5,take=false}) assert(SAID=='',SAID) "
            ),
            insert!("20"),
            &["at(12.5,10.5)==200", "at(5.5,10.5)==0"],
        ),
        scene(
            "a loose chest of another engineer's",
            true,
            "own(Z,chest(12.5,10.5,'iron-plate',200)) own(rec,put('wooden-chest',5.5,10.5)) ",
            insert!("20"),
            &["at(12.5,10.5)==200", "at(5.5,10.5)==0"],
        ),
        scene(
            "setting off, a loose chest",
            false,
            LOOSE,
            insert!("20"),
            &[
                "at(12.5,10.5)==200",
                "said:find('not yours to take from yet',1,true)~=nil",
            ],
        ),
        scene(
            "setting off, a provider",
            false,
            bus!("passive-provider-chest", "200"),
            concat!(top!(), insert!("20")),
            &[
                "at(20.5,10.5)==200",
                "said:find('not yours to take from yet',1,true)~=nil",
            ],
        ),
        scene(
            "a craft out of a provider",
            true,
            bus!("passive-provider-chest", "200"),
            concat!(top!(), "tool('craft',{recipe='iron-gear-wheel',count=5})"),
            &[
                "e.get_item_count('iron-gear-wheel')>=5",
                "at(20.5,10.5)<200 and at(20.5,10.5)>=100",
            ],
        ),
        scene(
            "arming out of a provider",
            true,
            concat!(
                bus!("passive-provider-chest", "200"),
                "rec.defense={kit_on=false} "
            ),
            concat!(top!(), "tool('defense',{action='arm'})"),
            &["at(20.5,10.5)==150"],
        ),
        scene(
            "a loose chest, for what production doesn't bring, and named",
            true,
            BOTH,
            insert!("60"),
            &[
                "at(30.5,10.5)==5",
                "at(12.5,10.5)<=165 and at(12.5,10.5)>=100",
                "at(5.5,10.5)==60",
                "said:find('loose chest at (12',1,true)~=nil",
            ],
        ),
        scene(
            "a loose chest alone",
            true,
            LOOSE,
            insert!("20"),
            &[
                "at(12.5,10.5)==103",
                "said:find('loose chest at (12',1,true)~=nil",
            ],
        ),
        scene(
            "a craft out of a loose chest, named",
            true,
            LOOSE,
            "tool('craft',{recipe='iron-gear-wheel',count=5})",
            &[
                "e.get_item_count('iron-gear-wheel')>=5",
                "at(12.5,10.5)==103",
                "said:find('loose chest at (12',1,true)~=nil",
            ],
        ),
        scene(
            "arming out of a loose chest, named",
            true,
            "chest(12.5,10.5,'iron-plate',200) rec.defense={kit_on=false} ",
            "tool('defense',{action='arm'})",
            &[
                "at(12.5,10.5)==103",
                "said:find('loose chest at (12',1,true)~=nil",
            ],
        ),
        scene(
            "production farther off is taken before the loose chest beside it",
            true,
            "chest(12.5,10.5,'iron-plate',200) fed(90.5,10.5,'iron-plate',200) own(rec,put('wooden-chest',5.5,10.5)) ",
            insert!("20"),
            &[
                "at(12.5,10.5)==200",
                "at(5.5,10.5)==20",
                "at(90.5,10.5)<200",
            ],
        ),
        scene(
            "what is named as left is one it may take from, though one it would have to ask about holds more",
            true,
            "chest(90.5,10.5,'iron-plate',150,'requester-chest') chest(130.5,10.5,'iron-plate',101) ",
            "",
            &[
                "mod('outside').far_note(rec,'iron-plate',nil,true):find('(130',1,true)~=nil",
                "mod('outside').far_note(rec,'iron-plate',nil,true):find('ping',1,true)==nil",
            ],
        ),
    ]
}

// (A roboport, a logistic robot and a requester that asks for 50 of the provider's plates.)
const ROBOTS: &str = concat!(
    "put('electric-energy-interface',-4,30) put('substation',0,30) local rp=put('roboport',6,30) rp.insert{name='logistic-robot',count=1} rp.energy=100000000 ",
    // (An inserter with nothing to pick up: it makes the chest part of the works.)
    "local c=chest(12.5,30.5,'iron-plate',60,'passive-provider-chest') put('inserter',12.5,31.5,defines.direction.south) local r=chest(12.5,34.5,nil,nil,'requester-chest') ",
    "r.get_logistic_sections().add_section().set_slot(1,{value={type='item',name='iron-plate',quality='normal',comparator='='},min=50}) ",
);

/// What a robot is on its way to take stays in the chest.
async fn promised(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{}{}settings.global['ai-engineer-use-force-production']={{value=true}} {ROBOTS} rcon.print(1)",
            super::scenes::PRE,
            super::scenes::CLEAN
        ))
        .await?;
    let mut seen = String::new();
    for _ in 0..200 {
        crate::suites::util::wait_ticks(server, 5).await?;
        seen = server
            .lua(&format!(
                "{} local c=s.find_entity('passive-provider-chest',{{12.5,30.5}}) local n=0 for _,x in ipairs(c.get_logistic_point(defines.logistic_member_index.logistic_container).targeted_items_pickup) do n=n+x.count end \
                 if n==0 then rcon.print('waiting') return end e.teleport({{12,29}}) local lies=c.get_item_count('iron-plate') local got=B.withdraw(rec,{{entity=c,unit=c.unit_number,kind='chest'}},'iron-plate','normal',1000) \
                 rcon.print(lies..' '..n..' '..(got and got.taken or 0)..' '..c.get_item_count('iron-plate'))",
                super::scenes::PRE
            ))
            .await?;
        if seen.trim() != "waiting" {
            break;
        }
    }
    let n: Vec<i64> = seen
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    println!("promised to robots (lay, promised, taken, left): {seen}");
    check!(
        "far-stock/chests",
        // (The floor of an undrawn chest, five, and what the robot comes for.)
        n.len() == 4 && n[2] == n[0] - n[1] - 5 && n[3] == n[1] + 5,
        "what is promised to a robot is left: {seen}"
    );
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/chests", &scenes()).await?;
    run(server, "far-stock/kept", &kept()).await?;
    promised(server).await
}

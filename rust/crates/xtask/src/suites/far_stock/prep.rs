//! What the pieces after `prep` stand on: the count that goes through the taking's gate, a list's kit chest and waiting (rows made up here,
//! till a row has them), what a chest keeps on the long way, and a `no` as a code with its facts.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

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
            "the count says what a take brings, every row and every place",
            true,
            "own(rec,chest(10,0,'iron-plate',5)) chest(-10,0,'iron-plate',7) ping(-10,0) fed(20.5,8.5,'iron-plate',100) fed(120.5,0.5,'iron-plate',100) rec.memory={entries={},places={},vehicles={},next=9,chests={{entity=chest(0,12,'iron-plate',9),role='kit'}}}",
            "T.bad='' T.got=0 for row in pairs(mod('supply_decide').ROWS) do for _,need in ipairs({3,20,1000}) do local _,got=S.take_steps(rec,'iron-plate',need,{},{row=row,part=true}) local h=S.have(rec,row)('iron-plate',need) T.got=T.got+got if h~=got then T.bad=T.bad..row..' '..need..': '..h..' counted, '..got..' brought; ' end end end",
            &["T.got>0", "T.bad=='' or T.bad"],
        ),
        scene(
            "the count adds what the index holds while the base is unread",
            true,
            "fed(20.5,0.5,'iron-plate',100)",
            "storage.base_supply=nil rec.own_view=nil T.n=S.have(rec,'feed')('iron-plate')",
            &["T.n>0", "T.n==S.have(rec,'feed')('iron-plate')"],
        ),
        scene(
            "a list takes from the kit chest first, or last for its owner",
            true,
            "own(rec,chest(10,0,'iron-plate',10)) rec.memory={entries={},places={},vehicles={},next=9,chests={{entity=chest(-10,0,'iron-plate',10),role='kit'}}}",
            "local D=mod('supply_decide') local function units(row,by) D.ROWS.t={own=true,kit=row} local st={} local _,got=S.take_steps(rec,'iron-plate',15,st,{row='t',by=by,part=true}) D.ROWS.t=nil local o={} for _,x in ipairs(st) do o[#o+1]=x.x..' '..x.count end return table.concat(o,', ')..' = '..got..' '..S.have(rec,'own_parts')('iron-plate') end T.first=units('first') T.last=units('last',rec.owner) T.guest=units('last',99)",
            &[
                "T.first=='-9.5 10, 10.5 5 = 15 10' or T.first",
                "T.last=='10.5 10, -9.5 5 = 15 10' or T.last",
                "T.guest=='10.5 10 = 10 10' or T.guest",
            ],
        ),
        scene(
            "a list waits at its own machine for the rest",
            true,
            "local m=own(rec,put('stone-furnace',10,0)) m.insert{name='coal',count=5} m.insert{name='iron-ore',count=20}",
            "local D=mod('supply_decide') D.ROWS.t={own=true,waits=true} local st={} local left=S.take_steps(rec,'iron-plate',15,st,{row='t',part=true}) D.ROWS.t=nil T.left=left T.last=st[#st] or {}",
            &[
                "T.left==0",
                "T.last.action=='collect' and T.last.wait==true",
            ],
        ),
        scene(
            "the long way learns what a chest keeps",
            true,
            "chest(10,0,'iron-plate',30) ping(10,0)",
            "local D,C=mod('supply_decide'),mod('chest_spare') local was=C.counter C.counter=function() return function() return 0 end end D.ROWS.t={given=true,far='part',keeps='left'} T.kept=#S.where(rec,{item='iron-plate',need=5,row='t',long=true,after=false,anyway=true}).lines C.counter=was T.free=#S.where(rec,{item='iron-plate',need=5,row='t',long=true,anyway=true}).lines D.ROWS.t=nil",
            &["T.kept==0 or T.kept", "T.free==1 or T.free"],
        ),
        scene(
            "a no is a code with its facts: another engineer's chest",
            true,
            "local c=chest(10,0,'iron-plate',30) Z.built[c.unit_number]=c",
            "T.no=S.left(rec,'iron-plate',5).no",
            &[
                "T.no.code=='anothers' or T.no.code",
                "T.no.item=='iron-plate' and T.no.n==5 and T.no.have==30",
                "T.no.at.x==10.5",
            ],
        ),
        scene(
            "a no is a code with its facts: the setting would allow it",
            false,
            "fed(20.5,0.5,'iron-plate',100)",
            "T.no=(S.left(rec,'iron-plate',5) or {}).no or {}",
            &["T.no.code=='not_given' or T.no.code", "T.no.setting==true"],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/prep", &scenes()).await
}

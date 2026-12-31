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
        Scene {
            name: "no ore anywhere: iron plates in the base's chest 66 tiles off are fetched",
            on: true,
            setup: "fed(66.5,0.5,'iron-plate',80)",
            act: "T.ask=true",
            meanwhile: "if T.ask and rec.job==nil and e.get_item_count('iron-plate')<12 then local a,why=J.get_items(rec,{{'iron-plate',12}},'plates') why=why and mod('words.init').say(why) T.why=why T.looking=why~=nil and why:find('looking',1,true)~=nil if a then J.start(rec,a.kind,a.args,{what=a.describe}) end end",
            want: &["e.get_item_count('iron-plate')>=12 or tostring(T.why)"],
        },
        scene(
            "half the plates for ten assemblers: the bill names exactly what lacks",
            true,
            "e.insert{name='iron-plate',count=110} e.insert{name='copper-plate',count=22} f.recipes['assembling-machine-1'].enabled=true",
            "T.lack=J.bill_lacks(rec,{['assembling-machine-1']=10}) local need={} local function add(name,n) local r=f.recipes[name] if not r or name=='iron-plate' or name=='copper-plate' then need[name]=(need[name] or 0)+n return end local crafts=math.ceil(n/r.products[1].amount) for _,i in ipairs(r.ingredients) do add(i.name,i.amount*crafts) end end add('assembling-machine-1',10) T.want=(need['copper-plate']-e.get_item_count('copper-plate'))..' copper-plate, '..(need['iron-plate']-e.get_item_count('iron-plate'))..' iron-plate'",
            &["T.lack==T.want or tostring(T.lack)..', not '..T.want"],
        ),
        scene(
            "plates in its own furnace are materials for a bill: the sweep fetches them",
            true,
            "own(rec,made(10,0,'iron-plate',4))",
            "T.lack=J.bill_lacks(rec,{['iron-gear-wheel']=2})",
            &["T.lack==nil or T.lack"],
        ),
        scene(
            "a bill asks a far chest for what the getter will: 15 gears, 12 plates in its own furnace, 40 plates 140 tiles off, which its row walks to",
            true,
            "own(rec,made(-55,-33,'iron-plate',12)) fed(-139.5,-24.5,'iron-plate',40)",
            "T.lack=J.bill_lacks(rec,{['iron-gear-wheel']=15}) local a=mod('autopilot').H.get_items(rec,mod('autopilot').survey(rec),{{'iron-gear-wheel',15}},'case') T.go=serpent.line(a and a.args and a.args.steps,{comment=false})",
            &[
                "T.lack==nil or T.lack",
                "T.go:find('x = -139.5',1,true)~=nil or T.go",
            ],
        ),
        Scene {
            name: "a bill has what lies far off ready made, though nothing it is made of is had: the take fetches it",
            on: true,
            setup: "fed(-139.5,-24.5,'inserter',60) f.recipes['inserter'].enabled=true",
            act: "T.lack=J.bill_lacks(rec,{['inserter']=10})",
            meanwhile: "if rec.job==nil and e.crafting_queue_size==0 and e.get_item_count('inserter')<10 then local a,why=J.get_items(rec,{{'inserter',10}},'the bill') why=why and mod('words.init').say(why) T.why=why T.looking=why~=nil and why:find('looking',1,true)~=nil if a then J.start(rec,a.kind,a.args,{what=a.describe}) end end",
            want: &[
                "e.get_item_count('inserter')>=10 or tostring(T.why)",
                "T.lack==nil or T.lack",
            ],
        },
        Scene {
            name: "a bill has a part of its own that lies far off ready made: the take fetches it and crafts",
            on: true,
            setup: "fed(-139.5,-24.5,'iron-gear-wheel',80) e.insert{name='iron-plate',count=5} f.recipes['transport-belt'].enabled=true",
            act: "T.lack=J.bill_lacks(rec,{['transport-belt']=10})",
            meanwhile: "if rec.job==nil and e.crafting_queue_size==0 and e.get_item_count('transport-belt')<10 then local a,why=J.get_items(rec,{{'transport-belt',10}},'the bill') why=why and mod('words.init').say(why) T.why=why T.looking=why~=nil and why:find('looking',1,true)~=nil if a then J.start(rec,a.kind,a.args,{what=a.describe}) end end",
            want: &[
                "e.get_item_count('transport-belt')>=10 or tostring(T.why)",
                "T.lack==nil or T.lack",
            ],
        },
        Scene {
            name: "one ingredient for several things of a bill, lying far: the bill has it, one walk brings it all and all is made",
            on: true,
            setup: "fed(-139.5,-24.5,'iron-gear-wheel',80) e.insert{name='iron-plate',count=110} e.insert{name='copper-plate',count=40} for _,n in ipairs({'transport-belt','inserter','assembling-machine-1','electronic-circuit','copper-cable'}) do f.recipes[n].enabled=true end",
            act: "T.list={{'transport-belt',30},{'inserter',5},{'assembling-machine-1',3}} T.lack=J.bill_lacks(rec,{['transport-belt']=30,inserter=5,['assembling-machine-1']=3}) T.walks=0",
            meanwhile: "local short=false for _,x in ipairs(T.list) do short=short or e.get_item_count(x[1])<x[2] end if short and rec.job==nil and e.crafting_queue_size==0 then local had=e.get_item_count('iron-gear-wheel') local a,why=J.get_items(rec,T.list,'the bill') why=why and mod('words.init').say(why) T.why=why T.looking=why~=nil and why:find('looking',1,true)~=nil if a then if a.describe:find('chests') or a.describe:find('from the base') then T.walks=T.walks+1 end J.start(rec,a.kind,a.args,{what=a.describe}) end end T.done=not short",
            want: &[
                "T.done or tostring(T.why)",
                "T.lack==nil or T.lack",
                "T.walks==1 or T.walks",
            ],
        },
        scene(
            "one ingredient for several things of a bill, too far for all of it together: said to be missing, and nothing is started",
            true,
            "fed(-139.5,-24.5,'iron-gear-wheel',8) e.insert{name='iron-plate',count=110} e.insert{name='copper-plate',count=40} for _,n in ipairs({'transport-belt','inserter','assembling-machine-1','electronic-circuit','copper-cable'}) do f.recipes[n].enabled=true end",
            "T.lack=J.bill_lacks(rec,{['transport-belt']=30,inserter=5,['assembling-machine-1']=3}) local queued=e.crafting_queue_size local a,why=J.get_items(rec,{{'transport-belt',30},{'inserter',5},{'assembling-machine-1',3}},'the bill') T.started=a and a.describe or e.crafting_queue_size>queued T.why=why and mod('words.init').say(why)",
            &[
                "T.lack~=nil or 'nil'",
                "not T.started or tostring(T.started)",
                "T.why~=nil or 'no reason'",
            ],
        ),
        scene(
            "a pasted plan of two kinds sharing a part that lies far, too little of it for both: the plates the take will lack are counted before it starts",
            true,
            "for x=-14,-10 do for y=-12,-8 do s.create_entity{name='stone',position={x+0.5,y+0.5},amount=5000} end end fed(-139.5,-24.5,'iron-gear-wheel',9) e.insert{name='iron-plate',count=11} e.insert{name='copper-plate',count=100} for _,n in ipairs({'transport-belt','inserter','electronic-circuit','copper-cable','iron-gear-wheel'}) do f.recipes[n].enabled=true end for x=-14,-10 do for y=8,12 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=5000} end end for i=0,4 do s.create_entity{name='entity-ghost',inner_name='inserter',position={11.5+i,10.5},force=f} end for i=0,9 do s.create_entity{name='entity-ghost',inner_name='transport-belt',position={11.5+i,14.5},force=f} end",
            "local ok,r=pcall(J.start,rec,'ghosts',{x=17,y=12,radius=12}) T.said=serpent.line(ok and r or {no=r})",
            &["T.said:find('more iron%-plate') and true or T.said"],
        ),
        // (Both put their own stone down: without any in reach no drill can be made, and the take says nothing of what is mined first.
        // Alone the map's own rocks do; by here in the whole suite there are none left.)
        // (No light armor: with 45 plates in the pack it now and then starts crafting one, which takes 40 of them.)
        scene(
            "two kinds, each coverable alone by the plates in the pack and not both: the pack is spent once, and the 25 lacking are said",
            true,
            "for x=-14,-10 do for y=-12,-8 do s.create_entity{name='stone',position={x+0.5,y+0.5},amount=5000} end end f.recipes['light-armor'].enabled=false e.insert{name='iron-plate',count=45} e.insert{name='copper-plate',count=100} for _,n in ipairs({'transport-belt','inserter','electronic-circuit','copper-cable','iron-gear-wheel'}) do f.recipes[n].enabled=true end for x=-14,-10 do for y=8,12 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=5000} end end for i=0,9 do s.create_entity{name='entity-ghost',inner_name='inserter',position={11.5+i,10.5},force=f} s.create_entity{name='entity-ghost',inner_name='transport-belt',position={11.5+i,13.5},force=f} s.create_entity{name='entity-ghost',inner_name='transport-belt',position={11.5+i,14.5},force=f} end",
            "local ok,r=pcall(J.start,rec,'ghosts',{x=17,y=12,radius=12}) T.said=serpent.line(ok and r or {no=r})",
            &["T.said:find('25 more iron%-plate') and true or T.said"],
        ),
        scene(
            "better rounds: no walk for fewer than a turret is handed",
            true,
            "local t=own(rec,put('gun-turret',4,-4)) t.insert{name='firearm-magazine',count=10} f.recipes['piercing-rounds-magazine'].enabled=true rec.defense={kit_on=false,next_better=math.huge} own(rec,chest(-120,0,'piercing-rounds-magazine',3))",
            "rec.defense.next_better=nil mod('ammo_upgrade').upgrade(rec,e,{s.find_entity('gun-turret',{4,-4})})",
            &["e.get_item_count('piercing-rounds-magazine')==0"],
        ),
        scene(
            "better rounds from farther off than a turret is walked to are brought back to it",
            true,
            "local t=own(rec,put('gun-turret',4,-4)) t.insert{name='firearm-magazine',count=10} f.recipes['piercing-rounds-magazine'].enabled=true rec.defense={kit_on=false,next_better=math.huge} own(rec,chest(-120,0,'piercing-rounds-magazine',20))",
            "rec.defense.next_better=nil mod('ammo_upgrade').upgrade(rec,e,{s.find_entity('gun-turret',{4,-4})})",
            &[
                "e.position.x>-10 or e.position.x",
                "e.get_item_count('piercing-rounds-magazine')+s.find_entity('gun-turret',{4,-4}).get_item_count('piercing-rounds-magazine')==20",
            ],
        ),
        scene(
            "better rounds in a kit chest: not where the way there is sure death, and that is the reason",
            true,
            "s.peaceful_mode=false for i=-3,3 do s.create_entity{name='behemoth-worm-turret',position={-60,i*7},force='enemy'} end M.designate(rec,chest(-110,0,'piercing-rounds-magazine',100),'kit')",
            "local steps={} T.no=select(6,S.take_steps(rec,'piercing-rounds-magazine',60,steps,{row='rounds'})) T.steps=#steps T.no=T.no and T.no.code for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end s.peaceful_mode=true",
            &["T.steps==0 or T.steps", "T.no=='death' or T.no"],
        ),
        scene(
            "better rounds it makes by itself aren't made of what an order put away",
            true,
            "local t=own(rec,put('gun-turret',4,-4)) f.recipes['piercing-rounds-magazine'].enabled=true local c=own(rec,chest(-10,0,'firearm-magazine',100)) for _,i in ipairs({'iron-plate','copper-plate','steel-plate'}) do c.insert{name=i,count=100} end for _,i in ipairs({'firearm-magazine','iron-plate','copper-plate','steel-plate'}) do mod('put_away').mark(rec,c,i) end",
            "local steps,name=mod('ammo_upgrade').fetch_rounds(rec,s.find_entity('gun-turret',{4,-4}),10) T.got=steps and (name..' in '..#steps..' steps') or 'nothing'",
            &["T.got=='nothing' or T.got"],
        ),
        scene(
            "what a clear can't make names the chest it leaves",
            true,
            "e.insert{name='copper-plate',count=100} e.insert{name='iron-gear-wheel',count=100} f.recipes['gun-turret'].enabled=true mod('put_away').mark(rec,own(rec,chest(-10,0,'iron-plate',300)),'iron-plate')",
            "T.told=select(4,J.plan_gather(rec,{{'gun-turret',6}},false,'gear')) or 'nothing'",
            &[
                "T.told:find('300 iron-plate in the steel-chest at (-9.5,0.5)',1,true)~=nil or T.told",
            ],
        ),
        scene(
            "what a clear makes isn't smelted from ore an order put away",
            true,
            "e.insert{name='copper-plate',count=100} e.insert{name='iron-gear-wheel',count=100} e.insert{name='stone-furnace',count=1} e.insert{name='coal',count=20} f.recipes['gun-turret'].enabled=true mod('put_away').mark(rec,own(rec,chest(-10,0,'iron-ore',300)),'iron-ore')",
            "local steps,_,_,told=J.plan_gather(rec,{{'gun-turret',6}},false,'gear') T.steps=steps and #steps or 0 T.told=told or 'nothing'",
            &[
                "T.steps==0 or T.steps",
                "T.told:find('300 iron-ore in the steel-chest at (-9.5,0.5)',1,true)~=nil or T.told",
            ],
        ),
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
            "storage.base_supply=nil rec.own_view=nil T.n,T.looking=S.have(rec,'feed')('iron-plate')",
            &[
                "T.n>0",
                "T.looking==true",
                "T.n==S.have(rec,'feed')('iron-plate')",
            ],
        ),
        scene(
            "a count without a need is no less than any take brings: 40 belts in its own chest 250 off, 30 chests of two beside it",
            true,
            "own(rec,chest(-250,0,'transport-belt',40)) for i=0,29 do own(rec,chest(10+(i%10)*3,5+math.floor(i/10)*3,'transport-belt',2)) end",
            "T.bad='' for row,cells in pairs(mod('supply_decide').ROWS) do local of=S.have(rec,row) local all=of('transport-belt') for _,need in ipairs({5,40,60,100}) do if of('transport-belt',need)>all then T.bad=T.bad..row..' '..need..': '..of('transport-belt',need)..' of '..all..'; ' end end end T.build=S.have(rec,'build')('transport-belt')",
            &["T.bad=='' or T.bad", "T.build==100 or T.build"],
        ),
        scene(
            "a no says why its own chest is left: put away by an order, kept for a machine, too far for what it brings",
            true,
            "local a,b=own(rec,chest(10,0,'transport-belt',40)),own(rec,chest(10,10,'iron-plate',40)) mod('put_away').mark(rec,a,'transport-belt') put('inserter',11,10,defines.direction.west) put('assembling-machine-1',13,10).set_recipe('iron-gear-wheel') own(rec,chest(-250,0,'pipe',5))",
            "local function no(item) local a=S.where(rec,{item=item,need=20,row='build'}).no return a.code..' '..tostring(a.have)..' '..tostring(a.at and a.at.x) end T.put,T.kept,T.far=no('transport-belt'),no('iron-plate'),no('pipe') T.told=(select(6,S.take_steps(rec,'pipe',20,{},{row='build',part=true})) or {}).code",
            &[
                "T.put=='put_away 40 10.5' or T.put",
                "T.kept=='kept 40 10.5' or T.kept",
                "T.far=='far 5 -249.5' or T.far",
                "T.told=='far' or T.told",
            ],
        ),
        scene(
            "a build leaves what its own chest puts on a belt; of a build chest it takes the part and leaves what parts are made of",
            true,
            "local function belt(x,y) put('inserter',x+1,y,defines.direction.west) put('transport-belt',x+2,y) end own(rec,chest(10,0,'iron-plate',40)) belt(10,0) rec.memory={entries={},places={},vehicles={},next=9,chests={{entity=chest(10,10,'copper-plate',40),role='build'}}} belt(10,10)",
            "local of,made=S.have(rec,'build'),S.have(rec,'build',{made_of=true}) T.own,T.part,T.made=of('iron-plate',20),of('copper-plate',20),made('copper-plate',20)",
            &[
                "T.own==0 or T.own",
                "T.part==20 or T.part",
                "T.made==0 or T.made",
            ],
        ),
        scene(
            "a bill counts its own chest as far as the taking goes: 30 assemblers in one, none of what one keeps for a machine or an order put away",
            true,
            "own(rec,chest(10,0,'assembling-machine-1',30)) own(rec,chest(10,10,'iron-plate',40)) put('inserter',11,10,defines.direction.west) put('assembling-machine-1',13,10).set_recipe('iron-gear-wheel') mod('put_away').mark(rec,own(rec,chest(10,20,'transport-belt',40)),'transport-belt')",
            "local n=mod('jobs').to_hand(rec) T.had,T.kept,T.put=n('assembling-machine-1'),n('iron-plate'),n('transport-belt') T.lack=mod('jobs').bill_lacks(rec,{['assembling-machine-1']=30})",
            &[
                "T.had==30 or T.had",
                "T.kept==0 or T.kept",
                "T.put==0 or T.put",
                "T.lack==nil or T.lack",
            ],
        ),
        Scene {
            name: "one no for one unchanged chest it may not take from, asked every second for a minute",
            on: true,
            setup: "chest(20.5,0.5,'iron-plate',50,'requester-chest') e.insert{name='iron-plate',count=1000}",
            act: "T.codes,T.n={},0 e.begin_crafting{recipe='iron-gear-wheel',count=200}",
            meanwhile: "if T.codes and T.n<60 and (not T.at or game.tick-T.at>=60) then T.at,T.n=game.tick,T.n+1 local a=S.where(rec,{item='iron-plate',need=10,row='any'}) T.codes[a.no and a.no.code or a.state]=true if T.n==60 and e.crafting_queue_size>0 then e.cancel_crafting{index=1,count=200} end end",
            want: &[
                "T.n==60 or T.n",
                "(T.codes.requested==true and next(T.codes,next(T.codes))==nil) or serpent.line(T.codes)",
            ],
        },
        scene(
            "a bill counts each place once: its own machine's belts, the base's chest near it (no more than that gives), and of its own chest the plates for gears, which the getter fetches there",
            true,
            "local a=own(rec,put('assembling-machine-1',-10,10)) a.set_recipe('transport-belt') a.get_output_inventory().insert{name='transport-belt',count=5} fed(20.5,8.5,'assembling-machine-1',30) own(rec,chest(10,0,'iron-plate',100)) for _,r in ipairs({'transport-belt','assembling-machine-1'}) do f.recipes[r].enabled=false end",
            "local J,H=mod('jobs'),mod('autopilot').H local n=J.to_hand(rec) T.belts,T.base=n('transport-belt'),n('assembling-machine-1') T.all=J.bill_lacks(rec,{['assembling-machine-1']=T.base}) T.more=J.bill_lacks(rec,{['assembling-machine-1']=T.base+1}) T.goal=H.gathers(rec,{['transport-belt']=6}) T.gears=J.bill_lacks(rec,{['iron-gear-wheel']=5}) T.plates=J.bill_lacks(rec,{['iron-plate']=100}) for _,r in ipairs({'transport-belt','assembling-machine-1'}) do f.recipes[r].enabled=true end",
            &[
                "T.belts==5 or T.belts",
                "T.base>0 or T.base",
                "T.all==nil or T.all",
                "T.more~=nil",
                "T.goal==false",
                "T.gears==nil or T.gears",
                "T.plates==nil or T.plates",
            ],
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
            "chest(10,0,'iron-plate',30,'requester-chest') ping(10,0)",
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

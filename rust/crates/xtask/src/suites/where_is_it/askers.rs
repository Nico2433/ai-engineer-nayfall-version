//! The askers of `where-is-it`: who looks for the item, and the cells right by more than the rule.

/// An asker: its name, the item, what it is given first, the order, what goes on every 30 ticks, and when it has what it asked for.
pub(super) const ASKERS: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "craft",
        "transport-belt",
        "e.insert{name='iron-plate',count=10}",
        "tool('craft',{recipe='underground-belt',count=1})",
        "",
        "e.get_item_count('underground-belt')>=2",
    ),
    (
        "craft raw",
        "iron-plate",
        "",
        "tool('craft',{recipe='iron-gear-wheel',count=5})",
        "",
        "e.get_item_count('iron-gear-wheel')>=5",
    ),
    (
        "insert",
        "transport-belt",
        "TGT=own(rec,put('wooden-chest',4.5,6.5))",
        "tool('insert',{item=IT,count=5,x=4.5,y=6.5})",
        "",
        "TGT.valid and TGT.get_item_count(IT)>=5",
    ),
    (
        "give",
        "transport-belt",
        "",
        "tool('give',{item=IT,count=5,engineer='Mate'})",
        "",
        "Mate.entity.get_item_count(IT)>=5",
    ),
    (
        "place",
        "transport-belt",
        "",
        "tool('place',{item=IT,x=6.5,y=-5.5})",
        "",
        "s.find_entity(IT,{6.5,-5.5})~=nil",
    ),
    (
        "ghosts",
        "transport-belt",
        "for x=4,8 do s.create_entity{name='entity-ghost',inner_name=IT,position={x+0.5,-8.5},force=f} end",
        "tool('build_ghosts',{x=6,y=-8,radius=5})",
        "",
        "s.count_entities_filtered{name=IT,area={{3,-10},{10,-7}}}>=5",
    ),
    (
        "parts",
        "transport-belt",
        "",
        "parts()",
        "if not T.over and rec.job==nil and e.crafting_queue_size==0 then if e.get_item_count(IT)>=5 then T.over=true else parts() end end",
        "e.get_item_count(IT)>=5",
    ),
    (
        "fuel",
        "coal",
        "",
        "parts()",
        "if not T.over and rec.job==nil and e.crafting_queue_size==0 then if e.get_item_count(IT)>=5 then T.over=true else parts() end end",
        "e.get_item_count(IT)>=5",
    ),
    (
        "kit",
        "firearm-magazine",
        "e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
        "tool('defense',{action='arm'})",
        "",
        "e.get_item_count(IT)>=5",
    ),
    (
        "find",
        "transport-belt",
        "",
        "tool('find',{name=IT}) T.over=true",
        "",
        "RES:find(IT,1,true)~=nil",
    ),
    (
        "observe",
        "transport-belt",
        "",
        "tool('observe',{radius=40}) T.over=true",
        "",
        "RES:find(IT,1,true)~=nil",
    ),
    // (The upkeep does these by itself too, by other ways than the order asked here: held off till the scene ends. The gun doesn't
    // aim by itself: it would shell the nests past the cleared ground, and their biters come.)
    (
        "repair",
        "repair-pack",
        "TGT=own(rec,put('stone-wall',4.5,-4.5)) TGT.health=100 mod('guard_places').damaged(TGT) for _,r in ipairs({rec,Z,Mate}) do r.defense.next_repair=game.tick+10000000 end",
        "J.start(rec,'repair',{defense='repair'})",
        // (Why it gave up is the upkeep's note, not an event.)
        "if rec.job==nil then T.over=true local l=rec.defense.last_repair if l and l.why then SAID=l.why end end",
        "TGT.valid and TGT.health>=TGT.max_health",
    ),
    (
        "shells",
        "artillery-shell",
        "TGT=own(rec,put('artillery-turret',4.5,-4.5)) TGT.artillery_auto_targeting=false rec.defense.next_upkeep=game.tick+10000000",
        "tool('defense',{action='artillery',mode='fire',x=200,y=0,count=1,force=true})",
        "",
        "TGT.valid and TGT.get_item_count(IT)>=1",
    ),
    (
        "vehicle",
        "coal",
        "TGT=own(rec,put('car',4,-5))",
        "tool('drive',{x=4.5,y=-30})",
        "",
        "TGT.valid and (TGT.get_fuel_inventory().get_item_count()>0 or math.abs(TGT.position.y+5)>3)",
    ),
    (
        "rounds",
        "piercing-rounds-magazine",
        "TGT=own(rec,put('gun-turret',4,-4)) TGT.insert{name='firearm-magazine',count=10} rec.defense.next_better=game.tick+10000000 rec.defense.told_rounds=nil storage.chat_log[rec.id]={}",
        "rec.defense.next_better=0 mod('ammo_upgrade').upgrade(rec,e,{TGT})",
        "if not T.over then if DONE() then T.over=true elseif rec.job==nil and e.crafting_queue_size==0 then T.from=T.from or game.tick if game.tick-T.from>3600 then T.over=true else rec.defense.next_better=0 local ok,err=pcall(mod('ammo_upgrade').upgrade,rec,e,{TGT}) if not ok then T.over,SAID=true,'asker error: '..tostring(err) end end end end if T.over and SAID=='' then local n=0 for _,l in ipairs(storage.chat_log[rec.id] or {}) do local t=string.match(l.text,'^Better rounds for the turrets: (.*)') if t then n,SAID=n+1,t end end if n>1 then SAID='told '..n..' times' end end",
        "e.get_item_count(IT)>=5 or TGT.valid and TGT.get_item_count(IT)>0",
    ),
    (
        "keep-fed",
        "automation-science-pack",
        "TGT=own(rec,put('lab',4.5,-4.5))",
        "f.research_queue={'logistic-science-pack'} T.order=M.add(rec,'order','keep the labs fed','',nil,nil,{what='labs',x=4.5,y=-4.5,r=20}) rec.keep_at=0 local a=mod('autopilot_keep').action(rec) if a then J.start(rec,a.kind,a.args,{what=a.describe,essential=true,origin='PLAYER'}) end",
        // (A standing order looks again every few seconds: it is given twenty with nothing being crafted, so that the word doesn't hang on the run's speed.)
        "if e.crafting_queue_size>0 or not T.from then T.from=game.tick end if rec.job==nil and (DONE() or game.tick-T.from>1200) then T.over=true SAID=tostring(T.order.keep.missing or '') end",
        "TGT.valid and TGT.get_inventory(defines.inventory.lab_input).get_item_count(IT)>0",
    ),
    // (These only count: the order says yes or no in `T.yes`.)
    (
        "goal parts",
        "fast-transport-belt",
        "f.recipes[IT].enabled=false",
        "T.yes=mod('goals').can_have(rec,{[IT]=5},mod('autopilot').H.gathers) and true or false T.over=true",
        "",
        "T.yes==true",
    ),
    (
        "blueprint bill",
        "fast-transport-belt",
        "f.recipes[IT].enabled=false",
        "local _,cannot=mod('blueprint_place').bill(rec,{{name=IT,count=5}}) T.yes=cannot==nil T.over=true",
        "",
        "T.yes==true",
    ),
    (
        "ghosts counted",
        "transport-belt",
        "for x=4,8 do s.create_entity{name='entity-ghost',inner_name=IT,position={x+0.5,-8.5},force=f} end",
        "tool('observe',{radius=20}) T.yes=RES:find('\"items_ready_for\":5',1,true)~=nil T.over=true",
        "",
        "T.yes==true",
    ),
    (
        "planning",
        "transport-belt",
        "",
        "T.yes=(mod('outside').have(rec,IT))>=5 T.over=true",
        "",
        "T.yes==true",
    ),
    (
        "labs there",
        "automation-science-pack",
        "own(rec,put('lab',4.5,-4.5))",
        "T.yes=mod('research_own').queue(rec,f.technologies['logistic-science-pack']) and true or false T.over=true",
        "",
        "T.yes==true",
    ),
    // (Last: it leaves nothing to dig, so that each of its cells says only where the order takes fuel from and what it says.)
    (
        "keep-fed fuel",
        "coal",
        "for _,x in pairs(s.find_entities_filtered{type={'resource','simple-entity','tree'}}) do x.destroy() end storage.fuel_items={[s.name..'|'..f.index]={fuel='coal',till=game.tick+1000000}} TGT=own(rec,put('stone-furnace',4.5,-4.5))",
        "storage.chat_log[rec.id]={} T.order=M.add(rec,'order','keep the burners fed','',nil,nil,{what='fuel',x=4.5,y=-4.5,r=6}) T.again=function() rec.keep_at=0 local a=mod('autopilot_keep').action(rec) if a then J.start(rec,a.kind,a.args,{what=a.describe,essential=true,origin='PLAYER'}) end end T.again()",
        "if e.crafting_queue_size>0 or rec.job~=nil or not T.from then T.from=game.tick end if rec.job==nil then if DONE() or game.tick-T.from>1200 then T.over=true else T.again() end end if T.over and SAID=='' then local t={} for _,l in ipairs(storage.chat_log[rec.id] or {}) do t[#t+1]=l.text end SAID=table.concat(t,' ') end",
        "TGT.valid and TGT.get_fuel_inventory().get_item_count(IT)>0",
    ),
];

/// The cells that are right by more than the rule, and why.
pub(super) const ALSO_RIGHT: &[(&str, &str, &str, &str)] = &[
    (
        "keep-fed",
        "own chest near, and one 300 off",
        "took",
        "a lab is filled to fifty, and the near chest has twenty: it goes for the far ones too",
    ),
    (
        "keep-fed",
        "own chest feeding a machine that uses it",
        "took",
        "the lab it feeds is one of the order's: the packs are for them all",
    ),
    (
        "fuel",
        "own chest an order filled",
        "dug",
        "what an order put there stays: the coal is dug",
    ),
    (
        "keep-fed",
        "pack, and own chest near",
        "took",
        "a lab is filled to fifty, and the pack has twenty",
    ),
    (
        "goal parts",
        "own machine, stopped with 2",
        "not",
        "five are asked about, and there are two",
    ),
    (
        "blueprint bill",
        "own machine, stopped with 2",
        "not",
        "five are asked about, and there are two",
    ),
    (
        "ghosts counted",
        "own machine, stopped with 2",
        "not",
        "five are asked about, and there are two",
    ),
    (
        "planning",
        "own machine, stopped with 2",
        "not",
        "five are asked about, and there are two",
    ),
    (
        "craft",
        "own machine, stopped with 2",
        "told",
        "two belts don't make one underground belt: it says where they are and takes none",
    ),
    (
        "kit",
        "pack, and own chest near",
        "took",
        "arming carries two stacks of ammo, and the pack has twenty rounds",
    ),
    (
        "kit",
        "own chest near, and one 300 off",
        "took",
        "arm, by order: the near chest has twenty rounds of the two stacks it carries, so it goes for the far ones too",
    ),
    (
        "craft raw",
        "own chest 300 off",
        "told",
        "the chooser was asked, and ten plates aren't worth 300 tiles by its rule",
    ),
    (
        "fuel",
        "own chest 300 off",
        "dug",
        "digging beside it costs less than the walk",
    ),
    (
        "shells",
        "own chest 300 off",
        "told",
        "twenty shells, a slot each, aren't worth 300 tiles by the chooser's rule",
    ),
    (
        "shells",
        "player's machine, production on",
        "not",
        "the scene's machine holds one shell, and the base always leaves one in a machine",
    ),
    (
        "vehicle",
        "own chest 300 off",
        "told",
        "twenty coal isn't worth 300 tiles by the chooser's rule",
    ),
    (
        "craft raw",
        "given chest 300 off",
        "told",
        "the chooser was asked, and ten plates aren't worth 300 tiles by its rule",
    ),
    (
        "fuel",
        "given chest 300 off",
        "dug",
        "digging beside it costs less than the walk",
    ),
];

/// The askers that only count: they take nothing, and what they say is yes or no.
pub(super) const COUNTS: &[&str] = &[
    "goal parts",
    "blueprint bill",
    "ghosts counted",
    "planning",
    "labs there",
];

/// Who may take from the places that are for some only (docs/decisions.md), by the place's `may`: what an order had put there, a
/// chest that feeds a machine that uses the item, the gear chest, another quality than asked for.
pub(super) const ONLY: &[(&str, &[&str])] = &[
    // (A vehicle burns fuel of any quality, the normal one first.)
    ("quality", &["vehicle"]),
    (
        "filled",
        &[
            "craft",
            "craft raw",
            "insert",
            "give",
            "place",
            "ghosts",
            "keep-fed",
            "fuel",
            "blueprint bill",
            "ghosts counted",
        ],
    ),
    ("feeds", &["craft", "craft raw", "insert", "give", "place"]),
    (
        "kit",
        &[
            "craft",
            "craft raw",
            "insert",
            "give",
            "place",
            "kit",
            "repair",
            "shells",
            "vehicle",
            "rounds",
        ],
    ),
];

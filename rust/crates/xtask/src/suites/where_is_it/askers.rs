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
];

/// The cells that are right by more than the rule, and why.
pub(super) const ALSO_RIGHT: &[(&str, &str, &str, &str)] = &[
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
];

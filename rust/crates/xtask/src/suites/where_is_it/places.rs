//! The places of `where-is-it`: where the item is put for a cell.

pub(super) const QUALITY: &str = "own chest, other quality";

/// A place: its name, whether the engineer may take from it ("yes", "no", "wait": it comes by itself), "Take from the force's production",
/// and the Lua that puts `N` of `IT` there and sets `SRC` (what is left there).
pub(super) const PLACES: &[(&str, &str, bool, &str)] = &[
    ("nowhere", "none", false, ""),
    ("pack", "yes", false, "e.insert{name=IT,count=N}"),
    (
        "hand queue",
        "wait",
        false,
        "local r=recipe() if not r or not mod('handcraft').can(e,IT) then NA=true else LATE=function() local k=math.ceil(N/r.products[1].amount) for _,i in ipairs(r.ingredients) do e.insert{name=i.name,count=i.amount*k} end tool('craft',{recipe=IT,count=k}) T.queued=SAID..RES SAID='' RES='' end end",
    ),
    (
        "ground",
        "yes",
        false,
        "s.spill_item_stack{position={12,0},stack={name=IT,count=N},force=f} SRC=function() local n=0 for _,x in pairs(s.find_entities_filtered{type='item-entity',position={12,0},radius=8}) do if x.stack.name==IT then n=n+x.stack.count end end return n end",
    ),
    (
        "own belt",
        "yes",
        false,
        "local bs={} for x=10,15 do bs[#bs+1]=own(rec,put('transport-belt',x+0.5,0.5,defines.direction.east)) end local n=0 for _,b in ipairs(bs) do for l=1,2 do local line=b.get_transport_line(l) for _=1,4 do if n<N and line.insert_at_back({name=IT,count=1}) then n=n+1 end end end end SRC=function() local c=0 for _,b in ipairs(bs) do if b.valid then c=c+b.get_item_count(IT) end end return c end",
    ),
    (
        "own chest near",
        "yes",
        false,
        "SRC=has(own(rec,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own chest 80 off",
        "yes",
        false,
        "SRC=has(own(rec,chest(80.5,0.5,IT,N)))",
    ),
    (
        "own chest 300 off",
        "yes",
        false,
        "SRC=has(own(rec,chest(300.5,0.5,IT,N)))",
    ),
    // (The order: what is held before a chest, a near chest before a far one. SRC: what the one that must stay untouched lost.)
    (
        "pack, and own chest near",
        "pack",
        false,
        "e.insert{name=IT,count=N} SRC=has(own(rec,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own chest near, and one 300 off",
        "near",
        false,
        "own(rec,chest(12.5,0.5,IT,N)) SRC=has(own(rec,chest(300.5,0.5,IT,N)))",
    ),
    ("own machine, output ready", "yes", false, "machine(true,N)"),
    ("own machine, making it", "wait", false, "making(true)"),
    (
        "own machine, stopped with 2",
        "yes",
        false,
        "machine(true,2)",
    ),
    (
        "chest given to build from",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) M.designate(rec,c,'build') SRC=has(c)",
    ),
    (
        "chest pinged",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) ping(12.5,0.5) SRC=has(c)",
    ),
    (
        "chest in a remembered place",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) M.set_place(rec,'depot',{x=12.5,y=0.5},s.name,rec.owner,6) SRC=has(c)",
    ),
    (
        "player's chest, nothing said",
        "no",
        false,
        "SRC=has(chest(12.5,0.5,IT,N))",
    ),
    // (Nothing fills or empties it: the force's last source, and it says which chest.)
    (
        "player's chest, production on",
        "yes",
        true,
        "SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "fed chest, production off",
        "no",
        false,
        "fed(12.5,0.5) SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "fed chest, production on",
        "yes",
        true,
        "fed(12.5,0.5) SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "player's machine, production off",
        "no",
        false,
        "machine(false,N)",
    ),
    (
        "player's machine, production on",
        "yes",
        true,
        "machine(false,N)",
    ),
    (
        "landing pad, production off",
        "no",
        false,
        "local p=put('cargo-landing-pad',20,0) p.insert{name=IT,count=N} SRC=has(p)",
    ),
    (
        "landing pad, production on",
        "yes",
        true,
        "local p=put('cargo-landing-pad',20,0) p.insert{name=IT,count=N} SRC=has(p)",
    ),
    (
        "another engineer's chest",
        "no",
        false,
        "SRC=has(own(Z,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own car",
        "yes",
        false,
        "local c=own(rec,put('car',12,0)) c.get_inventory(defines.inventory.car_trunk).insert{name=IT,count=N} SRC=has(c)",
    ),
    (
        "cargo wagon",
        "no",
        false,
        "for x=7,19,2 do put('straight-rail',x,1,defines.direction.east) end local w=put('cargo-wagon',13,1,defines.direction.east) w.insert{name=IT,count=N} SRC=has(w)",
    ),
    (
        "own chest, other quality",
        "quality",
        false,
        "if prototypes.quality.uncommon then local c=own(rec,chest(12.5,0.5,IT,N,'uncommon')) SRC=function() return c.valid and c.get_item_count({name=IT,quality='uncommon'}) or -1 end else NA=true end",
    ),
    (
        "own chest marked to be removed",
        "yes",
        false,
        "local c=own(rec,chest(12.5,0.5,IT,N)) c.order_deconstruction(f) SRC=has(c)",
    ),
    // (The next three are for some askers only: `may` in where_is_it.rs says who.)
    (
        "own chest an order filled",
        "filled",
        false,
        "local c=own(rec,chest(12.5,0.5,IT,N)) mod('put_away').mark(rec,c,IT) SRC=has(c)",
    ),
    (
        "own chest feeding a machine that uses it",
        "feeds",
        false,
        "local c=own(rec,chest(12.5,0.5,IT,N)) if uses() then put('inserter',13.5,0.5,defines.direction.west) SRC=has(c) else NA=true end",
    ),
    (
        "kit chest",
        "kit",
        false,
        "local c=own(rec,chest(12.5,0.5,IT,N)) M.designate(rec,c,'kit') SRC=has(c)",
    ),
    (
        "given chest 300 off",
        "yes",
        false,
        "local c=chest(300.5,0.5,IT,N) M.designate(rec,c,'build') SRC=has(c)",
    ),
];

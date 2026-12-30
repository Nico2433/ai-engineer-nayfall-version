//! One list of what it holds: nothing the loadout's plan asks for is given back as spare, and nothing given back is asked for again. Kit
//! chests with some of every gun, ammo, armor, capsule, equipment and repair tool the game has (with the mods of the run), several packs.
use super::*;

/// Fills the kit chests (in a row by the engineer) once, and says how many kinds they hold.
const CHESTS: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface RESEARCH \
     local items={} for name,p in pairs(prototypes.item) do local n \
       if p.type=='gun' or p.type=='armor' then n=1 elseif p.type=='ammo' then n=2*p.stack_size elseif p.type=='capsule' then n=math.min(p.stack_size,20) \
       elseif p.place_as_equipment_result then n=math.min(p.stack_size,2) elseif p.type=='repair-tool' then n=10 end \
       if n and not p.hidden then items[#items+1]={name=name,n=n} end end \
     table.sort(items,function(a,b) return a.name<b.name end) storage.holds={items=items,chests={}} local c,inv \
     for _,i in ipairs(items) do local left=i.n while left>0 do \
       if not c or inv.count_empty_stacks()==0 then local k=#storage.holds.chests c=s.create_entity{name='steel-chest',position={6.5+(k%20),4.5+math.floor(k/20)},force='player'} \
         storage.holds.chests[k+1]=c inv=c.get_inventory(defines.inventory.chest) mod('memory').designate(r,c,'kit') end \
       local put=c.insert{name=i.name,count=left} if put==0 then break end left=left-put end end \
     rcon.print(#items..' kinds in '..#storage.holds.chests..' chests')";

/// One pack: plan, take, equip, what is spare, and the next plan, which is empty. (Only a pack with no room for all of it goes again,
/// for what equipping made room for: never for anything given back.)
const ONE: &str = "local r=storage.engineers[0] local e=r.entity local K=mod('kit') local kind=KIND \
     while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end r.crafts=nil r.defense={kit_on=false} \
     for _,i in ipairs({'character_main','character_guns','character_ammo','character_armor','character_trash'}) do e.get_inventory(defines.inventory[i]).clear() end \
     for _,c in ipairs(storage.holds.chests) do c.get_inventory(defines.inventory.chest).clear() end \
     do local at=1 for _,i in ipairs(storage.holds.items) do local left=i.n while left>0 and at<=#storage.holds.chests do \
       local put=storage.holds.chests[at].insert{name=i.name,count=left} if put==0 then at=at+1 else left=left-put end end end end \
     local main=e.get_main_inventory() local function wear(n) if prototypes.item[n] then e.get_inventory(defines.inventory.character_armor)[1].set_stack{name=n} end end \
     if kind=='full' then local free=main.count_empty_stacks()-12 main.insert{name='iron-plate',count=free*prototypes.item['iron-plate'].stack_size} \
     elseif kind=='othergun' then e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='shotgun'} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='shotgun-shell',count=20} \
     elseif kind=='best' then wear('power-armor-mk2') elseif kind=='worst' then wear('light-armor') \
     elseif kind=='laden' then for _,i in ipairs(storage.holds.items) do if prototypes.item[i.name].type~='armor' and main.count_empty_stacks()>20 then main.insert{name=i.name,count=i.n} end end end \
     local bad={} local taken={} local given={} local back=0 local n=0 local rounds=0 local plan=K.fetch_plan(r,nil,false) \
     while plan[1] and rounds<4 do rounds=rounds+1 local now={} \
     for _,w in ipairs(plan) do local from for _,c in ipairs(storage.holds.chests) do if c.unit_number==w.unit then from=c end end \
       if from then local got=from.remove_item{name=w.item,count=w.count} if got>0 then local put=main.insert{name=w.item,count=got} now[w.item]=true if not taken[w.item] then taken[w.item]=true n=n+1 end end end end \
     mod('defense').arm(r,{surplus=true,quiet=true,unread=true}) while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end r.crafts=nil \
     local spare=K.surplus(r,plan.feeds,plan.holds) \
     for _,x in ipairs(spare) do given[x.item]=true back=back+1 if now[x.item] then bad[#bad+1]='surplus names what was just taken: '..x.item..' x'..x.count end end \
     local hoard=K.hoard(r) \
     for _,x in ipairs(hoard) do given[x.item]=true if now[x.item] then bad[#bad+1]='hoard names what was just taken: '..x.item..' x'..x.count end end \
     for _,x in ipairs(hoard) do local left=main.remove{name=x.item,count=x.count} for _,c in ipairs(storage.holds.chests) do if left>0 then left=left-c.insert{name=x.item,count=left} end end end \
     local roomless=plan.no_room plan=K.fetch_plan(r,nil,false) \
     for _,w in ipairs(plan) do if given[w.item] or not roomless then bad[#bad+1]='the next plan asks for '..w.item..' x'..w.count..(given[w.item] and ', given back' or '') end end end \
     if plan[1] then bad[#bad+1]='still asking after '..rounds..' rounds' end \
     rcon.print(kind..': took '..n..' kinds in '..rounds..' rounds, gave back '..back..(bad[1] and ('\\nBAD '..table.concat(bad,'\\nBAD ')) or ''))";

/// A mod set's thousands of items take longer than the usual wait for one command.
async fn say(server: &Server, code: &str) -> R<String> {
    let mut rcon = server.connect_rcon().await?;
    let code = format!(
        "/sc __ai-engineer-nayfall__ {} {code}",
        super::super::super::super::util::PRELUDE
    );
    let out = rcon
        .command_patiently(&code)
        .await
        .map_err(|e| e.to_string())?;
    if out.contains("Cannot execute command") {
        return Err(out);
    }
    Ok(out)
}

pub(super) async fn scene(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    // (A mod set's run has researched everything already, a slice at a time.)
    let research = if super::modded().is_some() {
        ""
    } else {
        "e.force.research_all_technologies()"
    };
    let chests = say(server, &CHESTS.replace("RESEARCH", research)).await?;
    println!("read\tarmholds\t{}", chests.trim());
    for kind in ["empty", "full", "othergun", "best", "worst", "laden"] {
        let out = say(server, &ONE.replace("KIND", &format!("'{kind}'"))).await?;
        for line in out.trim().lines().take(12) {
            println!("read\tarmholds\t{line}");
        }
        if out.contains("BAD") {
            bad.push(format!("armholds {}", out.trim().replace('\n', "; ")));
        }
    }
    Ok(())
}

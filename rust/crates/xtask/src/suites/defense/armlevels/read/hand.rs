//! What arming does with the slots: the ones a fight holds, and a pack with no room.
use super::*;

/// A fight holds slot 1 (`job.holds`): arming leaves its gun and its rounds as they are.
pub(super) async fn held(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    let slots = modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e=r.entity e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='pistol'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=50}} \
             assert(e.insert{{name='submachine-gun'}}==1) assert(e.get_main_inventory().insert{{name='piercing-rounds-magazine',count=100}}==100) \
             r.job={{kind='clear',holds={{slot=1,ammo='firearm-magazine'}}}} mod('defense').arm(r,{{quiet=true}}) r.job=nil {SLOTS}"
        ),
    )
    .await?;
    println!("read\tarmheld\t{}", slots.trim());
    if !slots.starts_with("pistol(firearm-magazine)") {
        bad.push(format!("armheld: {}", slots.trim()));
    }
    // A fight holds a slot with no gun in it, and a gun waits in the pack with no other slot free.
    reset(server, feed).await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         g[2].set_stack{name='submachine-gun'} a[2].set_stack{name='firearm-magazine',count=50} g[3].set_stack{name='shotgun'} a[3].set_stack{name='shotgun-shell',count=50} \
         local m=e.get_main_inventory() assert(m.insert{name='rocket-launcher'}==1) m.insert{name='explosive-rocket',count=100} \
         r.job={kind='clear',holds={slot=1,ammo='firearm-magazine'}} local ok,err=pcall(mod('defense').arm,r,{quiet=true}) r.job=nil \
         rcon.print(ok and (g[1].valid_for_read and g[1].name or 'left empty') or tostring(err))",
    )
    .await?;
    println!("read\tarmheld\tno gun: {}", got.trim());
    if got.trim() != "left empty" {
        bad.push(format!("armheld, no gun in the held slot: {}", got.trim()));
    }
    Ok(())
}

/// A full pack with no room for what comes out of a slot, weaker rounds in slot 2 and better ones in the pack: they change places.
pub(super) async fn full(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    let slots = modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e=r.entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
             g[1].set_stack{{name='submachine-gun'}} a[1].set_stack{{name='piercing-rounds-magazine',count=100}} \
             g[2].set_stack{{name='pistol'}} a[2].set_stack{{name='firearm-magazine',count=100}} \
             local m=e.get_main_inventory() assert(m.insert{{name='piercing-rounds-magazine',count=50}}==50) m.insert{{name='raw-fish',count=100000}} \
             assert(m.count_empty_stacks()==0) mod('defense').arm(r,{{quiet=true}}) mod('defense').kit.fill_ammo(r,e) {SLOTS}"
        ),
    )
    .await?;
    println!("read\tarmfull\t{}", slots.trim());
    if !slots.contains("pistol(piercing-rounds-magazine)") {
        bad.push(format!("armfull: {}", slots.trim()));
    }
    Ok(())
}

/// Sixteen minutes of the kit's own passes with a kit chest and the makings of a launcher: a gun it makes is one it wears, so there
/// is one and no more. With nothing to make rockets of there is none.
pub(super) async fn made_once(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    // The magazines the arming orders take the plates rockets are made of: a launcher that was to be worn still is.
    reset(server, feed).await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         g[1].set_stack{name='submachine-gun'} a[1].set_stack{name='firearm-magazine',count=10} \
         assert(e.get_main_inventory().insert{name='rocket-launcher'}==1) e.insert{name='iron-plate',count=40} e.insert{name='explosives',count=20} \
         local before=mod('handcraft').count(e,'rocket') mod('defense').arm(r,{quiet=true}) local worn='no' \
         for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket-launcher' then worn='yes' end end \
         rcon.print(worn..', magazines queued '..tostring(e.crafting_queue_size>0)..', rockets makeable before '..tostring(before>0)..' after '..tostring(mod('handcraft').count(e,'rocket')>0))",
    )
    .await?;
    println!("read\tkitmade\tplates spent on magazines: {}", got.trim());
    if got.trim() != "yes, magazines queued true, rockets makeable before true after false" {
        bad.push(format!("kitmade plates spent: {}", got.trim()));
    }
    for (scene, third, explosives, want) in [
        ("full", true, 200, 1),
        ("free slot", false, 200, 1),
        ("no rounds", true, 0, 0),
    ] {
        reset(server, feed).await?;
        chest(server, "kit", 3.5, 0.5, "{}").await?;
        role(server, 3.5, 0.5, "kit").await?;
        let start = modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e=r.entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
                 local worn={{{{'submachine-gun','firearm-magazine'}},{{'pistol','firearm-magazine'}},{third} and {{'shotgun','shotgun-shell'}} or nil}} \
                 for i,w in ipairs(worn) do g[i].set_stack{{name=w[1]}} a[i].set_stack{{name=w[2],count=100}} end \
                 for _,n in ipairs({{'iron-plate','iron-gear-wheel','electronic-circuit'}}) do e.insert{{name=n,count=200}} end \
                 if {explosives}>0 then e.insert{{name='explosives',count={explosives}}} end \
                 r.defense={{kit_on=true}} game.speed=100 rcon.print(game.tick)"
            ),
        )
        .await?;
        let start: f64 = start.trim().parse().map_err(|_| "kitmade: no tick")?;
        server
            .until("sixteen minutes of the kit's passes", 600.0, async || {
                let now = num(server, "rcon.print(game.tick)").await?;
                Ok((now >= start + 57600.0).then_some(()))
            })
            .await?;
        let got = modl(
            server,
            "game.speed=1 local e=storage.engineers[0].entity local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] \
             local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) local worn,loaded='no',0 \
             for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket-launcher' then worn='yes' loaded=a[i].valid_for_read and a[i].count or 0 end end \
             rcon.print((e.get_item_count('rocket-launcher')+c.get_item_count('rocket-launcher'))..' launchers, '..c.get_item_count('rocket-launcher')..' in the chest, worn '..worn \
             ..', rockets '..(e.get_item_count('rocket')+c.get_item_count('rocket'))..' ('..loaded..' loaded)')",
        )
        .await?;
        println!("read\tkitmade\t{scene}: {}", got.trim());
        if !got.trim().starts_with(&format!("{want} launchers")) {
            bad.push(format!("kitmade {scene}: {}", got.trim()));
        }
    }
    Ok(())
}

/// A status says what each gun was loaded as: the priority gun's rounds gone since, it is still that. One nobody armed with says so.
pub(super) async fn said_roles(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         local function said() local t={} for _,s in ipairs(mod('defense').kit.slot_roles(e)) do t[#t+1]=s.gun..' '..s.role end return table.concat(t,', ') end \
         assert(e.insert{name='submachine-gun'}==1) assert(e.insert{name='rocket-launcher'}==1) e.insert{name='firearm-magazine',count=100} e.insert{name='rocket',count=40} \
         mod('defense').arm(r,{quiet=true}) local armed=said() e.get_main_inventory().remove{name='rocket',count=1000} \
         for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket-launcher' and a[i].valid_for_read then a[i].count=5 end end local after=said() \
         g[3].set_stack{name='shotgun'} rcon.print(armed..' / '..after..' / '..said())",
    )
    .await?;
    println!("read\tarmrole\t{}", got.trim());
    let parts: Vec<&str> = got.trim().split(" / ").collect();
    if parts.len() != 3
        || !parts[0].contains("rocket-launcher priority")
        || parts[1] != parts[0]
        || !parts[2].contains("shotgun not weighed yet")
    {
        bad.push(format!("armrole: {}", got.trim()));
    }
    // (Loaded as the area gun, plain rockets put in since: it isn't that now.)
    let plain = modl(
        server,
        "local e=storage.engineers[0].entity for _,w in pairs(storage.worn_roles[e.unit_number]) do if w.gun=='rocket-launcher' then w.role='area' end end \
         for _,s in ipairs(mod('defense').kit.slot_roles(e)) do if s.gun=='rocket-launcher' then rcon.print(s.ammo..' '..s.role) end end",
    )
    .await?;
    if plain.trim() != "rocket not weighed yet" {
        bad.push(format!(
            "armrole, plain rounds in the area gun: {}",
            plain.trim()
        ));
    }
    Ok(())
}

/// A goal saving the plates: an order makes both guns it lacks out of them, its own pass neither.
pub(super) async fn pays(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local D,C=mod('defense'),mod('crafts') \
         for _,n in ipairs({'submachine-gun','rocket-launcher'}) do e.force.recipes[n].enabled=true end \
         for _,n in ipairs({'iron-plate','copper-plate','iron-gear-wheel','electronic-circuit'}) do e.insert{name=n,count=100} end \
         e.insert{name='firearm-magazine',count=100} e.insert{name='rocket',count=40} \
         r.auto=r.auto or {} r.auto.saving_plates={goal=1,till=game.tick+36000} \
         local function said() return tostring(C.pending(r,'submachine-gun') and true or false)..' '..tostring(C.pending(r,'rocket-launcher') and true or false) end \
         D.arm(r,{surplus=true,quiet=true,unread=true}) D.kit.make_gun(r,e) local own=said() \
         D.arm_up(r,{held_only=true,quiet=true}) rcon.print(own..' / '..said()) r.auto.saving_plates=nil",
    )
    .await?;
    println!("read\tarmpays\t{}", got.trim());
    if got.trim() != "false false / true true" {
        bad.push(format!("armpays: {}", got.trim()));
    }
    Ok(())
}

/// The wait, what it says and how often it has said it.
const SEEN: &str = "local r=storage.engineers[0] local c=r.job and r.job.current local n=0 \
    for _,l in ipairs(storage.chat_log[r.id] or {}) do if l.text:find(\"^I'm waiting\") then n=n+1 end end \
    rcon.print((c and c.collect and not c.no_wait and c.said and c.describe or 'not waiting')..' / told '..n)";

/// Its own assembler is making the magazines: its upkeep takes without waiting there; an order waits and says where and for what.
/// Left waiting, for `loaded`.
pub(in super::super) async fn waits(server: &Server) -> R<()> {
    modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local x,y=e.position.x,e.position.y \
         local function put(n,dx,dy) local m=e.surface.create_entity{name=n,position={x+dx,y+dy},force=e.force} assert(m,n) return m end \
         put('small-electric-pole',6.5,2.5) put('electric-energy-interface',9,4) local m=put('assembling-machine-1',6.5,0.5) \
         m.set_recipe('firearm-magazine') m.insert{name='iron-plate',count=400} r.built=r.built or {} r.built[m.unit_number]=m storage.armwaiting=m",
    )
    .await?;
    wait_ticks(server, 60).await?;
    let plans = modl(
        server,
        "local r=storage.engineers[0] local K=mod('defense').kit r.own_view=nil storage.armwaiting.get_output_inventory().clear() \
         local function waits(order) local steps={} K.take(r,K.at_hand(r,false,order),'firearm-magazine',20,steps,'x') local n=0 for _,t in ipairs(steps) do if t.action=='collect' then n=n+1 end end return n, steps end \
         local own=waits(false) local order,steps=waits(true) mod('jobs').start(r,'arm',{steps=steps,tolerant=true,defense='arm',describe='arming myself from my chests'}) rcon.print(own..' '..order)",
    )
    .await?;
    wait_ticks(server, 60).await?;
    let waiting = modl(server, SEEN).await?;
    println!("read\tarmwaiting\t{} | {}", plans.trim(), waiting.trim());
    check!(
        "defense/armwaiting",
        plans.trim() == "0 1"
            && waiting.starts_with("waiting at the assembling-machine-1")
            && waiting.trim().ends_with("/ told 1"),
        "upkeep doesn't wait, an order does and says so: {plans} | {waiting}"
    );
    Ok(())
}

/// The save of that, loaded: it waits on and has not said it again. Turned into what an older save holds, with another such arming
/// standing behind it, the migration makes both armings of the new kind: it waits on, an enemy near ends it, and the kind\'s own end runs.
pub(in super::super) async fn loaded(server: &Server) -> R<()> {
    wait_ticks(server, 120).await?;
    let on = modl(server, SEEN).await?;
    // (The second arming is there for the migration alone and goes in the same call: a job waiting behind an arming ends its wait.)
    let kinds = modl(server, "local r=storage.engineers[0] r.job.kind='steps' r.job.then_job={kind='steps',defense='arm',describe='an arming behind it',steps={}} r.defense.arm_done=nil mod('arm').migrate() local k=tostring(r.job.kind)..' '..tostring(r.job.then_job.kind) r.job.then_job=nil rcon.print(k)").await?;
    wait_ticks(server, 60).await?;
    let moved = modl(server, SEEN).await?;
    modl(server, "local e=storage.engineers[0].entity assert(e.surface.create_entity{name='small-biter',position={e.position.x+25,e.position.y},force='enemy'}) rcon.print(1)").await?;
    wait_ticks(server, 10).await?;
    let after = modl(server, SEEN).await?;
    let ended = modl(server, "local r=storage.engineers[0] rcon.print(tostring(r.job==nil)..' '..tostring(r.defense.arm_done~=nil))").await?;
    println!(
        "read\tarmwaiting\tloaded: {} | {} | {} | {} | ended {}",
        on.trim(),
        kinds.trim(),
        moved.trim(),
        after.trim(),
        ended.trim()
    );
    check!(
        "defense/armwaiting",
        on.starts_with("waiting at the assembling-machine-1")
            && on.trim().ends_with("/ told 1")
            && kinds.trim() == "arm arm"
            && moved.starts_with("waiting at the assembling-machine-1")
            && after.trim() == "not waiting / told 1"
            && ended.trim() == "true true",
        "the wait goes on after a load and a migration, told once, and still ends by the arming's kind: {on} | {kinds} | {moved} | {after} | {ended}"
    );
    Ok(())
}

/// Rounds left in the slot of a gun that is gone: they come out, and a gun of another kind goes in.
pub(super) async fn stray(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    let slots = modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e=r.entity e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
             local ammo=e.get_inventory(defines.inventory.character_ammo) ammo[1].set_stack{{name='firearm-magazine',count=50}} \
             for i=2,3 do assert(ammo[i].set_stack{{name='firearm-magazine',count=5}}) end \
             local main=e.get_main_inventory() assert(main.insert{{name='rocket-launcher'}}==1) assert(main.insert{{name='rocket',count=20}}==20) \
             mod('defense').arm(r,{{quiet=true}}) {SLOTS}"
        ),
    )
    .await?;
    println!("read\tarmstray\t{}", slots.trim());
    if !slots.contains("rocket-launcher(rocket)") {
        bad.push(format!("armstray: {}", slots.trim()));
    }
    Ok(())
}

/// No gun and nothing in the pack; the plates lie in its chest: they are fetched, and the gun and its rounds made and worn.
pub(super) async fn parts(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "lv",
        10.5,
        0.5,
        "{{'iron-plate',80},{'copper-plate',5}}",
    )
    .await?;
    role(server, 10.5, 0.5, "kit").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    let slots = settled(server).await?;
    println!("read\tarmparts\t{slots} | {}", answer["note"]);
    if !slots.contains("submachine-gun(firearm-magazine)") {
        bad.push(format!("armparts: {slots} | {answer}"));
    }
    // A gun whose rounds take a fluid: said, nothing fetched or made for it by hand.
    reset(server, feed).await?;
    modl(server, "storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='flamethrower'} rcon.print(1)").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    let slots = settled(server).await?;
    println!("read\tarmparts\tfluid: {slots} | {}", answer["missing"]);
    if !slots.contains("flamethrower(empty)")
        || !answer["missing"].to_string().contains("flamethrower-ammo")
    {
        bad.push(format!("armparts fluid: {slots} | {answer}"));
    }
    // A queue far longer than the two minutes: nothing is waited for behind it.
    reset(server, feed).await?;
    give(server, "{{'iron-plate',4000},{'copper-plate',5}}").await?;
    modl(server, "local r=storage.engineers[0] assert(r.entity.begin_crafting{recipe='iron-gear-wheel',count=1500}>0) rcon.print(1)").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    let arming = modl(
        server,
        "rcon.print(tostring(mod('jobs').arming(storage.engineers[0])~=nil))",
    )
    .await?;
    println!(
        "read\tarmparts\tqueued: arming {} | {}",
        arming.trim(),
        answer["missing"]
    );
    modl(server, "local e=storage.engineers[0].entity while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000000} end rcon.print(1)").await?;
    if arming.trim() != "false"
        || !answer["missing"]
            .to_string()
            .contains("after what I'm crafting now")
    {
        bad.push(format!("armparts queued: arming {arming} | {answer}"));
    }
    Ok(())
}

/// The slots once it has no arming left and nothing in its hands' queue.
async fn settled(server: &Server) -> R<String> {
    server.lua("game.speed=10 rcon.print(1)").await?;
    let _ = server
        .until("the arming done", 40.0, async || {
            let busy = modl(server, "local r=storage.engineers[0] rcon.print(tostring(mod('jobs').arming(r)~=nil or r.entity.crafting_queue_size>0))").await?;
            Ok((busy.trim() == "false").then_some(()))
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(modl(server, SLOTS).await?.trim().to_string())
}

/// A rifle whose rounds fly past what is near, as a mod's may (suite gear's fixture has the same kind of round).
pub(in super::super) fn long_rifle() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"long-rifle-fixture","version":"0.0.1","title":"a rifle whose rounds fly past","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local category = table.deepcopy(data.raw["ammo-category"].rocket)
category.name = "aie-long"
local past = table.deepcopy(data.raw.projectile["shotgun-pellet"])
past.name, past.collision_box, past.acceleration, past.hit_at_collision_position = "aie-past", {{-0.5, -1}, {0.5, 1}}, -0.018, nil
past.action = {type = "direct", action_delivery = {type = "instant", target_effects = {{type = "damage", damage = {amount = 10, type = "physical"}}}}}
local rounds = table.deepcopy(data.raw.ammo["firearm-magazine"])
rounds.name, rounds.ammo_category = "aie-long-magazine", "aie-long"
rounds.ammo_type = {target_type = "direction", action = {type = "direct",
  action_delivery = {type = "projectile", projectile = "aie-past", starting_speed = 1, max_range = 40}}}
local gun = table.deepcopy(data.raw.gun["submachine-gun"])
gun.name, gun.attack_parameters.ammo_category, gun.attack_parameters.ammo_categories = "aie-long-rifle", "aie-long", nil
data:extend{category, past, rounds, gun}
"#;
    (
        "long-rifle-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// The long rifle in the first slot, a shotgun with no shells beside it, and "arm yourself": the shells are fetched, or made, before it
/// is ready; with neither it says which it lacks; with enemies coming it doesn't stand there making them.
pub(in super::super) async fn fed(server: &Server, feed: &mut Feed) -> R<()> {
    const SCENE: &str = "local e=storage.engineers[0].entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
        g[1].set_stack{name='aie-long-rifle'} a[1].set_stack{name='aie-long-magazine',count=100} g[2].set_stack{name='shotgun'} rcon.print(1)";
    const PLATES: &str = "{{'iron-plate',60},{'copper-plate',60}}";
    let mut bad = Vec::new();
    for scene in ["chest", "plates", "none", "coming"] {
        reset(server, feed).await?;
        modl(server, SCENE).await?;
        match scene {
            "chest" => {
                chest(server, "lv", 10.5, 0.5, "{{'shotgun-shell',40}}").await?;
                role(server, 10.5, 0.5, "kit").await?;
            }
            "plates" | "coming" => give(server, PLATES).await?,
            _ => {}
        }
        let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
        if scene == "coming" {
            wait_ticks(server, 60).await?;
            modl(server, "local e=storage.engineers[0].entity assert(e.surface.create_entity{name='small-biter',position={e.position.x+25,e.position.y},force='enemy'}) rcon.print(1)").await?;
            wait_ticks(server, 30).await?;
            let arming = modl(
                server,
                "rcon.print(tostring(mod('jobs').arming(storage.engineers[0])~=nil))",
            )
            .await?;
            println!("read\tarmfed\tcoming: still arming {}", arming.trim());
            if arming.trim() != "false" {
                bad.push("coming: still arming with a biter near".to_string());
            }
            continue;
        }
        let slots = settled(server).await?;
        println!("read\tarmfed\t{scene}: {slots} | {}", answer["missing"]);
        let right = if scene == "none" {
            answer["missing"].to_string().contains("shotgun-shell")
        } else {
            slots.contains("shotgun(shotgun-shell)")
        };
        if !right {
            bad.push(format!("{scene}: {slots} | {answer}"));
        }
    }
    check!("defense/armfed", bad.is_empty(), "{}", bad.join("; "));
    Ok(())
}

/// No gun, the parts for one in the pack, the kit off: where the made gun ends up.
pub(super) async fn made(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(server, "{{'iron-plate',80},{'copper-plate',5}}").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let empty = server
        .until("armmade: the craft done", 60.0, async || {
            let n = num(server, &format!("rcon.print({E}.crafting_queue_size)")).await?;
            Ok((n == 0.0).then_some(()))
        })
        .await;
    wait_ticks(server, 600).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let slots = modl(server, SLOTS).await?;
    let packed = num(
        server,
        &format!("rcon.print({E}.get_main_inventory().get_item_count('submachine-gun'))"),
    )
    .await?;
    println!(
        "read\tarmmade\tnote {}\tqueue_empty {}\tslots {}\tgun_in_pack {packed}",
        answer["note"],
        empty.is_ok(),
        slots.trim()
    );
    if !slots.contains("submachine-gun(firearm-magazine)") {
        bad.push(format!("armmade: {} | {}", slots.trim(), answer["note"]));
    }
    Ok(())
}

/// What an arming takes beside its main gun, and what it says it can't.
pub(super) async fn beside(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    if wanted("armorder") {
        order(server, feed, bad).await?;
    }
    if wanted("armsecond") {
        second(server, feed, bad).await?;
    }
    if wanted("armfluid") {
        fluid(server, feed, bad).await?;
    }
    Ok(())
}

/// Modular armor on, and `items` in the pack.
async fn armored(server: &Server, items: &str) -> R<()> {
    server
        .lua(&format!(
            "{E}.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} rcon.print(1)"
        ))
        .await?;
    give(server, items).await
}

/// Until the arming's job and every craft, one that waits included, are done.
async fn crafted(server: &Server, feed: &mut Feed, what: &str) -> R<()> {
    idle(server, feed, what).await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    server
        .until(what, 90.0, async || {
            let left = modl(
                server,
                "local r=storage.engineers[0] rcon.print(r.entity.crafting_queue_size+#(r.crafts and r.crafts.list or {}))",
            )
            .await?;
            Ok((left.trim() == "0").then_some(()))
        })
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

/// Arming beside an order that waits its turn: the second gun it makes takes nothing of what that order needs.
async fn order(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    armored(server, "{{'iron-plate',70},{'copper-plate',80},{'electronic-circuit',10},{'rocket',40},{'firearm-magazine',100}}").await?;
    tool(
        feed,
        "craft",
        json!({"recipe": "copper-cable", "count": 60}),
    )
    .await?;
    tool(feed, "craft", json!({"recipe": "iron-chest", "count": 5})).await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    crafted(server, feed, "armorder").await?;
    let got = super::held(server, "iron-chest").await?;
    println!("read\tarmorder\t{got} chests");
    if got != 5.0 {
        bad.push(format!("armorder: {got} chests of the 5 that waited"));
    }
    Ok(())
}

/// A second gun is made only when its rounds are held: an arming makes rounds for one gun. (The launcher it holds is the better one, so
/// the submachine gun is that second gun.)
async fn second(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    armored(server, "{{'rocket-launcher',1},{'rocket',40},{'iron-plate',100},{'iron-gear-wheel',100},{'electronic-circuit',100},{'copper-plate',100}}").await?;
    for (rounds, want) in [(0, 0.0), (100, 1.0)] {
        if rounds > 0 {
            give(server, "{{'firearm-magazine',100}}").await?;
        }
        tool(feed, "defense", json!({"action": "arm"})).await?;
        crafted(server, feed, "armsecond").await?;
        let got = super::held(server, "submachine-gun").await?;
        println!("read\tarmsecond\t{rounds} magazines held: {got} submachine guns");
        if got != want {
            bad.push(format!(
                "armsecond, {rounds} magazines held: {got} submachine guns, not {want}"
            ));
        }
    }
    Ok(())
}

/// Told to arm with a flamethrower and nothing for it, whose ammo takes a fluid: the rest is put on, and the ammo told as what it is.
async fn fluid(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(server, "{{'flamethrower',1},{'heavy-armor',1}}").await?;
    let said = match tool(feed, "defense", json!({"action": "arm"})).await {
        Ok(v) => v.to_string(),
        Err(e) => e,
    };
    idle(server, feed, "armfluid").await?;
    let said = format!("{said} {}", ends(feed));
    let worn = num(server, &format!("rcon.print({E}.get_inventory(defines.inventory.character_armor).get_item_count('heavy-armor'))")).await?;
    println!("read\tarmfluid\tarmor on {worn}");
    if worn != 1.0 || !said.contains("crude-oil (a fluid") {
        bad.push(format!("armfluid: armor on {worn}: {said}"));
    }
    Ok(())
}

pub(super) const NO_TANKS: &str = "for _,k in ipairs({'lv_t1','lv_t2'}) do if storage[k] and storage[k].valid then storage[k].set_driver(nil) storage[k].destroy() end end rcon.print(1)";

/// The tank of the two it gets into, within a minute of the game's time.
pub(super) async fn seat(server: &Server) -> R<Result<&'static str, String>> {
    // (The handles are the scenario's: the mod is asked for the unit number.)
    let first = num(server, "rcon.print(storage.lv_t1.unit_number)").await?;
    Ok(server
        .until("armtwo: in a tank", 60.0, async || {
            let n = modl(
                server,
                "local v=storage.engineers[0].entity.vehicle rcon.print(v and v.unit_number or 0)",
            )
            .await?;
            let n: f64 = n.trim().parse().map_err(|e| format!("armtwo: {e}: {n}"))?;
            Ok((n > 0.0).then_some(if n == first {
                "the first tank"
            } else {
                "the second tank"
            }))
        })
        .await)
}

/// Two tanks and a clear: the one it fights from (`sat`) is the one that got the grid pieces (`grids`: "n and m", the first's first).
pub(super) fn fitted(what: &str, sat: Option<&str>, grids: &str, bad: &mut Vec<String>) {
    let pieces: Vec<&str> = grids.trim().split(" and ").collect();
    let of_it = sat.map(|tank| pieces[usize::from(tank != "the first tank")]);
    if of_it.is_none_or(|n| n == "0") {
        bad.push(format!(
            "{what}: fought from {sat:?}, grid pieces {pieces:?}"
        ));
    }
}

/// Two tanks with no rounds; the gun, the magazines and the grid's pieces lie in the kit chest: the clear has to fetch first, and
/// the tank it then fights from is the one fitted.
pub(super) async fn two_fetch(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    server
        .lua("local s=game.surfaces[1] for k,y in pairs{lv_t1=-3.5,lv_t2=3.5} do local t=assert(s.create_entity{name='tank',position={4,y},force='player'}) \
              t.insert{name='solid-fuel',count=50} storage[k]=t end rcon.print(1)")
        .await?;
    chest(
        server,
        "lv",
        30.5,
        0.5,
        "{{'submachine-gun',1},{'firearm-magazine',200},{'fission-reactor-equipment',1},{'energy-shield-mk2-equipment',2},\
         {'battery-mk2-equipment',1},{'personal-laser-defense-equipment',1}}",
    )
    .await?;
    role(server, 30.5, 0.5, "kit").await?;
    server
        .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,90},force='enemy'}) rcon.print(1)")
        .await?;
    let cleared = feed.game.tool("clear", json!({"x": 0, "y": 90})).await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    let sat = seat(server).await?;
    let grids = server
        .lua("rcon.print(#storage.lv_t1.grid.equipment..' and '..#storage.lv_t2.grid.equipment)")
        .await?;
    fitted("armtwo fetch", sat.as_ref().ok().copied(), &grids, bad);
    println!(
        "read\tarmtwo\tfetch\tin {}\tgrid pieces {}\tanswer {}",
        sat.unwrap_or("none"),
        grids.trim(),
        if cleared.ok {
            cleared.result.to_string()
        } else {
            cleared.error
        }
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.game.tool("stop", json!({})).await?;
    server.lua(NO_TANKS).await?;
    Ok(())
}

// The engineer's own assembler at 8.5,0.5 set to `recipe`, on a network that gives `power` J a tick.
const PLANT: &str = "local r=storage.engineers[0] local s=r.entity.surface \
        local function put(name,x,y) return assert(s.create_entity{name=name,position={x,y},force='player'},name) end \
        put('substation',9,4) local p=put('electric-energy-interface',13,4) p.power_usage=0 p.electric_buffer_size=POWER p.power_production=POWER \
        local m=put('assembling-machine-1',8.5,0.5) m.set_recipe('RECIPE') r.built=r.built or {} r.built[m.unit_number]=m storage.brings_at=m rcon.print(1)";
const CLEAR: &str = "for _,x in pairs(game.surfaces[1].find_entities_filtered{area={{-4,-4},{16,12}},type={'assembling-machine','inserter','electric-pole','electric-energy-interface','car'}}) do x.destroy() end rcon.print(1)";

/// What an arming counts on from a machine that is making a thing: one in a brownout gives at the speed its power allows, and an
/// assembler between crafts with its next on the way is waited at. `CASE=armbrings`.
pub(super) async fn brings(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let plant = |recipe: &str, power: u32| {
        PLANT
            .replace("RECIPE", recipe)
            .replace("POWER", &power.to_string())
    };

    // A brownout: 500 J a tick for an assembler that draws 1292.
    reset(server, feed).await?;
    modl(server, &plant("iron-gear-wheel", 500)).await?;
    modl(
        server,
        "assert(storage.brings_at.insert{name='iron-plate',count=200}>0) rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 120).await?;
    let read = modl(server, "local m=storage.brings_at local f=m.electric_network.parent_network.flow_last_tick \
        storage.brings_made=m.products_finished \
        rcon.print(mod('jobs_machines').brings_by(m,'iron-gear-wheel',1000,game.tick+1200)..' '..m.products_finished..' '..string.format('%.2f',f.consumption_satisfaction))").await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    wait_ticks(server, 1200).await?;
    let made = modl(
        server,
        "rcon.print(storage.brings_at.products_finished-storage.brings_made)",
    )
    .await?;
    let made: f64 = made.trim().parse().unwrap_or(-1.0);
    server.lua("game.speed=1 rcon.print(1)").await?;
    let counted: f64 = read
        .split(' ')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1.0);
    println!(
        "read\tarmbrings\tbrownout: counted {read} (count, made before, satisfaction), made {made} in 1200 ticks and a few"
    );
    // (What it counts on is there by then, and it isn't much less than what comes.)
    if !(counted >= 1.0 && counted <= made && counted >= made - 2.0) {
        bad.push(format!(
            "armbrings brownout: counted {counted} of {made} made"
        ));
    }
    modl(server, CLEAR).await?;

    // Between crafts: its plates are in an arm's hand. An arming with a gun and no rounds waits there.
    reset(server, feed).await?;
    modl(server, &plant("firearm-magazine", 5000)).await?;
    modl(server, "local s=game.surfaces[1] local i=assert(s.create_entity{name='inserter',position={6.5,0.5},direction=defines.direction.west,force='player'}) \
        i.disabled_by_script=true assert(i.held_stack.set_stack{name='iron-plate',count=1}) storage.brings_arm=i \
        storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    // (A still arm has no `drop_target`: the mod finds what feeds a machine by where its arms put down.)
    let drop = modl(server, "local m=storage.brings_at local fed=false for _,a in ipairs((mod('feeders').giving(m,m.force))) do fed=fed or a==storage.brings_arm end rcon.print(tostring(fed))").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 180).await?;
    let waiting = modl(
        server,
        "rcon.print(tostring(mod('jobs').arming(storage.engineers[0])~=nil))",
    )
    .await?;
    modl(server, "storage.brings_arm.held_stack.clear() assert(storage.brings_at.insert{name='iron-plate',count=4}==4) rcon.print(1)").await?;
    let slots = settled(server).await?;
    println!(
        "read\tarmbrings\tbetween: arm feeds it {}, arming {}, {slots} | {}",
        drop.trim(),
        waiting.trim(),
        answer["missing"]
    );
    if drop.trim() != "true" || !slots.contains("submachine-gun(firearm-magazine)") {
        bad.push(format!("armbrings between: {slots} | {answer}"));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// Better rounds being made don't crowd out the ready ones for a turret or a vehicle: those are fetched as if none were being made, so
/// a wait cut short never leaves less. `CASE=armready`.
pub(super) async fn ready(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for scene in ["turret", "vehicle"] {
        reset(server, feed).await?;
        modl(
            server,
            &PLANT
                .replace("RECIPE", "piercing-rounds-magazine")
                .replace("POWER", "100000")
                .replace("assembling-machine-1", "assembling-machine-3"),
        )
        .await?;
        modl(server, "local m=storage.brings_at for _,i in ipairs(m.get_recipe().ingredients) do assert(m.insert{name=i.name,count=i.amount*30}>0) end rcon.print(1)").await?;
        chest(server, "lv", -10.5, 0.5, "{{'firearm-magazine',800}}").await?;
        role(server, -10.5, 0.5, "kit").await?;
        if scene == "turret" {
            give(server, "{{'gun-turret',8}}").await?;
        } else {
            modl(server, "assert(game.surfaces[1].create_entity{name='tank',position={0.5,8.5},force='player'}) rcon.print(1)").await?;
        }
        wait_ticks(server, 60).await?;
        let got = modl(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end \
            local plain,better=0,0 for _,w in ipairs(mod('kit').fetch_plan(r)) do if w.item=='firearm-magazine' then plain=plain+w.count elseif w.item=='piercing-rounds-magazine' then better=better+w.count end end \
            local t=mod('kit').targets(r) rcon.print(plain..' '..better..' '..(t.turrets*t.turret_ammo))").await?;
        let n: Vec<f64> = got
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        println!(
            "read\tarmready\t{scene}: plain, better, turrets' want: {}",
            got.trim()
        );
        // (All that a turret set takes, or the twenty a vehicle's gun is given, in ready rounds; and the better ones being made too.)
        let want = if scene == "turret" {
            n.get(2).copied().unwrap_or(-1.0)
        } else {
            20.0
        };
        if n.len() != 3 || n[0] < want || n[1] < 1.0 {
            bad.push(format!("armready {scene}: {}", got.trim()));
        }
        modl(server, CLEAR).await?;
    }
    Ok(())
}

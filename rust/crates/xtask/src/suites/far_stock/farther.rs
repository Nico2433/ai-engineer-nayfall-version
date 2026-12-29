//! An order goes far when it is worth it: after everything near, and it says where before it leaves.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check};
use std::time::Duration;

// (Its own chest 300 tiles west with `n` belts, and another engineer of its owner's to hand them to.)
pub(super) fn far_belts(n: u32) -> String {
    format!(
        "{FIELD}s.request_to_generate_chunks({{-300,0}},2) s.force_generate_chunk_requests() \
         if not storage.engineers[771] then mod('engineer').create(0,s,f,{{x=2,y=20}},{{1,1,1}},'Listed',771) end \
         storage.engineers[771].entity.clear_items_inside() \
         local c=put('steel-chest',-300.5,0.5) c.insert{{name='transport-belt',count={n}}} mod('built').add(rec,c) storage.farther=c rcon.print(1)"
    )
}

/// Gives `n` belts to the other engineer: every sentence the job had, and how it ended (what the other holds, what the chest still has).
pub(super) async fn give(server: &Server, n: u32) -> R<(Vec<String>, String)> {
    server
        .lua(&format!("__ai-engineer-nayfall__ local ok,err=pcall(mod('jobs').start,storage.engineers[0],'give',{{item='transport-belt',count={n},engineer=771}}) rcon.print(ok and 1 or tostring(err))"))
        .await?;
    finish(server).await
}

/// The same, set aside once it is 60 tiles out and taken up again at once: a fight, an evade, an order in between.
async fn give_cut(server: &Server, n: u32) -> R<(Vec<String>, String)> {
    server
        .lua(&format!("__ai-engineer-nayfall__ mod('jobs').start(storage.engineers[0],'give',{{item='transport-belt',count={n},engineer=771}}) rcon.print(1)"))
        .await?;
    let mut cut = String::new();
    for _ in 0..600 {
        cut = server
            .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] local j=rec.job if j and rec.entity.position.x<-60 then rec.job=nil j.waits_from=game.tick mod('engineer').halt(rec) mod('jobs').resume(rec,j) rcon.print('cut') else rcon.print(j and j.describe or 'over') end")
            .await?
            .trim()
            .to_string();
        if cut == "cut" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    check!(
        "far-stock/farther",
        cut == "cut",
        "it is cut on its way: {cut}"
    );
    finish(server).await
}

async fn finish(server: &Server) -> R<(Vec<String>, String)> {
    let mut said: Vec<String> = vec![];
    for _ in 0..600 {
        let now = server
            .lua("__ai-engineer-nayfall__ local j=storage.engineers[0].job rcon.print(j and j.describe or 'over')")
            .await?
            .trim()
            .to_string();
        if now == "over" {
            let left = server
                .lua("__ai-engineer-nayfall__ rcon.print(storage.engineers[771].entity.get_item_count('transport-belt')..' '..storage.farther.get_item_count('transport-belt'))")
                .await?;
            return Ok((said, left.trim().to_string()));
        }
        if said.last() != Some(&now) {
            said.push(now);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(format!(
        "[far-stock/farther] the order doesn't end: {said:?}"
    ))
}

// (How often the way is judged.)
const COUNTED: &str = "settings.global['ai-engineer-use-force-production']={value=false} local S,C=mod('supply'),mod('calm') local walk,n=C.walk,0 C.walk=function(...) n=n+1 return walk(...) end";
const TOLD: &str = "C.walk=walk rcon.print(n)";

pub(super) async fn cases(server: &Server) -> R<()> {
    server.lua(&far_belts(20)).await?;
    wait_ticks(server, 300).await?;
    let (said, left) = give(server, 5).await?;
    check!(
        "far-stock/farther",
        said.iter()
            .any(|s| s.contains("tiles to (-30") && s.contains("transport-belt")),
        "it says where it goes and how far: {said:?}"
    );
    check!(
        "far-stock/farther",
        left == "5 15",
        "it goes to its chest 300 off and hands over five: {left} {said:?}"
    );
    // (The far chest holds only a part: the rest is made of what is in the pack, or said to be missing.)
    for (plates, want, label) in [
        (true, "25 0", "brings the 20 and makes the 5"),
        (false, "20 0", "brings the 20 and names the 5"),
    ] {
        server.lua(&far_belts(20)).await?;
        if plates {
            server
                .lua("__ai-engineer-nayfall__ storage.engineers[0].entity.insert{name='iron-plate',count=30} rcon.print(1)")
                .await?;
        }
        wait_ticks(server, 300).await?;
        let (said, left) = give(server, 25).await?;
        let result = server
            .lua("__ai-engineer-nayfall__ local r for _,v in ipairs(storage.events) do if v.kind=='job_done' or v.kind=='job_failed' then r=v.data end end rcon.print(helpers.table_to_json(r or {}))")
            .await?;
        println!("farther part: {left} {}", result.trim());
        check!(
            "far-stock/farther",
            said.iter().any(|s| s.contains("tiles to (-30")) && left == want,
            "a far chest with a part: it {label}: {left} {said:?} {result}"
        );
        check!(
            "far-stock/farther",
            plates || result.contains("25"),
            "it names what is missing: {result}"
        );
    }
    // (A far chest whose way is sure death isn't walked to: its own, and the force's.)
    for (label, chest) in [
        (
            "its own",
            "local c=put('steel-chest',-300.5,0.5) c.insert{name='transport-belt',count=20} mod('built').add(rec,c) storage.farther=c",
        ),
        (
            "the force's",
            "storage.farther=fed(-300.5,0.5,'transport-belt',20)",
        ),
    ] {
        server
            .lua(&format!(
                "{FIELD}storage.engineers[771].entity.clear_items_inside() s.request_to_generate_chunks({{-300,0}},2) s.force_generate_chunk_requests() s.peaceful_mode=false \
                 {chest} for i=0,29 do s.create_entity{{name='behemoth-biter',position={{-280+(i%6)*2,-8+math.floor(i/6)*4}},force='enemy'}} end rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 300).await?;
        let (said, left) = give(server, 5).await?;
        let at = server
            .lua("__ai-engineer-nayfall__ local e=storage.engineers[0].entity rcon.print(e and e.valid and e.position.x or 'dead')")
            .await?;
        server
            .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end game.surfaces[1].peaceful_mode=true rcon.print(1)")
            .await?;
        println!("farther death, {label}: {left} at {} {said:?}", at.trim());
        check!(
            "far-stock/farther",
            left == "0 20" && !said.iter().any(|s| s.contains("tiles to")),
            "{label} far chest behind sure death isn't walked to: {left} {said:?}"
        );
        // (It is the biters that keep it: with them gone the same chest is gone to.)
        wait_ticks(server, 300).await?;
        let (said, left) = give(server, 5).await?;
        check!(
            "far-stock/farther",
            left == "5 15" && said.iter().any(|s| s.contains("tiles to (-30")),
            "{label} far chest is gone to with the biters gone: {left} {said:?}"
        );
    }
    // (Cut on its way to a far chest, it goes back to it: its own, the force's, and the kit chest.)
    for (label, chest) in [
        (
            "its own",
            "local c=put('steel-chest',-300.5,0.5) c.insert{name='transport-belt',count=20} mod('built').add(rec,c) storage.farther=c",
        ),
        (
            "the force's",
            "storage.farther=fed(-300.5,0.5,'transport-belt',20)",
        ),
        (
            "the kit chest",
            "local c=put('steel-chest',-300.5,0.5) c.insert{name='transport-belt',count=20} mod('memory').designate(rec,c,'kit') storage.farther=c",
        ),
    ] {
        server
            .lua(&format!(
                "{FIELD}storage.engineers[771].entity.clear_items_inside() s.request_to_generate_chunks({{-300,0}},2) s.force_generate_chunk_requests() {chest} rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 300).await?;
        let (said, left) = give_cut(server, 5).await?;
        let result = server
            .lua("__ai-engineer-nayfall__ local r for _,v in ipairs(storage.events) do if v.kind=='job_done' or v.kind=='job_failed' then r=v.data end end rcon.print(helpers.table_to_json(r or {}))")
            .await?;
        println!("farther cut, {label}: {left} {}", result.trim());
        check!(
            "far-stock/farther",
            left.starts_with("5 ")
                && (label != "the kit chest" || result.contains("from the kit chest")),
            "{label}: cut on the way, it goes back for them: {left} {said:?} {result}"
        );
    }
    // (What a hand makes now isn't walked far for, unless it is much of it.)
    for (item, n, lies, plates, walks) in [
        ("iron-gear-wheel", 1, 100, 30, false),
        ("transport-belt", 200, 200, 400, true),
    ] {
        server
            .lua(&format!(
                "{FIELD}storage.engineers[771].entity.clear_items_inside() s.request_to_generate_chunks({{-300,0}},2) s.force_generate_chunk_requests() \
                 local c=put('steel-chest',-300.5,0.5) c.insert{{name='{item}',count={lies}}} mod('built').add(rec,c) storage.farther=c e.insert{{name='iron-plate',count={plates}}} rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 300).await?;
        server
            .lua(&format!("__ai-engineer-nayfall__ mod('jobs').start(storage.engineers[0],'give',{{item='{item}',count={n},engineer=771}}) rcon.print(1)"))
            .await?;
        let (said, _) = finish(server).await?;
        let got = server
            .lua(&format!("__ai-engineer-nayfall__ rcon.print(storage.engineers[771].entity.get_item_count('{item}')..' '..storage.farther.get_item_count('{item}'))"))
            .await?;
        let want = format!("{n} {}", if walks { lies - n } else { lies });
        println!("farther by hand, {n} {item}: {} {said:?}", got.trim());
        check!(
            "far-stock/farther",
            got.trim() == want && said.iter().any(|s| s.contains("tiles to")) == walks,
            "{n} {item} with plates in the pack: walks {walks}: {got} {said:?}"
        );
    }
    // (A way is judged once: two things lie in one far chest.)
    let walks = server
        .lua(&format!(
            "{FIELD}s.request_to_generate_chunks({{-300,0}},2) s.force_generate_chunk_requests() \
             local c=put('steel-chest',-300.5,0.5) c.insert{{name='transport-belt',count=20}} c.insert{{name='iron-plate',count=200}} mod('built').add(rec,c) {COUNTED} \
             S.where(rec,{{item='transport-belt',need=5,row='order'}}) S.where(rec,{{item='iron-plate',need=100,row='order'}}) {TOLD}"
        ))
        .await?;
    println!("cost two items in one chest: {}", walks.trim());
    check!(
        "far-stock/farther",
        walks.trim() == "1",
        "two things in one far chest are one way, judged once: {walks}"
    );
    // (Twenty far chests behind sure death: no more than four are judged.)
    let walks = server
        .lua(&format!(
            "{FIELD}s.request_to_generate_chunks({{-300,0}},3) s.force_generate_chunk_requests() s.peaceful_mode=false \
             for i=0,19 do local c=put('steel-chest',-300.5,0.5+2*i) c.insert{{name='transport-belt',count=20}} mod('built').add(rec,c) end \
             for i=0,29 do s.create_entity{{name='behemoth-biter',position={{-285+(i%3)*2,-8+math.floor(i/3)*6}},force='enemy'}} end {COUNTED} \
             S.where(rec,{{item='transport-belt',need=5,row='order'}}) for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end s.peaceful_mode=true {TOLD}"
        ))
        .await?;
    println!("cost twenty dead chests: {}", walks.trim());
    check!(
        "far-stock/farther",
        walks
            .trim()
            .parse::<u32>()
            .is_ok_and(|n| (1..=4).contains(&n)),
        "after four dead ways it looks no farther: {walks} judged"
    );
    outpost(server).await
}

/// Four chests in one overrun outpost hide no other chest of the item; and a walk an older save kept, its `asker` a player's number, goes on.
async fn outpost(server: &Server) -> R<()> {
    let mut wrong = vec![];
    // (What the safe chest, 190 tiles the other way, holds; what each of the four holds; how it ends.)
    for (safe, each, want) in [(20, 20, "5 15"), (2, 1, "2 0")] {
        server
            .lua(&format!(
                "{FIELD}storage.engineers[771].entity.clear_items_inside() for _,x in ipairs({{-150,190}}) do s.request_to_generate_chunks({{x,0}},2) end s.force_generate_chunk_requests() s.peaceful_mode=false \
                 local c=put('steel-chest',190.5,0.5) c.insert{{name='transport-belt',count={safe}}} mod('built').add(rec,c) storage.farther=c \
                 for i=0,3 do local d=put('steel-chest',-150.5,0.5+i) d.insert{{name='transport-belt',count={each}}} mod('built').add(rec,d) end \
                 for i=0,29 do s.create_entity{{name='behemoth-biter',position={{-140+(i%6)*2,-8+math.floor(i/6)*4}},force='enemy'}} end rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 300).await?;
        let (said, left) = give(server, 5).await?;
        server
            .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end game.surfaces[1].peaceful_mode=true rcon.print(1)")
            .await?;
        println!("farther outpost, {safe} safe: {left} {said:?}");
        if left != want {
            wrong.push(format!(
                "{safe} in the safe chest beside four dead ones: {left}, not {want} {said:?}"
            ));
        }
    }
    server
        .lua(&format!(
            "{FIELD}local m=put('assembling-machine-1',30,0) mod('built').add(rec,m) mod('jobs').start(rec,'walk',{{base=true}}) rec.job.asker=1 rcon.print(1)"
        ))
        .await?;
    // (Till the walk is over, however far the base it finds: what is judged is that it goes on and arrives.)
    let mut ended = String::new();
    for _ in 0..120 {
        wait_ticks(server, 60).await?;
        ended = server
            .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] local r for _,v in ipairs(storage.events) do if v.kind=='job_done' or v.kind=='job_failed' then r=v.kind..' '..helpers.table_to_json(v.data) end end rcon.print(r or ('none: '..serpent.line({rec.job and rec.job.describe, rec.job and rec.job.target, rec.entity.position})))")
            .await?;
        if !ended.starts_with("none") {
            break;
        }
    }
    println!("farther old asker: {}", ended.trim());
    if !ended.starts_with("job_done") {
        wrong.push(format!(
            "an old walk to the base with asker = 1: {}",
            ended.trim()
        ));
    }
    check!("far-stock/farther", wrong.is_empty(), "{wrong:#?}");
    Ok(())
}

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

//! What the model is told of each event: the mod sends facts, the sentence is made here.
use super::*;

pub(super) fn describe_event(item: &PollItem) -> String {
    let data = if item.data.is_null() {
        json!({})
    } else {
        item.data.clone()
    };
    // A field the event doesn't carry (an older mod's, or none to give) is left out of the sentence.
    let has = |k: &str| {
        data.get(k)
            .filter(|v| !v.is_null() && v.as_str() != Some(""))
    };
    let word = |k: &str| has(k).map(|v| wire::display(Some(v)));
    let truthy = |k: &str| has(k).is_some_and(|v| v != &json!(false) && v != &json!(0));
    let after = |before: &str, k: &str| word(k).map_or(String::new(), |v| format!("{before}{v}"));
    let at = has("position").map_or(String::new(), |p| format!(" at {}", wire::stringify(p)));
    let by = |before: &str| {
        if truthy("cause") {
            format!("{before}{}", after("", "cause"))
        } else {
            String::new()
        }
    };
    let armed = has("armed")
        .and_then(Value::as_bool)
        .map(|a| format!("you are {}", if a { "armed" } else { "unarmed" }));
    let goal = |ask: &str| {
        format!(
            "{}{}{}{}. {ask}",
            item.kind,
            after(": ", "goal"),
            word("item").map_or(String::new(), |i| format!(" ({i})")),
            after(": ", "result"),
        )
    };
    // (A death is more than the window said of it: the line there is about the corpse.)
    let read = if truthy("told_owner") && item.kind == "engineer_died" {
        " (Your owner has read in the chat window that your things stay on your corpse: don't repeat that part; that you died they haven't read.)"
    } else if truthy("told_owner") {
        " (Your owner has read this in the chat window: don't repeat it.)"
    } else {
        ""
    };
    let text = match item.kind.as_str() {
        "job_done" => format!(
            "job_done{} -> {}",
            after(": ", "job"),
            wire::stringify(has("result").unwrap_or(&json!({})))
        ),
        "job_failed" => format!(
            "job_failed{}{}",
            after(": ", "job"),
            after(" -> ", "reason")
        ),
        "crafting_done" => format!(
            "crafting_done: inventory now {}{}{}",
            wire::stringify(has("inventory").unwrap_or(&json!([]))),
            match data.get("unlocked").and_then(Value::as_array) {
                Some(a) => format!(
                    ". Research unlocked: {}",
                    a.iter()
                        .map(|e| wire::display(Some(e)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => String::new(),
            },
            after(". ", "note")
        ),
        "engineer_died" => format!("engineer_died{at}{}.", word_in_brackets(by("killed by "))),
        "reminder" => {
            return format!(
                "reminder: Reminder fired; this timer is no longer pending. Use the current observation and act on the note.{}",
                after(" Note: ", "note")
            );
        }
        "engineer_respawned" => format!("engineer_respawned{at} with an empty inventory"),
        "research_finished" => format!(
            "research_finished{}. A step closer to getting off this planet: mention it in a few words next time you speak. Say only that it's researched (its recipes are unlocked); nothing is built or running because of it.",
            after(": ", "name")
        ),
        "owner_died" => format!(
            "owner_died: your owner was killed{}. They respawn at the start, their items in their corpse. Say something kind and steadying in a sentence.",
            by(" by ")
        ),
        "goal_done" => goal("Tell your owner in a sentence."),
        "goal_blocked" => goal("Tell your owner what's blocking it in a sentence."),
        "goal_note" => goal("Tell your owner in a sentence."),
        "base_attacked" => {
            let near = [
                word("attackers").map(|n| format!("{n} attacker(s) near")),
                word("what").map(|w| {
                    let how = if truthy("destroyed") {
                        "destroyed"
                    } else {
                        "hit"
                    };
                    format!("{w} was {how}")
                }),
            ];
            let turrets = word("turrets").map(|n| {
                let loaded = word("turrets_loaded")
                    .map_or(String::new(), |l| format!(" ({l} ready to fire)"));
                format!("You have {n} turret(s){loaded}")
            });
            let own = [turrets, armed];
            let near = near.into_iter().flatten().collect::<Vec<_>>().join(", ");
            let own = own.into_iter().flatten().collect::<Vec<_>>().join(", ");
            format!(
                "base_attacked{at}{}{}",
                if near.is_empty() {
                    String::new()
                } else {
                    format!(": {near}")
                },
                if own.is_empty() {
                    ".".into()
                } else {
                    format!(". {}.", upper_first(&own))
                }
            )
        }
        "engineer_attacked" => {
            let health = word("health").map(|h| format!("health {h}{}", after("/", "max_health")));
            let near = word("attackers").map(|n| format!("{n} hostile near"));
            let state = [health, near, armed];
            format!(
                "engineer_attacked: {} hit you{at}{}.",
                word("attacker").unwrap_or_else(|| "something".into()),
                word_in_brackets(state.into_iter().flatten().collect::<Vec<_>>().join(", "))
            )
        }
        // (Facts only from the mod: the sentence is made here.)
        "attack_over" => {
            let lost = data.get("lost").and_then(Value::as_object).map(|o| {
                let of = |(name, n): (&String, &Value)| format!("{n} {name}");
                format!("lost: {}", o.iter().map(of).collect::<Vec<_>>().join(", "))
            });
            let went = [
                truthy("fell_back").then(|| "I had to fall back".to_string()),
                lost,
            ];
            let went = went.into_iter().flatten().collect::<Vec<_>>().join(", ");
            format!(
                "attack_over: the attack is over{}. Tell your owner in a sentence how it went.",
                if went.is_empty() {
                    String::new()
                } else {
                    format!(" ({went})")
                }
            )
        }
        "defense_ammo_short" => format!(
            "defense_ammo_short: {}turret(s) are low on ammo and I can't get more{}. Tell your owner in a sentence what to bring.",
            word("turrets_low").map_or(String::new(), |n| format!("{n} ")),
            after(": ", "reason")
        ),
        "keep_busy_needs_owner" => format!(
            "keep_busy_needs_owner: autopilot can't go further on this planet without your owner{}. It carries on by itself once that's done. Don't start other work.",
            after(": ", "reason")
        ),
        "keep_busy_done" => format!(
            "keep_busy_done: autopilot has nothing left it can do on this planet by itself{}. Tell your owner in a sentence. Don't start other work unless they ask.",
            after(": ", "reason")
        ),
        // The whole data, the note with it.
        kind => return format!("{kind}: {}{read}", wire::stringify(&data)),
    };
    let text = match word("note") {
        Some(note) if text.ends_with('.') => format!("{text} {note}"),
        Some(note) => format!("{text}. {note}"),
        None => text,
    };
    format!("{text}{read}")
}

/// ` (text)`, or nothing without one.
fn word_in_brackets(text: String) -> String {
    if text.is_empty() {
        text
    } else {
        format!(" ({text})")
    }
}

/// The text with its first letter in capitals.
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(kind: &str, data: Value) -> String {
        describe_event(&PollItem {
            id: 1,
            kind: kind.into(),
            data,
            tick: 1,
        })
    }

    /// A hit on the vehicle it sits in names the place, the attackers and whether it can shoot back.
    #[test]
    fn a_hit_says_where_who_and_with_what_arms() {
        let data = json!({"attacker": "small-biter", "position": {"x": 3, "y": -4}, "health": 250, "max_health": 250,
            "attackers": 6, "armed": true, "note": "The tank I sit in was hit: driving off."});
        assert_eq!(
            said("engineer_attacked", data),
            "engineer_attacked: small-biter hit you at {\"x\":3,\"y\":-4} (health 250/250, 6 hostile near, you are armed). The tank I sit in was hit: driving off."
        );
    }

    #[test]
    fn a_bad_fight_over_is_said_from_its_facts() {
        assert_eq!(
            said(
                "attack_over",
                json!({"fell_back": true, "lost": {"gun-turret": 2, "stone-wall": 14}})
            ),
            "attack_over: the attack is over (I had to fall back, lost: 2 gun-turret, 14 stone-wall). Tell your owner in a sentence how it went."
        );
        assert_eq!(
            said("attack_over", json!({})),
            "attack_over: the attack is over. Tell your owner in a sentence how it went."
        );
    }

    #[test]
    fn what_the_window_has_said_is_not_to_be_repeated() {
        let text = said(
            "corpse_unsafe",
            json!({"danger": "too near a worm", "told_owner": true}),
        );
        assert!(text.contains("don't repeat it"), "{text}");
    }

    /// What a sender (an older mod too) left out is left out of the sentence: never "undefined", never "unarmed".
    #[test]
    fn what_an_event_does_not_carry_is_not_said() {
        let data = json!({"attacker": "lightning", "health": 90, "max_health": 250});
        assert_eq!(
            said("engineer_attacked", data),
            "engineer_attacked: lightning hit you (health 90/250)."
        );
        assert_eq!(
            said("engineer_died", json!({"cause": "its ship"})),
            "engineer_died (killed by its ship)."
        );
        for kind in [
            "job_done",
            "job_failed",
            "crafting_done",
            "engineer_died",
            "engineer_respawned",
            "engineer_attacked",
            "base_attacked",
            "attack_over",
            "defense_ammo_short",
            "goal_done",
            "goal_blocked",
            "goal_note",
            "research_finished",
            "owner_died",
            "reminder",
            "keep_busy_done",
            "keep_busy_needs_owner",
        ] {
            let text = said(kind, json!({}));
            assert!(text.starts_with(kind), "{text}");
            for word in ["undefined", "null", "unarmed", " at ."] {
                assert!(!text.contains(word), "{text}");
            }
        }
    }

    /// A `note` reaches the model for any kind that carries one.
    #[test]
    fn a_note_is_said() {
        for kind in [
            "engineer_respawned",
            "defense_ammo_short",
            "job_done",
            "goal_blocked",
            "kit_gear_kept",
        ] {
            let text = said(kind, json!({"note": "enemies near the start"}));
            assert!(text.contains("enemies near the start"), "{text}");
        }
        assert_eq!(
            said(
                "engineer_respawned",
                json!({"position": {"x": 1, "y": 2}, "note": "Enemies near."})
            ),
            "engineer_respawned at {\"x\":1,\"y\":2} with an empty inventory. Enemies near."
        );
    }
}

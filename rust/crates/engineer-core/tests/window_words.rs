//! Where the window says a key is entered. Its own test program: the front is set once for a whole process.
use engineer_core::config::ConfigError;
use engineer_core::credentials::Slot;
use engineer_core::failure::Front;

#[test]
fn every_slot_names_the_page_that_has_its_field() {
    const MODELS: &str = "in Model & keys";
    const GAME: &str = "in Settings, under Game connection";
    let table = [
        (Slot::Anthropic, MODELS),
        (Slot::Openai, MODELS),
        (Slot::Local, MODELS),
        (Slot::Rcon, GAME),
    ];
    Front::Window.set();
    for (slot, page) in table {
        assert_eq!(Front::Window.key_settings(slot), page, "{slot:?}");
        assert_eq!(
            Front::Console.key_settings(slot),
            "with --setup",
            "{slot:?}"
        );
        let said = ConfigError::credential(slot, "why").to_string();
        assert!(said.ends_with(&format!("enter it again {page}.")), "{said}");
    }
}

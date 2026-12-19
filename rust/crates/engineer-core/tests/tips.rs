//! Port of app/test/tips.test.ts.
use engineer_core::tips::*;

fn tip(id: &str, title: &str, text: &str, indent: i64) -> Tip {
    Tip {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        indent,
    }
}

#[test]
fn the_tips_reply_a_json_line_then_title_text_per_tip_separated_by_records() {
    let reply = "{\"ids\":[\"a\",\"b\"],\"indent\":[0,1],\"ok\":true}\nTitle A\x1fLine one\nLine \"two\"\x1eTitle B\x1fBody B\n";
    assert_eq!(
        parse_tips(reply).unwrap(),
        vec![
            tip("a", "Title A", "Line one\nLine \"two\"", 0),
            tip("b", "Title B", "Body B", 1)
        ]
    );
}

#[test]
fn no_tips_errors_and_a_wrong_count() {
    assert_eq!(
        parse_tips("{\"ok\":true,\"surface\":\"nauvis\"}\n").unwrap(),
        vec![]
    );
    assert!(
        parse_tips("{\"ok\":false,\"error\":\"Not paired\"}\n")
            .unwrap_err()
            .contains("Not paired")
    );
    assert!(
        parse_tips("{\"ids\":[\"a\",\"b\"],\"ok\":true}\nA\x1fonly one\n")
            .unwrap_err()
            .contains("1 texts for 2 tips")
    );
    // Factorio's own words for a command it doesn't have, in some of its languages (data/core/locale, `unknown-command`).
    for unknown in [
        "Unknown command \"aie\".",
        "Comando \"aie\" desconocido. Escribe /h o /help para obtener ayuda sobre comandos.",
        "「aie」是未知指令。輸入 /h 或 /help 可查看指令的更多說明。",
        "Nežinoma komanda – „aie“. Rašykite – „/h“ ar „/help“",
        "\"aie\"は未知のコマンドです。 /h または /help でコマンドを確認してください。",
    ] {
        let e = parse_tips(unknown).unwrap_err();
        assert!(e.contains("mod isn't loaded"), "{unknown}: {e}");
    }
    let other = parse_tips("something else").unwrap_err();
    assert!(other.contains("Unexpected reply"), "{other}");
}

#[test]
fn ids_without_texts_and_the_mods_marker_when_printing_them_failed_are_errors() {
    assert!(
        parse_tips("{\"ids\":[\"a\"],\"ok\":true}\n")
            .unwrap_err()
            .contains("no texts for 1 tips")
    );
    assert!(
        parse_tips("{\"ids\":[\"a\"],\"ok\":true}")
            .unwrap_err()
            .contains("no texts for 1 tips")
    );
    let e = parse_tips(&format!(
        "{{\"ids\":[\"a\"],\"ok\":true}}\n{PRINT_FAILED}print failed: too many parameters\n"
    ))
    .unwrap_err();
    assert!(e.contains("couldn't print the tips' texts: print failed: too many parameters"));
}

#[test]
fn rich_text_becomes_plain_names_colors_fonts_and_placeholders_go() {
    assert_eq!(
        clean_text(
            "Mine [item=wood] and [fluid=steam] on [planet=lignumis], [tile=water], [entity=tree-01]."
        ),
        "Mine wood and steam on lignumis, water, tree-01."
    );
    assert_eq!(
        clean_text(
            "[technology=steel-processing] [recipe=iron-gear-wheel] [item=iron-plate,quality=rare]"
        ),
        "steel-processing iron-gear-wheel iron-plate"
    );
    assert_eq!(
        clean_text(
            "[img=utility/warning_icon] Look [color=red]here[/color] [font=default-bold]now[/font]"
        ),
        "Look here now"
    );
    assert_eq!(
        clean_text(
            "Press __CONTROL__rotate__ or __ALT_CONTROL__1__build__ to __CONTROL_STYLE_BEGIN__go__CONTROL_STYLE_END__.\n\n  Done"
        ),
        "Press or to go. Done"
    );
    assert_eq!(
        clean_text("Clear it using Unknown control sequence: \"clear-cursor\", which returns it."),
        "Clear it using the clear-cursor key, which returns it."
    );
}

#[test]
fn images_prototype_refs_keep_their_name_utility_sprites_and_files_go() {
    assert_eq!(
        clean_text("[img=item/iron-plate] [img=item.iron-plate] [img=airborne-pollutant/noise]"),
        "iron-plate iron-plate noise"
    );
    assert_eq!(
        clean_text(
            "A [img=utility/warning_icon] B [img=__base__/graphics/icons/coal.png] C [img=file/x.png] D"
        ),
        "A B C D"
    );
}

#[test]
fn a_tooltip_tag_keeps_its_text() {
    assert_eq!(
        clean_text("See [tooltip=Spoiling,gui.spoil-tooltip] here"),
        "See Spoiling here"
    );
}

#[test]
fn a_long_text_is_cut_at_a_sentence_end_past_half_the_cap_else_at_a_word() {
    assert_eq!(
        cap_text("One two three four. Five six.", 24),
        "One two three four."
    );
    assert_eq!(
        cap_text("One two. Three four five.", 20),
        "One two. Three four…"
    );
    assert_eq!(cap_text("Short.", 20), "Short.");
    assert_eq!(cap_text("no sentence end here at all", 12), "no sentence…");
}

#[test]
fn caps_each_tip_within_400_all_within_1200_indented_tips_dropped_first() {
    let sentence = "This is a sentence of words. ";
    let mk = |id: &str, indent| {
        tip(
            id,
            &format!("[planet=gleba] {id}"),
            &sentence.repeat(30),
            indent,
        )
    };
    let fit = fit_tips(
        &[mk("a", 0), mk("b", 1), mk("c", 0), mk("d", 1), mk("e", 0)],
        TIP_MAX,
        TIPS_MAX,
    );
    for t in &fit {
        assert!(t.title.len() + t.text.len() <= TIP_MAX);
        assert!(t.text.ends_with('.'));
    }
    assert!(
        fit.iter()
            .map(|t| t.title.len() + t.text.len())
            .sum::<usize>()
            <= TIPS_MAX
    );
    assert_eq!(
        fit.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["a", "c", "e"]
    );
    assert_eq!(fit[0].title, "gleba a");
}

#[test]
fn a_tip_whose_title_alone_fills_the_cap_is_dropped_titles_count_toward_it() {
    let fit = fit_tips(
        &[
            tip("long", &"T".repeat(50), "x", 0),
            tip(
                "ok",
                "Title",
                "Some words here. And more words after that.",
                0,
            ),
        ],
        30,
        TIPS_MAX,
    );
    assert_eq!(
        fit.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["ok"]
    );
    assert!(fit[0].title.len() + fit[0].text.len() <= 30);
}

#[test]
fn a_tags_name_is_dropped_when_the_words_right_after_it_already_say_it() {
    assert_eq!(
        clean_text("sensitive to [img=airborne-pollutant/noise] loud noises"),
        "sensitive to loud noises"
    );
    assert_eq!(clean_text("[entity=wooden-wall] walls"), "walls");
    assert_eq!(clean_text("[item=iron-plate] iron plates"), "iron plates");
    assert_eq!(
        clean_text("[item=coal] for the boiler"),
        "coal for the boiler"
    );
}

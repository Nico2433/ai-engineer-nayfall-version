//! The Logs page: how a line is read, chosen and drawn.
use super::*;

#[test]
fn a_log_line_is_taken_apart_into_its_time_its_engineers_tag_and_the_rest() {
    let p = crate::model::parts_of("[10:15:38] #1 Nayfall's engineer (id 1):   job_failed: x");
    assert_eq!(p.stamp, "[10:15:38] ");
    assert_eq!(p.label, "#1 Nayfall's engineer (id 1): ");
    assert_eq!(p.engineer, Some((1, 1, "Nayfall's engineer")));
    assert_eq!(p.rest, "  job_failed: x");
    let g = crate::model::parts_of("[10:17:08] model: big chosen in game");
    assert_eq!((g.stamp, g.label, g.engineer), ("[10:17:08] ", "", None));
    assert_eq!(g.rest, "model: big chosen in game");
    // No stamp (the activity's lines), and text that only looks like a tag.
    let a = crate::model::parts_of("#2 Beta (id 21): woken");
    assert_eq!((a.stamp, a.engineer), ("", Some((2, 21, "Beta"))));
    for odd in [
        "#hash tag",
        "# 3 x",
        "[not a time] #1 x (id 1): y",
        "#2 Beta (id x): z",
    ] {
        assert_eq!(crate::model::parts_of(odd).engineer, None, "{odd}");
    }
}

/// A tool call's JSON has no spaces: beside the time it must wrap inside the panel, never start to the left of it (a player's screenshot).
#[test]
fn a_long_log_line_stays_inside_its_panel() {
    let steps = r#"{"action":"pick_up","x":217.5,"y":-453.5},"#.repeat(20);
    for line in [
        format!(r#"[17:10:12]   tool queue {{"action":"add","args":{{"steps":[{steps}"#),
        format!("[17:10:12] #1 Nayfall's engineer (id 1):   tool queue {steps}"),
        "x".repeat(900),
    ] {
        for width in [420.0_f32, 1200.0] {
            let ctx = egui::Context::default();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 900.0))),
                ..Default::default()
            };
            let mut panel = Rect::NOTHING;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.indent("in", |ui| {
                        panel = ui.max_rect();
                        crate::widgets::log_line(ui, &line);
                    });
                });
            });
            let mut rows = 0;
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    for row in &t.galley.rows {
                        let r = row.rect_without_leading_space().translate(t.pos.to_vec2());
                        rows += 1;
                        assert!(
                            r.left() >= panel.left() - 1.0 && r.right() <= panel.right() + 1.0,
                            "{r:?} leaves {panel:?} at width {width}"
                        );
                    }
                }
            }
            assert!(rows >= 2, "the line wraps ({rows} rows at {width})");
        }
    }
}

#[test]
fn the_log_selector_shows_everything_the_apps_own_lines_or_one_engineers() {
    use crate::model::LogFilter::*;
    let (view, _) = fixture("engineers").unwrap();
    let all = view.filtered_logs(All).len();
    let general = view.filtered_logs(General);
    let beta = view.filtered_logs(Engineer(2));
    assert_eq!(all, view.logs.len());
    assert!(
        general
            .iter()
            .all(|l| crate::model::parts_of(l).engineer.is_none())
    );
    assert!(
        general.iter().any(|l| l.contains("chosen in game"))
            && general.iter().any(|l| l.contains("Paired with"))
    );
    assert!(beta.iter().all(|l| l.contains("#2 Beta (id 2)")) && !beta.is_empty());
    assert!(
        view.filtered_logs(Engineer(1))
            .iter()
            .all(|l| l.contains("#1 "))
    );
    // Every line is in exactly one of: the app's own, #1, #2, #3.
    let sum = general.len()
        + view.filtered_logs(Engineer(1)).len()
        + view.filtered_logs(Engineer(2)).len()
        + view.filtered_logs(Engineer(3)).len();
    assert_eq!(sum, all);
    let who: Vec<(i64, i64, String)> = view.log_engineers();
    assert_eq!(
        who.iter().map(|(_, n, _)| *n).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let mut stopped = view.clone();
    stopped.engineers.clear();
    assert_eq!(
        stopped.log_engineers().len(),
        3,
        "from the lines alone when none is hosted"
    );
}

#[test]
fn the_logs_page_draws_for_each_selection_without_running_past_the_window() {
    use crate::model::LogFilter;
    let (view, mut st) = fixture("engineers-logs").unwrap();
    assert_eq!(st.log_filter, LogFilter::Engineer(2));
    let ctx = egui::Context::default();
    for filter in [
        LogFilter::All,
        LogFilter::General,
        LogFilter::Engineer(1),
        LogFilter::Engineer(2),
    ] {
        st.log_filter = filter;
        for size in [vec2(720.0, 480.0), vec2(900.0, 600.0)] {
            frame(&ctx, &mut st, &view, size, vec![]);
            frame(&ctx, &mut st, &view, size, vec![]);
            assert!(
                st.overflow_x <= 1.0,
                "{filter:?} at {size:?}: {} px",
                st.overflow_x
            );
        }
    }
    // An engineer that isn't in the log any more falls back to All.
    st.log_filter = LogFilter::Engineer(99);
    frame(&ctx, &mut st, &view, vec2(900.0, 600.0), vec![]);
    assert_eq!(st.log_filter, LogFilter::All);
}

//! The Logs page.
use super::*;

pub(super) fn logs_page(
    ui: &mut Ui,
    st: &mut UiState,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
    heading(ui, "Logs");
    let engineers = view.log_engineers();
    // The selector: everything, the app's own lines, or one engineer's (a choice that no longer exists falls back to All).
    if let LogFilter::Engineer(id) = st.log_filter
        && !engineers.iter().any(|(i, _, _)| *i == id)
    {
        st.log_filter = LogFilter::All;
    }
    let shown = |f: LogFilter| match f {
        LogFilter::All => "All".to_string(),
        LogFilter::General => "General (the app's own)".to_string(),
        LogFilter::Engineer(id) => engineers
            .iter()
            .find(|(i, _, _)| *i == id)
            .map(|(i, n, name)| format!("#{n} {name} (id {i})"))
            .unwrap_or_else(|| "All".into()),
    };
    let lines = view.filtered_logs(st.log_filter);
    ui.horizontal_wrapped(|ui| {
        label_small(ui, "Show");
        egui::ComboBox::from_id_salt("log-filter")
            .width(260.0)
            .selected_text(shown(st.log_filter))
            .show_ui(ui, |ui| {
                let mut options = vec![LogFilter::All];
                if !engineers.is_empty() {
                    options.push(LogFilter::General);
                }
                options.extend(engineers.iter().map(|(id, _, _)| LogFilter::Engineer(*id)));
                for f in options {
                    if ui
                        .selectable_label(st.log_filter == f, shown(f))
                        .hand()
                        .clicked()
                    {
                        st.log_filter = f;
                    }
                }
            })
            .response
            .hand();
        if button(ui, "Copy").clicked() {
            ui.ctx().copy_text(
                lines
                    .iter()
                    .map(|l| l.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        if button(ui, "Open folder").clicked() {
            actions.push(Action::OpenLogFolder);
        }
    });
    label_small(
        ui,
        "The last lines of the app's log. Each engineer's lines carry its number and name.",
    );
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            if lines.is_empty() {
                ui.label(muted(if view.logs.is_empty() {
                    "Nothing logged yet."
                } else {
                    "Nothing logged for this selection yet."
                }));
            }
            for line in lines {
                log_line(ui, line);
            }
        });
}

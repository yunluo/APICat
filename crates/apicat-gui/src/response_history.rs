//! The response History tab and the line diff between two kept responses.
//!
//! Official Bruno keeps no per-request response history, so this pane is an
//! APICat extension with no official counterpart. Its visuals follow the
//! response pane's own language: theme tokens only, 12px labels, monospace
//! body lines and the same duration/size formatting as the response header.

use super::*;
use apicat_core::response_history::{
    BodyDiff, DiffKind, DiffLine, ResponseHistory, ResponseRecord,
};

/// A cached line diff of the two selected records, so the LCS table is built
/// when the selection changes rather than on every frame.
#[derive(Default)]
pub(crate) struct HistoryDiffCache {
    pair: Option<(String, String)>,
    diff: BodyDiff,
}

impl HistoryDiffCache {
    fn get(&mut self, old: &ResponseRecord, new: &ResponseRecord) -> &BodyDiff {
        let pair = (old.id.clone(), new.id.clone());
        if self.pair.as_ref() != Some(&pair) {
            self.diff = apicat_core::response_history::diff(&old.body, &new.body);
            self.pair = Some(pair);
        }
        &self.diff
    }
}

/// The selected records of the list, oldest first so the diff reads in time
/// order whichever row was clicked first.
fn selected_records<'a>(
    records: &[&'a ResponseRecord],
    selection: &[String],
) -> Vec<&'a ResponseRecord> {
    let mut selected: Vec<&ResponseRecord> = records
        .iter()
        .copied()
        .filter(|record| selection.iter().any(|id| id == &record.id))
        .collect();
    if selected.len() == 2 && selected[0].sent_at > selected[1].sent_at {
        selected.swap(0, 1);
    }
    selected
}

/// Picks or unpicks a record. A third pick drops the oldest pick, so the
/// two-row comparison always reflects the last two clicks.
fn toggle_selection(selection: &mut Vec<String>, id: &str) {
    if let Some(index) = selection.iter().position(|value| value == id) {
        selection.remove(index);
        return;
    }
    if selection.len() >= 2 {
        selection.remove(0);
    }
    selection.push(id.to_string());
}

fn local_time(record: &ResponseRecord) -> String {
    record
        .sent_at
        .with_timezone(&chrono::Local)
        .format("%H:%M:%S")
        .to_string()
}

pub(crate) fn history_panel(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    history: &ResponseHistory,
    request_key: &str,
) {
    let t = ui.theme();
    let records: Vec<&ResponseRecord> = history.for_request(request_key).collect();
    if records.is_empty() {
        // Official empty panes keep a quiet centered note rather than a card.
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(4)
            .children(|ui| {
                ui.text(tr("No responses kept for this request yet."))
                    .text_sm()
                    .muted();
                ui.text(trf(
                    "History keeps the last {count} responses of a request.",
                    &[(
                        "count",
                        &apicat_core::response_history::MAX_RECORDS_PER_REQUEST.to_string(),
                    )],
                ))
                .text_sm()
                .muted();
            });
        return;
    }
    // A kept selection may have been evicted by newer sends.
    editor
        .history_selection
        .retain(|id| records.iter().any(|record| &record.id == id));
    let mut clicked: Option<String> = None;
    ui.row().w_fill().h_fill().gap(12).children(|ui| {
        ui.column().w(232).h_fill().gap(6).children(|ui| {
            ui.row().w_fill().items_center().gap(6).children(|ui| {
                ui.text(format!("{} ({})", tr("History"), records.len()))
                    .text_sm()
                    .font_bold();
                ui.spacer();
                ui.text(tr("Pick two to compare")).text_sm().muted();
            });
            ui.scroll().h_fill().children(|ui| {
                for record in &records {
                    let selected = editor.history_selection.iter().any(|id| id == &record.id);
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .px(8)
                        .py(4)
                        .gap(8)
                        .items_center()
                        .rounded(t.radius_sm)
                        .when(selected, |row| row.bg(t.muted).border(1, t.accent))
                        .when(!selected, |row| row.hover(|style| style.bg(t.muted)))
                        .children_with_response(|ui| {
                            ui.text(local_time(record)).text_sm().mono();
                            match record.status {
                                Some(status) => {
                                    let color = if (100..300).contains(&status) {
                                        t.success
                                    } else {
                                        t.danger
                                    };
                                    ui.text(status.to_string())
                                        .text_sm()
                                        .font_bold()
                                        .text_color(color);
                                }
                                None => {
                                    ui.text(tr("no response")).text_sm().muted();
                                }
                            }
                            ui.spacer();
                            ui.text(crate::response::format_duration(record.duration_ms))
                                .text_sm()
                                .muted();
                        });
                    if response.clicked() {
                        clicked = Some(record.id.clone());
                    }
                }
            });
        });
        ui.vertical_separator();
        let mut selection = selected_records(&records, &editor.history_selection);
        ui.column()
            .w_fill()
            .h_fill()
            .gap(6)
            .children(|ui| match selection.len() {
                2 => {
                    let new = selection.pop().expect("two selected records");
                    let old = selection.pop().expect("two selected records");
                    diff_view(ui, &mut editor.history_diff, old, new);
                }
                1 => single_view(ui, selection[0]),
                _ => {
                    ui.text(tr("Select two responses to compare them."))
                        .text_sm()
                        .muted();
                }
            });
    });
    if let Some(id) = clicked {
        toggle_selection(&mut editor.history_selection, &id);
    }
}

/// The two selected responses side by side as a unified diff: line numbers of
/// both sides, `-`/`+` markers and a tinted row per change.
fn diff_view(
    ui: &mut Ui<'_>,
    cache: &mut HistoryDiffCache,
    old: &ResponseRecord,
    new: &ResponseRecord,
) {
    let t = ui.theme();
    let diff = cache.get(old, new);
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        ui.text(format!("{} → {}", local_time(old), local_time(new)))
            .text_sm()
            .font_bold();
        ui.spacer();
        if diff.hunks.is_empty() {
            ui.text(tr("No differences")).text_sm().muted();
        } else {
            ui.text(trf(
                "Added {added}, removed {removed} lines",
                &[
                    ("added", &diff.added.to_string()),
                    ("removed", &diff.removed.to_string()),
                ],
            ))
            .text_sm()
            .muted();
        }
    });
    if diff.hunks.is_empty() {
        return;
    }
    ui.scroll().w_fill().h_fill().children(|ui| {
        for hunk in &diff.hunks {
            ui.text(format!(
                "@@ -{},{} +{},{} @@",
                hunk.old_start,
                hunk.old_count(),
                hunk.new_start,
                hunk.new_count()
            ))
            .mono()
            .text_sm()
            .text_color(t.muted_foreground);
            for line in &hunk.lines {
                diff_line(ui, line);
            }
        }
    });
    if old.truncated || new.truncated {
        ui.text(tr("A response body was truncated for history."))
            .text_sm()
            .muted();
    }
}

fn diff_line(ui: &mut Ui<'_>, line: &DiffLine) {
    let t = ui.theme();
    let (background, sign, color) = match line.kind {
        DiffKind::Equal => (None, " ", t.foreground),
        DiffKind::Delete => (Some(t.danger.alpha(0.12)), "-", t.danger),
        DiffKind::Insert => (Some(t.success.alpha(0.12)), "+", t.success),
    };
    let mut row = ui.row().w_fill().items_start().gap(6).px(4);
    if let Some(background) = background {
        row = row.bg(background);
    }
    row.children(|ui| {
        ui.text(
            line.old_line
                .map(|number| number.to_string())
                .unwrap_or_default(),
        )
        .mono()
        .text_sm()
        .text_color(t.muted_foreground)
        .w(32);
        ui.text(
            line.new_line
                .map(|number| number.to_string())
                .unwrap_or_default(),
        )
        .mono()
        .text_sm()
        .text_color(t.muted_foreground)
        .w(32);
        ui.text(sign).mono().text_sm().text_color(color).w(10);
        ui.text(line.text.as_str())
            .mono()
            .text_sm()
            .text_color(color)
            .w_fill()
            .selectable();
    });
}

/// One selected response on its own, so a single pick still shows what it
/// holds before a second one is picked.
fn single_view(ui: &mut Ui<'_>, record: &ResponseRecord) {
    let t = ui.theme();
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        ui.text(local_time(record)).text_sm().font_bold();
        if let Some(status) = record.status {
            let color = if (100..300).contains(&status) {
                t.success
            } else {
                t.danger
            };
            ui.text(
                format!("{status} {}", record.status_text)
                    .trim_end()
                    .to_string(),
            )
            .text_sm()
            .font_bold()
            .text_color(color);
        }
        if let Some(environment) = record.environment.as_ref() {
            ui.text(environment.as_str()).text_sm().muted();
        }
        ui.spacer();
        ui.text(crate::response::format_duration(record.duration_ms))
            .text_sm()
            .muted();
        ui.text(crate::response::human_size(record.response_size))
            .text_sm()
            .muted();
    });
    ui.text(tr("Select a second response to compare them."))
        .text_sm()
        .muted();
    if record.truncated {
        ui.text(tr("The body was truncated for history."))
            .text_sm()
            .muted();
    }
    ui.scroll().w_fill().h_fill().children(|ui| {
        for line in record.body.split('\n') {
            ui.text(line.trim_end_matches('\r'))
                .mono()
                .text_sm()
                .selectable();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn record(id: &str, minutes_ago: i64) -> apicat_core::response_history::ResponseRecord {
        apicat_core::response_history::ResponseRecord {
            id: id.to_string(),
            request_path: "users.bru".to_string(),
            sent_at: Utc::now() - Duration::minutes(minutes_ago),
            environment: None,
            method: "GET".to_string(),
            url: "https://example.test/users".to_string(),
            status: Some(200),
            status_text: "OK".to_string(),
            duration_ms: 5,
            response_size: 4,
            body: "body".to_string(),
            truncated: false,
        }
    }

    #[test]
    fn a_third_pick_compares_the_last_two_clicks() {
        let mut selection = Vec::new();
        toggle_selection(&mut selection, "a");
        toggle_selection(&mut selection, "b");
        assert_eq!(selection, vec!["a".to_string(), "b".to_string()]);
        toggle_selection(&mut selection, "c");
        assert_eq!(selection, vec!["b".to_string(), "c".to_string()]);
        // Picking a selected row unpicks it.
        toggle_selection(&mut selection, "b");
        assert_eq!(selection, vec!["c".to_string()]);
    }

    #[test]
    fn the_diff_reads_from_the_older_record() {
        let newest = record("new", 0);
        let oldest = record("old", 10);
        let records = vec![&newest, &oldest];
        // Clicking newest first still puts the older record on the left.
        let ordered = selected_records(&records, &["new".to_string(), "old".to_string()]);
        assert_eq!(ordered[0].id, "old");
        assert_eq!(ordered[1].id, "new");
        // A selection kept from before newer sends is ignored.
        let missing = selected_records(&records, &["gone".to_string()]);
        assert!(missing.is_empty());
    }

    #[test]
    fn the_diff_cache_follows_the_picked_pair() {
        let mut cache = HistoryDiffCache::default();
        let old = record("old", 10);
        let mut new = record("new", 0);
        new.body = "body\nmore".to_string();
        let first = cache.get(&old, &new).added;
        assert_eq!(first, 1);
        // The same pair is not diffed again.
        assert_eq!(cache.get(&old, &new).added, 1);
        let mut third = record("third", -5);
        third.body = "other".to_string();
        assert_eq!(cache.get(&old, &third).added, 1);
        assert_eq!(
            cache.pair.as_ref().map(|(_, new)| new.as_str()),
            Some("third")
        );
    }

    #[test]
    fn the_panel_renders_its_list_and_diff_in_both_themes() {
        use cpui::{App, Context, Offscreen, Theme};

        struct Panel {
            editor: Editor,
            history: ResponseHistory,
        }

        impl App for Panel {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                history_panel(ui, &mut self.editor, &self.history, "users.bru");
            }
        }

        let mut first = record("old", 10);
        first.body = "{\n  \"a\": 1\n}".to_string();
        let mut second = record("new", 0);
        second.body = "{\n  \"a\": 2\n}".to_string();
        let selection = vec![first.id.clone(), second.id.clone()];
        let mut history = ResponseHistory::default();
        history.append(first);
        history.append(second);
        for dark in [false, true] {
            // A narrow pane squeezes the list and the diff columns; it must
            // still render without panicking.
            for width in [420.0f32, 1200.0] {
                let mut editor = Editor::new(PathBuf::from("users.bru"), Request::default());
                editor.history_selection = selection.clone();
                let mut app = Panel {
                    editor,
                    history: history.clone(),
                };
                let mut ctx = Context::new(if dark { Theme::dark() } else { Theme::light() });
                let mut target = Offscreen::new(width, 600.0, 1.0).expect("target");
                // The first frame measures, the next ones settle the layout.
                for _ in 0..3 {
                    ctx.frame(&mut target, &mut app);
                }
            }
        }
    }
}

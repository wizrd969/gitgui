use super::{text_blob, Diff, Side};
use crate::{
    code_editor::{SourceSelection, LINE_NUMBER, TEXT_SELECTION},
    git::{self, Commit, Repo, Result},
    paint::*,
    syntax::{Language, ROW_HEIGHT},
    workspace::Workspace,
};
use eframe::egui::{self, pos2, text::LayoutJob, vec2, Align2, Color32, Rect, Sense, Ui};
use std::collections::HashMap;

const RUN_COLORS: [Color32; 10] = [
    Color32::from_rgb(123, 217, 56),
    Color32::from_rgb(197, 23, 182),
    Color32::from_rgb(242, 93, 46),
    Color32::from_rgb(46, 206, 157),
    Color32::from_rgb(142, 0, 194),
    Color32::from_rgb(242, 202, 51),
    Color32::from_rgb(21, 160, 191),
    Color32::from_rgb(217, 1, 113),
    Color32::from_rgb(6, 105, 247),
    Color32::from_rgb(205, 1, 1),
];

pub(super) struct Blame {
    lines: Vec<LayoutJob>,
    columns: usize,
    // The first displayed line and object ID of each consecutive run. Empty ID means uncommitted.
    runs: Vec<(usize, String)>,
    commits: HashMap<String, Commit>,
    selection: SourceSelection,
}

impl Blame {
    pub fn load(repo: &Repo, diff: &Diff) -> Result<Self> {
        let deleted = diff.status() == 'D';
        let source = text_blob(diff.source(&repo.root, deleted)?)?;
        let path = diff.source_path(deleted);
        let lines: Vec<_> = Language::for_path(path).lines(&source).collect();
        let columns = lines
            .iter()
            .map(|line| {
                line.text
                    .chars()
                    .map(|c| if c == '\t' { 4 } else { 1 })
                    .sum()
            })
            .max()
            .unwrap_or(0);
        let mut runs = Vec::new();
        let mut commits = HashMap::new();
        if !lines.is_empty() {
            let revision = match &diff.side {
                Side::Commit(id) if deleted => Some(format!("{id}^1")),
                Side::Compare(from, _) | Side::WorkingDirectory { base: from, .. } if deleted => {
                    Some(from.clone())
                }
                Side::Index if deleted => Some("HEAD".into()),
                Side::Commit(id) | Side::Compare(_, id) => Some(id.clone()),
                _ => None,
            };
            // Staged and working files can have different contents or a pending rename.
            let blame_path = if revision.is_none() {
                diff.file.old.as_deref().unwrap_or(path)
            } else {
                path
            };
            let new_file = revision.is_none()
                && (repo.head.is_empty()
                    || git::execute(
                        &repo.root,
                        &git::with_path(&["ls-tree", "HEAD"], blame_path),
                        None,
                    )?
                    .is_empty());
            if new_file {
                runs.push((0, String::new()));
            } else {
                let mut args = vec!["blame", "--incremental", "--no-textconv"];
                let contents = match revision.as_deref() {
                    Some(id) => {
                        args.push(id);
                        None
                    }
                    None => {
                        args.extend(["--contents", "-"]);
                        Some(source.as_bytes())
                    }
                };
                let data = git::execute(&repo.root, &git::with_path(&args, blame_path), contents)?;
                runs = blame_runs(&git::txt(&data), lines.len())?;
                let mut ids: Vec<_> = runs
                    .iter()
                    .map(|(_, id)| id.as_str())
                    .filter(|id| !id.is_empty())
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                commits = git::commits_by_id(&repo.root, &ids)?;
            }
        }
        Ok(Self {
            lines,
            columns,
            runs,
            commits,
            selection: Default::default(),
        })
    }

    pub fn show(&mut self, ui: &mut Ui, app: &mut Workspace, details: bool) -> Option<String> {
        if self.lines.is_empty() {
            ui.centered_and_justified(|ui| ui.colored_label(DIM, "Empty file."));
            return None;
        }
        let width = ui.available_width();
        let cell = ui.fonts(|f| f.glyph_width(&mono(12.), ' '));
        let numbers = 24. + (self.lines.len().to_string().len().max(3) as f32 * cell);
        let notes = if details {
            (46. * cell + 18.).min(width * 0.47)
        } else {
            10.
        };
        let gutter = numbers + notes;
        let total = width.max(gutter + 12. + self.columns as f32 * cell);
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.visuals_mut().clip_rect_margin = 0.;
        scroll::both(ui, "blame-source")
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, self.lines.len(), |ui, range| {
                ui.set_min_width(total);
                ui.visuals_mut().selection.bg_fill = TEXT_SELECTION;
                let clip = ui.clip_rect();
                self.selection.begin(ui, clip);
                let mut run = self
                    .runs
                    .partition_point(|(start, _)| *start <= range.start)
                    .saturating_sub(1);
                for n in range {
                    if self.runs.get(run + 1).is_some_and(|(start, _)| *start == n) {
                        run += 1;
                    }
                    let (start, id) = &self.runs[run];
                    let commit = self.commits.get(id);
                    let (row, _) = frame(ui, vec2(total, ROW_HEIGHT), Sense::hover());
                    let gutter_rect =
                        Rect::from_min_size(pos2(clip.left(), row.top()), vec2(gutter, ROW_HEIGHT));
                    let p = ui.painter_at(gutter_rect);
                    p.rect_filled(gutter_rect, 0., CANVAS);
                    let edge = gutter_rect.right();
                    let number_x = gutter_rect.left() + numbers - 4.;
                    code(
                        &p,
                        pos2(number_x, row.center().y),
                        Align2::RIGHT_CENTER,
                        &(n + 1).to_string(),
                        12.,
                        LINE_NUMBER,
                    );
                    p.rect_filled(
                        Rect::from_min_size(pos2(edge - 2., row.top()), vec2(2., ROW_HEIGHT)),
                        0.,
                        RUN_COLORS[run % RUN_COLORS.len()],
                    );
                    if n == *start {
                        let avatar = Rect::from_min_size(
                            gutter_rect.min + vec2(2., 0.),
                            vec2(ROW_HEIGHT, ROW_HEIGHT),
                        );
                        app.avatars.paint(&p, avatar, 2, &app.repo, commit);
                        if details {
                            let date = commit
                                .map_or("", |c| c.date.split_whitespace().next().unwrap_or(""));
                            let date_right = edge - 8.;
                            code(
                                &p,
                                pos2(date_right, row.center().y),
                                Align2::RIGHT_CENTER,
                                date,
                                11.,
                                MUTED,
                            );
                            let left = number_x + 12.;
                            let right = (date_right - date.len() as f32 * cell - 6.).max(left);
                            let title = p.with_clip_rect(
                                Rect::from_x_y_ranges(left..=right, row.y_range())
                                    .intersect(p.clip_rect()),
                            );
                            code(
                                &title,
                                pos2(left, row.center().y),
                                Align2::LEFT_CENTER,
                                commit.map_or("Uncommitted changes", |c| &c.subject),
                                11.,
                                TEXT,
                            );
                        }
                    }
                    let attribution =
                        ui.interact(gutter_rect, ui.id().with(("blame", n)), Sense::click());
                    let label = commit.map_or_else(
                        || "Uncommitted changes".into(),
                        |c| {
                            format!(
                                "{} · {}\n{}\n{}",
                                c.author,
                                c.date,
                                c.subject,
                                git::short(&c.id)
                            )
                        },
                    );
                    attribution.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                    });
                    if attribution
                        .on_hover_cursor(ACTION_CURSOR)
                        .on_hover_text(label)
                        .clicked()
                    {
                        clicked = Some(id.clone());
                    }
                    let code_clip = Rect::from_min_max(
                        pos2(edge, row.top()),
                        pos2(clip.right().max(edge), row.bottom()),
                    );
                    self.selection.line(
                        ui,
                        (n, 0),
                        code_clip,
                        pos2(row.left() + gutter + 8., row.top()),
                        code_clip,
                        &self.lines[n],
                    );
                }
                self.selection
                    .copy(ui, |n| self.lines.get(n).map(|job| job.text.as_str()));
            });
        clicked
    }
}

fn blame_runs(output: &str, lines: usize) -> Result<Vec<(usize, String)>> {
    let mut spans = Vec::new();
    for header in output.lines() {
        let mut fields = header.split_ascii_whitespace();
        let id = fields.next().unwrap_or_default();
        if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let first = fields
            .nth(1)
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| n.checked_sub(1));
        let count = fields.next().and_then(|n| n.parse::<usize>().ok());
        spans.push((
            first.ok_or("Invalid blame line number.")?,
            count.ok_or("Invalid blame line count.")?,
            id,
        ));
    }
    // Git returns incremental spans in discovery order, which can differ from file order.
    spans.sort_unstable_by_key(|s| s.0);
    let mut runs = Vec::new();
    let mut end = 0;
    for (first, count, id) in spans {
        if first != end || count == 0 || count > lines - end {
            return Err("Blame does not match this file.".into());
        }
        end += count;
        let id = if id.bytes().all(|b| b == b'0') {
            ""
        } else {
            id
        };
        if runs.last().is_none_or(|(_, previous)| previous != id) {
            runs.push((first, id.to_owned()));
        }
    }
    if end != lines {
        return Err("Blame does not match this file.".into());
    }
    Ok(runs)
}

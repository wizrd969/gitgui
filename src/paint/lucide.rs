use eframe::egui::{self, Color32, FontFamily, FontId, Painter, Pos2};

const FAMILY: &str = "Lucide";
const FONT: &[u8] = include_bytes!("../../resources/lucide/Lucide.ttf");

pub(super) fn configure(fonts: &mut egui::FontDefinitions) {
    fonts
        .font_data
        .insert(FAMILY.into(), egui::FontData::from_static(FONT).into());
    let mut faces = vec![FAMILY.to_owned()];
    faces.extend_from_slice(&fonts.families[&FontFamily::Proportional]);
    fonts
        .families
        .insert(FontFamily::Name(FAMILY.into()), faces);
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY.into()))
}

// The subset retains the upstream SVG names in its PostScript glyph table.
pub(crate) fn glyph_char(name: &str) -> char {
    match name {
        "settings" => '\u{e000}',
        "warning" => '\u{e001}', // triangle-alert
        "eye" => '\u{e002}',
        "eye-off" => '\u{e003}',
        "graph" => '\u{e005}',          // git-graph
        "merge" => '\u{e006}',          // git-merge
        "undo" => '\u{e007}',           // rotate-ccw
        "redo" => '\u{e008}',           // rotate-cw
        "pull" | "fetch" => '\u{e009}', // arrow-down-to-line
        "push" => '\u{e00a}',           // arrow-up-from-line
        "stash" => '\u{e00b}',          // hard-drive-download
        "pop" => '\u{e00c}',            // hard-drive-upload
        "folder" => '\u{e00d}',
        "folder-open" => '\u{e03b}',
        "repo" => '\u{e00e}', // book-marked
        "file" => '\u{e00f}',
        "tag" => '\u{e010}',
        "computer" => '\u{e011}', // laptop
        "github" => '\u{e012}',
        "gitlab" => '\u{e013}',
        "bitbucket" => '\u{e014}', // bucket
        "remote" => '\u{e015}',    // cloud
        "worktree" => '\u{e016}',  // folders
        "module" => '\u{e017}',    // package
        "search" => '\u{e018}',
        "zoom" => '\u{e019}', // zoom-in
        "keyboard" => '\u{e01a}',
        "modified" => '\u{e01b}', // file-pen-line
        "up" => '↑',              // arrow-up
        "down" => '↓',            // arrow-down
        "chev" => '▾',            // chevron-down
        "right" => '\u{e01f}',    // chevron-right
        "back" => '\u{e020}',     // chevron-left
        "chevron-up" => '\u{e021}',
        "plus" => '\u{e022}',
        "minus" => '\u{e023}',
        "added" => '\u{e039}',   // plus, 3px stroke for file status
        "deleted" => '\u{e03a}', // minus, 3px stroke for file status
        "trash" => '\u{e024}',   // trash-2
        "terminal" => '\u{e025}',
        "x" => '✖',
        "check" => '✓',
        "clock" => '\u{e028}',
        "commit" => '\u{e029}',         // git-commit-horizontal
        "changes" => '\u{e02a}',        // file-text
        "staged-changes" => '\u{e02b}', // file-check
        "more" => '\u{e02c}',           // ellipsis
        "more-vertical" => '\u{e02d}',  // ellipsis-vertical
        "panel-left" => '\u{e02e}',
        "panel-right" => '\u{e02f}',
        "refresh" => '\u{e030}', // refresh-cw
        "copy" => '\u{e031}',
        "list" => '\u{e032}', // menu
        "tree" => '\u{e033}', // folder-tree
        "rename" => '→',      // arrow-right
        "logs" => '\u{e035}', // notebook-text
        "loader-circle" => '\u{e036}',
        "info" => '\u{e037}',
        "loader-circle-thin" => '\u{e038}',
        // Section headers use 2.25-unit strokes on the same 24-unit icon grid.
        "section-computer" => '\u{e03c}',
        "section-remote" => '\u{e03d}',
        "section-tag" => '\u{e03e}',
        "section-stash" => '\u{e03f}',
        "section-worktree" => '\u{e040}',
        "section-module" => '\u{e041}',
        "section-changes" => '\u{e042}',
        "section-staged-changes" => '\u{e043}',
        "section-chev" => '\u{e044}',
        "section-right" => '\u{e045}',
        "section-commit" => '\u{e046}',
        _ => unreachable!("unknown UI icon {name}"),
    }
}

pub fn rotating_glyph(p: &Painter, center: Pos2, name: &str, size: f32, ink: Color32, angle: f32) {
    let galley = p.layout_no_wrap(glyph_char(name).to_string(), icon_font(size), ink);
    let offset = egui::emath::Rot2::from_angle(angle) * (galley.size() * 0.5);
    p.add(egui::epaint::TextShape::new(center - offset, galley, ink).with_angle(angle));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lucide_font_contains_the_symbols_used_for_files_and_branch_counts() {
        let font = ttf_parser::Face::parse(FONT, 0).unwrap();
        for (symbol, source) in [
            ("folder", "folder"),
            ("folder-open", "folder-open"),
            ("modified", "file-pen-line"),
            ("added", "plus.semibold"),
            ("deleted", "minus.semibold"),
            ("rename", "arrow-right"),
            ("copy", "copy"),
            ("warning", "triangle-alert"),
            ("check", "check"),
            ("up", "arrow-up"),
            ("down", "arrow-down"),
            ("section-computer", "laptop.medium"),
            ("section-remote", "cloud.medium"),
            ("section-tag", "tag.medium"),
            ("section-stash", "hard-drive-download.medium"),
            ("section-worktree", "folders.medium"),
            ("section-module", "package.medium"),
            ("section-changes", "file-text.medium"),
            ("section-staged-changes", "file-check.medium"),
            ("section-chev", "chevron-down.medium"),
            ("section-right", "chevron-right.medium"),
            ("section-commit", "git-commit-horizontal.medium"),
        ] {
            let id = font.glyph_index(glyph_char(symbol)).unwrap();
            assert_eq!(font.glyph_name(id), Some(source));
            assert!(font.glyph_bounding_box(id).is_some());
        }
    }
}

use crate::{git, syntax::Language};
use eframe::egui::text::LayoutJob;
use std::{fs, ops::Range, path::Path};

type Sides = [Range<usize>; 2];

/// Git's zero-context diff supplies the line coordinates, including zero-length insertions.
fn changes(root: &Path, old: &str, new: &str) -> git::Result<Vec<Sides>> {
    if old == new {
        return Ok(Vec::new());
    }
    if old.is_empty() || new.is_empty() {
        return Ok(vec![[0..old.lines().count(), 0..new.lines().count()]]);
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let a = dir.path().join("before");
    let b = dir.path().join("after");
    fs::write(&a, old)
        .and_then(|_| fs::write(&b, new))
        .map_err(|e| e.to_string())?;
    let diff = git::command(root)
        .args([
            "diff",
            "--no-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--text",
            "--ignore-cr-at-eol",
            "--unified=0",
            "--inter-hunk-context=0",
            "--",
        ])
        .arg(a)
        .arg(b)
        .output()
        .map_err(|e| e.to_string())?;
    if !matches!(diff.status.code(), Some(0 | 1)) {
        return Err(String::from_utf8_lossy(&diff.stderr).trim().into());
    }
    fn coordinate(field: &str) -> Option<Range<usize>> {
        let (at, len) = field
            .get(1..)?
            .split_once(',')
            .unwrap_or((&field[1..], "1"));
        let len = len.parse::<usize>().ok()?;
        let start = at
            .parse::<usize>()
            .ok()?
            .checked_sub(usize::from(len != 0))?;
        Some(start..start + len)
    }
    String::from_utf8_lossy(&diff.stdout)
        .lines()
        .filter_map(|l| l.strip_prefix("@@ "))
        .map(|header| {
            let mut fields = header.split_whitespace();
            let old = fields.next().and_then(coordinate);
            let new = fields.next().and_then(coordinate);
            old.zip(new)
                .map(|(a, b)| [a, b])
                .ok_or_else(|| "Invalid line range from Git.".into())
        })
        .collect()
}

// Map line boundaries through edits. A deletion on one side may map to a nonempty range on the other.
fn mapped(input: &Range<usize>, edits: &[Sides]) -> Range<usize> {
    let boundary = |pos: usize, end: bool| {
        let i = edits.partition_point(|[a, _]| a.end < pos);
        if let Some([a, b]) = edits.get(i) {
            if a.start <= pos {
                if a.is_empty() {
                    return if end == input.is_empty() {
                        b.end
                    } else {
                        b.start
                    };
                }
                if pos == a.end || end && pos > a.start {
                    return b.end;
                }
                return b.start;
            }
        }
        if i == 0 {
            pos
        } else {
            edits[i - 1][1].end + (pos - edits[i - 1][0].end)
        }
    };
    let start = boundary(input.start, false);
    start..boundary(input.end, true).max(start)
}

struct Document<'a> {
    text: &'a str,
    starts: Vec<usize>,
}
impl<'a> Document<'a> {
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        for line in text.split_inclusive('\n') {
            starts.push(starts.last().unwrap() + line.len());
        }
        Self { text, starts }
    }
    fn bytes(&self, lines: Range<usize>) -> Range<usize> {
        self.starts[lines.start]..self.starts[lines.end]
    }
    fn slice(&self, lines: Range<usize>) -> &'a str {
        &self.text[self.bytes(lines)]
    }
}

struct MarkerBlock {
    original: Range<usize>,
    projected: Sides,
    base: Option<String>,
}

fn parse_markers(doc: &Document<'_>, size: usize) -> ([String; 2], Vec<MarkerBlock>) {
    let lines: Vec<_> = doc.text.split_inclusive('\n').collect();
    let marker = |i: usize, ch: u8| {
        let line = lines[i].trim_end_matches(['\r', '\n']).as_bytes();
        line.len() >= size
            && line[..size].iter().all(|b| *b == ch)
            && (line.len() == size || ch != b'=' && matches!(line[size], b' ' | b'\t'))
    };
    let mut projected = [String::new(), String::new()];
    let mut counts = [0, 0];
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if marker(i, b'<') {
            let next = (i + 1..lines.len())
                .find(|&n| marker(n, b'<') || marker(n, b'=') || marker(n, b'|'));
            if let Some(split) = next.filter(|&n| !marker(n, b'<')) {
                let sep = if marker(split, b'|') {
                    (split + 1..lines.len()).find(|&n| marker(n, b'<') || marker(n, b'='))
                } else {
                    Some(split)
                };
                if let Some(sep) = sep.filter(|&n| marker(n, b'=')) {
                    let end = (sep + 1..lines.len()).find(|&n| marker(n, b'<') || marker(n, b'>'));
                    if let Some(end) = end.filter(|&n| marker(n, b'>')) {
                        let parts = [i + 1..split, sep + 1..end];
                        let ranges = std::array::from_fn(|s| {
                            let start = counts[s];
                            counts[s] += parts[s].len();
                            projected[s].push_str(doc.slice(parts[s].clone()));
                            start..counts[s]
                        });
                        blocks.push(MarkerBlock {
                            original: doc.bytes(i..end + 1),
                            projected: ranges,
                            base: (split != sep).then(|| doc.slice(split + 1..sep).to_owned()),
                        });
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        for side in 0..2 {
            projected[side].push_str(lines[i]);
            counts[side] += 1;
        }
        i += 1;
    }
    (projected, blocks)
}

pub struct Source {
    pub lines: Vec<LayoutJob>,
    pub columns: usize,
    starts: Vec<usize>,
}

pub struct Row {
    pub line: [Option<usize>; 2],
    pub hunk: Option<usize>,
    pub taken: [bool; 2],
}

pub struct Hunk {
    pub sides: Sides,
    pub rows: Range<usize>,
    pub output: Range<usize>,
    pub reviewed: bool,
    markers: Option<Range<usize>>,
    manual: String,
}

pub struct LineMerge {
    pub sources: [Source; 2],
    pub rows: Vec<Row>,
    pub hunks: Vec<Hunk>,
    pub active: usize,
    pub jump: bool,
    pub scroll_y: f32,
    crlf: bool,
}

impl LineMerge {
    pub fn load(
        root: &Path,
        language: Language,
        sides: [&str; 2],
        base: &str,
        working: &str,
        marker_size: usize,
    ) -> git::Result<(Self, String)> {
        let doc = Document::new(working);
        let (projected, blocks) = parse_markers(&doc, marker_size);
        let side_changes = changes(root, sides[0], sides[1])?;
        let crlf = working.contains("\r\n")
            && working
                .split_inclusive('\n')
                .filter(|s| s.ends_with('\n'))
                .all(|s| s.ends_with("\r\n"));
        let mut output = String::new();
        let mut hunks: Vec<Hunk> = Vec::new();
        if blocks.is_empty() {
            // A person or merge driver may already have edited the working copy.
            output.push_str(working);
            let to_work = changes(root, sides[0], working)?;
            for pair in &side_changes {
                let range = doc.bytes(mapped(&pair[0], &to_work));
                // A manual rewrite can cover several former differences with one passage.
                if let Some(last) = hunks.last_mut().filter(|h| h.output.end > range.start) {
                    last.sides[0].end = pair[0].end;
                    last.sides[1].end = pair[1].end;
                    last.output.end = last.output.end.max(range.end);
                    continue;
                }
                hunks.push(Hunk {
                    sides: pair.clone(),
                    rows: 0..0,
                    output: range,
                    reviewed: true,
                    markers: None,
                    manual: String::new(),
                });
            }
        } else {
            let to_sources = [
                changes(root, &projected[0], sides[0])?,
                changes(root, &projected[1], sides[1])?,
            ];
            let to_base = changes(root, &projected[0], base)?;
            let ancestor = Document::new(base);
            let mut last = 0;
            for block in blocks {
                output.push_str(&working[last..block.original.start]);
                let start = output.len();
                let from_base = ancestor.slice(mapped(&block.projected[0], &to_base));
                let raw = block.base.as_deref().unwrap_or(from_base);
                // Git inserts a newline before a delimiter even if the blob ends without one.
                let raw = if !from_base.ends_with('\n')
                    && raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n'))
                        == Some(from_base)
                {
                    from_base
                } else {
                    raw
                };
                push_lines(&mut output, raw, crlf);
                hunks.push(Hunk {
                    sides: std::array::from_fn(|s| mapped(&block.projected[s], &to_sources[s])),
                    rows: 0..0,
                    output: start..output.len(),
                    reviewed: false,
                    markers: Some(block.original.clone()),
                    manual: String::new(),
                });
                last = block.original.end;
            }
            output.push_str(&working[last..]);
        }
        let sources = sides.map(|value| Source {
            lines: language.lines(value).collect(),
            columns: value
                .lines()
                .map(|s| s.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum())
                .max()
                .unwrap_or(0),
            starts: Document::new(value).starts,
        });
        let lengths = sources.each_ref().map(|s| s.lines.len());
        let mut common = Vec::new();
        let mut at = [0, 0];
        for edit in &side_changes {
            common.extend((at[0]..edit[0].start).zip(at[1]..edit[1].start));
            at = [edit[0].end, edit[1].end];
        }
        common.extend((at[0]..lengths[0]).zip(at[1]..lengths[1]));
        let mut common = common.into_iter().peekable();
        let mut rows = Vec::new();
        let mut at = [0, 0];
        let mut fill = |rows: &mut Vec<Row>, end: [usize; 2], hunk| {
            let push = |rows: &mut Vec<Row>, start: [usize; 2], end: [usize; 2]| {
                for n in 0..(end[0] - start[0]).max(end[1] - start[1]) {
                    let line =
                        std::array::from_fn(|s| (start[s] + n < end[s]).then_some(start[s] + n));
                    rows.push(Row {
                        line,
                        hunk,
                        taken: [false; 2],
                    });
                }
            };
            while let Some(&(l, r)) = common.peek() {
                if l >= end[0] || r >= end[1] {
                    break;
                }
                common.next();
                if l < at[0] || r < at[1] {
                    continue;
                }
                push(rows, at, [l, r]);
                rows.push(Row {
                    line: [Some(l), Some(r)],
                    hunk,
                    taken: [false; 2],
                });
                at = [l + 1, r + 1];
            }
            push(rows, at, end);
            at = end;
        };
        let mut previous = [0, 0];
        for (index, h) in hunks.iter_mut().enumerate() {
            for s in 0..2 {
                h.sides[s].start = h.sides[s].start.max(previous[s]);
                h.sides[s].end = h.sides[s].end.max(h.sides[s].start);
                previous[s] = h.sides[s].end;
            }
            fill(&mut rows, h.sides.each_ref().map(|r| r.start), None);
            let start = rows.len();
            fill(&mut rows, previous, Some(index));
            h.rows = start..rows.len();
        }
        fill(&mut rows, lengths, None);
        Ok((
            Self {
                sources,
                rows,
                hunks,
                active: 0,
                jump: true,
                scroll_y: 0.,
                crlf,
            },
            output,
        ))
    }

    pub fn take_side(&mut self, side: usize) {
        let offsets = &self.sources[side].starts;
        for h in &mut self.hunks {
            h.output = offsets[h.sides[side].start]..offsets[h.sides[side].end];
            h.reviewed = true;
            h.manual.clear();
            for row in &mut self.rows[h.rows.clone()] {
                row.taken = [false; 2];
                row.taken[side] = row.line[side].is_some();
            }
        }
    }

    pub fn toggle(&mut self, row: usize, side: usize, versions: [&str; 2], output: &mut String) {
        let Some(index) = self.rows[row].hunk else {
            return;
        };
        self.active = index;
        let hunk = &mut self.hunks[index];
        if self.rows[row].line[side].is_none() {
            hunk.manual.clear();
            for row in &mut self.rows[hunk.rows.clone()] {
                row.taken = [false; 2];
            }
        } else {
            self.rows[row].taken[side] = !self.rows[row].taken[side];
        }
        hunk.reviewed = true;
        let mut picked = hunk.manual.clone();
        for row in &self.rows[hunk.rows.clone()] {
            let mut previous = None;
            for (s, text) in versions.iter().enumerate() {
                if let Some(n) = row.line[s].filter(|_| row.taken[s]) {
                    let offsets = &self.sources[s].starts;
                    let line = &text[offsets[n]..offsets[n + 1]];
                    if previous == Some(line) {
                        continue;
                    }
                    if !picked.is_empty() && !picked.ends_with('\n') {
                        picked.push_str(if self.crlf { "\r\n" } else { "\n" });
                    }
                    push_lines(&mut picked, line, self.crlf);
                    previous = Some(line);
                }
            }
        }
        if hunk.output.end < output.len() && !picked.is_empty() && !picked.ends_with('\n') {
            picked.push_str(if self.crlf { "\r\n" } else { "\n" });
        }
        let old = hunk.output.clone();
        output.replace_range(old.clone(), &picked);
        hunk.output.end = old.start + picked.len();
        let delta = picked.len() as isize - old.len() as isize;
        for later in &mut self.hunks[index + 1..] {
            later.output = later.output.start.saturating_add_signed(delta)
                ..later.output.end.saturating_add_signed(delta);
        }
    }

    pub fn with_conflict_markers(&self, output: &str, original: &str) -> String {
        let mut marked = output.to_owned();
        for hunk in self.hunks.iter().rev().filter(|h| !h.reviewed) {
            if let Some(range) = &hunk.markers {
                marked.replace_range(hunk.output.clone(), &original[range.clone()]);
            }
        }
        marked
    }

    pub fn edited(&mut self, old: &str, new: &str) {
        if old == new {
            return;
        }
        let prefix: usize = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        let suffix: usize = old[prefix..]
            .chars()
            .rev()
            .zip(new[prefix..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        let end = old.len() - suffix;
        let replacement_end = new.len() - suffix;
        let delta = new.len() as isize - old.len() as isize;
        let insert_into = (prefix == end)
            .then(|| {
                let contains = |h: &Hunk| {
                    h.output.contains(&prefix) || h.output.is_empty() && h.output.start == prefix
                };
                if self.hunks.get(self.active).is_some_and(contains) {
                    return Some(self.active);
                }
                self.hunks.iter().position(contains).or_else(|| {
                    self.hunks
                        .iter()
                        .rposition(|h| prefix == old.len() && h.output.end == prefix)
                })
            })
            .flatten();
        for (index, h) in self.hunks.iter_mut().enumerate() {
            let r = &mut h.output;
            if insert_into == Some(index) {
                r.end = r.end.saturating_add_signed(delta);
            } else if r.start >= end && insert_into.is_none_or(|owner| index > owner) {
                *r = r.start.saturating_add_signed(delta)..r.end.saturating_add_signed(delta);
                continue;
            } else if r.end > prefix && r.start < end {
                if r.start > prefix {
                    r.start = replacement_end;
                }
                r.end = if r.end > end {
                    r.end.saturating_add_signed(delta)
                } else {
                    replacement_end
                };
            } else {
                continue;
            }
            h.reviewed = true;
            h.manual = new[r.clone()].to_owned();
            for row in &mut self.rows[h.rows.clone()] {
                row.taken = [false; 2];
            }
        }
    }
}

fn push_lines(output: &mut String, text: &str, crlf: bool) {
    if crlf {
        for line in text.split_inclusive('\n') {
            if let Some(body) = line.strip_suffix('\n') {
                output.push_str(body.strip_suffix('\r').unwrap_or(body));
                output.push_str("\r\n");
            } else {
                output.push_str(line);
            }
        }
    } else {
        output.push_str(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_choices_preserve_endings_and_manual_edits_across_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let sides = [
            "start\nours one\nours two\nbetween\nours last",
            "start\ntheirs one\nbetween\ntheirs last",
        ];
        let base = "start\nbase\nbetween\nold";
        let marked = "start\r\n<<<<< HEAD\r\nours one\r\nours two\r\n||||| base\r\nbase\r\n=====\r\ntheirs one\r\n>>>>> topic\r\nbetween\r\n<<<<< HEAD\r\nours last\r\n||||| base\r\nold\r\n=====\r\ntheirs last\r\n>>>>> topic\r\n";
        let (mut m, mut result) = LineMerge::load(
            dir.path(),
            Language::for_path(Path::new("f.rs")),
            sides,
            base,
            marked,
            5,
        )
        .unwrap();
        assert_eq!(result, "start\r\nbase\r\nbetween\r\nold");
        let first = m.hunks[0].rows.start;
        let second = m.hunks[1].rows.start;
        m.toggle(first + 1, 0, sides, &mut result);
        m.toggle(first, 1, sides, &mut result);
        let saved = m.with_conflict_markers(&result, marked);
        assert_eq!(saved.matches("<<<<< HEAD").count(), 1);
        assert!(saved.starts_with("start\r\ntheirs one\r\nours two\r\nbetween\r\n<<<<< HEAD"));
        m.toggle(second, 1, sides, &mut result);
        assert_eq!(
            result,
            "start\r\ntheirs one\r\nours two\r\nbetween\r\ntheirs last"
        );
        let edited = result.replace("theirs one\r\nours two", "вручную");
        m.edited(&result, &edited);
        result = edited;
        m.toggle(first, 0, sides, &mut result);
        assert_eq!(
            result,
            "start\r\nвручную\r\nours one\r\nbetween\r\ntheirs last"
        );

        m.edited(&result, "новый файл\n");
        result = "новый файл\n".into();
        assert!(m.hunks[0].output.end <= m.hunks[1].output.start);
        m.toggle(second, 0, sides, &mut result);
        assert_eq!(result, "новый файл\nours last");
    }

    #[test]
    fn taking_a_deletion_removes_only_that_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let sides = ["first\nlast\n", "first\nincoming\nextra\nlast\n"];
        let marked = "first\n<<<<<<< HEAD\n=======\nincoming\nextra\n>>>>>>> other\nlast\n";
        let (mut m, mut result) = LineMerge::load(
            dir.path(),
            Language::for_path(Path::new("f")),
            sides,
            "first\nbase\nlast\n",
            marked,
            7,
        )
        .unwrap();
        assert_eq!(result, "first\nbase\nlast\n");
        let row = m.hunks[0].rows.start;
        m.toggle(row, 0, sides, &mut result);
        assert_eq!(result, sides[0]);
        m.toggle(row + 1, 1, sides, &mut result);
        assert_eq!(result, "first\nextra\nlast\n");
    }
}

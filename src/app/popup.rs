//! Completion popup in the editor: `#tag` paths.

use super::*;

impl App {
    pub(super) fn recompute_popup(&mut self) {
        self.popup = None;
        let Some(tab) = self.active_tab() else { return };
        if tab.preview || tab.editor.mode != EditorMode::Insert {
            return;
        }
        let cursor = tab.editor.cursor;
        let Some(row) = tab.editor.lines.get(RowIndex::new(cursor.row)) else {
            return;
        };
        let col = cursor.col.min(row.len());
        let before: &[char] = &row[..col];
        self.popup = self.tag_candidates(before);
    }

    /// `#pre` before the cursor → tag paths starting with `pre`.
    fn tag_candidates(&self, before: &[char]) -> Option<Popup> {
        let hash = before.iter().rposition(|&c| c == '#')?;
        if hash > 0 && !before[hash - 1].is_whitespace() {
            return None;
        }
        let body: String = before[hash + 1..].iter().collect();
        if !body.chars().all(task::is_tag_char) {
            return None;
        }
        let lower = body.to_lowercase();
        let mut candidates: Vec<String> = build_tag_tree(&self.store.tasks, &HashSet::new())
            .rows
            .into_iter()
            .map(|r| r.path)
            .filter(|p| p.starts_with(&lower) && *p != lower)
            .collect();
        candidates.sort();
        candidates.truncate(TAG_POPUP_MAX);
        (!candidates.is_empty()).then(|| Popup {
            candidates,
            sel: 0,
            typed: body.chars().count(),
        })
    }

    pub(super) fn accept_popup(&mut self, sel: Option<usize>) {
        let Some(popup) = self.popup.take() else {
            return;
        };
        let sel = sel.unwrap_or(popup.sel);
        let Some(cand) = popup.candidates.get(sel) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        for c in cand.chars().skip(popup.typed) {
            tab.editor.execute(InsertChar(c));
        }
        self.after_edit();
    }
}

use super::view_model::{Entry, Row, columns};
use crate::i18n::fl;
use std::cell::RefCell;
use tactus_api::Track;
use tactus_core::settings::Column;
use wxdragon::prelude::*;

pub(super) struct MediaList {
    pub list: ListCtrl,
    rows: RefCell<Vec<Row>>,
    marked: RefCell<Option<usize>>,
    columns: RefCell<Vec<Column>>,
}

fn heading(column: Column) -> (String, i32, ListColumnFormat) {
    match column {
        Column::Title => (fl!("column-title"), 340, ListColumnFormat::Left),
        Column::Artist => (fl!("column-artist"), 220, ListColumnFormat::Left),
        Column::Details => (fl!("column-details"), 280, ListColumnFormat::Left),
        Column::Duration => (fl!("column-duration"), 80, ListColumnFormat::Right),
    }
}

/// How to turn the shown rows into new ones: rewrite the changed rows among the first `keep`, delete the
/// rest of the `previous` rows and append whatever follows, so paging adds rows instead of rebuilding.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    rewrite: Vec<usize>,
    keep: usize,
    previous: usize,
}

impl Plan {
    fn between(old: &[Row], old_marked: Option<usize>, new: &[Row], new_marked: Option<usize>) -> Plan {
        let keep = old.len().min(new.len());
        let rewrite = (0..keep)
            .filter(|&index| {
                let (before, after) = (&old[index], &new[index]);
                before != after || (old_marked == Some(before.origin)) != (new_marked == Some(after.origin))
            })
            .collect();
        Plan { rewrite, keep, previous: old.len() }
    }
}

impl MediaList {
    pub(super) fn new(parent: &impl WxWidget, name: &str, columns: &[Column]) -> Self {
        let list = ListCtrl::builder(parent).with_style(ListCtrlStyle::Report).build();
        list.set_accessibility_label(name);
        let media = Self {
            list,
            rows: RefCell::new(Vec::new()),
            marked: RefCell::new(None),
            columns: RefCell::new(Vec::new()),
        };
        media.set_columns(columns);
        media
    }

    pub(super) fn set_columns(&self, columns: &[Column]) {
        let columns = if columns.is_empty() { &[Column::Title][..] } else { columns };
        if *self.columns.borrow() == columns {
            return;
        }
        self.list.clear_all();
        for (index, column) in columns.iter().enumerate() {
            let (text, width, format) = heading(*column);
            self.list.insert_column(index as i64, &text, format, width);
        }
        *self.columns.borrow_mut() = columns.to_vec();
        let (rows, marked) = (self.rows.take(), self.marked.take());
        self.set(rows, marked, None);
    }

    fn write_row(&self, row: i64, entry: &Entry, insert: bool, marked: bool) {
        let texts = columns(entry);
        for (index, column) in self.columns.borrow().iter().enumerate() {
            let mut text = texts[*column as usize].clone();
            if index == 0 && marked {
                text = fl!("queue-current", title = text);
            }
            match index {
                0 if insert => {
                    self.list.insert_item(row, &text, None);
                }
                0 => self.list.set_item_text(row, &text),
                _ => self.list.set_item_text_by_column(row, index as i32, &text),
            }
        }
    }

    pub(super) fn set(&self, rows: Vec<Row>, marked: Option<usize>, select: Option<usize>) {
        let previous = self.selected();
        let consistent = self.list.get_item_count() as usize == self.rows.borrow().len();
        let plan = if consistent {
            Plan::between(&self.rows.borrow(), *self.marked.borrow(), &rows, marked)
        } else {
            Plan { rewrite: Vec::new(), keep: 0, previous: self.list.get_item_count() as usize }
        };
        let resized = plan.keep != plan.previous || plan.keep != rows.len();
        if resized {
            self.list.freeze();
        }
        for row in (plan.keep..plan.previous).rev() {
            self.list.delete_item(row as i64);
        }
        for &index in &plan.rewrite {
            self.write_row(index as i64, &rows[index].entry, false, marked == Some(rows[index].origin));
        }
        for (index, row) in rows.iter().enumerate().skip(plan.keep) {
            self.write_row(index as i64, &row.entry, true, marked == Some(row.origin));
        }
        if resized {
            self.list.thaw();
        }
        *self.rows.borrow_mut() = rows;
        *self.marked.borrow_mut() = marked;
        let count = self.len();
        let lost = resized && self.selected().is_none();
        let target = select.or_else(|| lost.then(|| previous.unwrap_or(0)));
        if let Some(row) = target.filter(|_| count > 0) {
            self.select(row.min(count - 1));
        }
    }

    fn next(&self, after: i64, state: ListItemState) -> Option<usize> {
        usize::try_from(self.list.get_next_item(after, ListNextItemFlag::All, state)).ok()
    }

    pub(super) fn select(&self, row: usize) {
        for selected in self.selection() {
            self.list.set_item_state(selected as i64, ListItemState::None, ListItemState::Selected);
        }
        let state = ListItemState::Selected | ListItemState::Focused;
        self.list.set_item_state(row as i64, state, state);
        self.list.ensure_visible(row as i64);
    }

    pub(super) fn select_all(&self) {
        for row in 0..self.len() {
            self.list.set_item_state(row as i64, ListItemState::Selected, ListItemState::Selected);
        }
    }

    pub(super) fn selected(&self) -> Option<usize> {
        self.next(-1, ListItemState::Focused)
            .filter(|row| self.list.get_item_state(*row as i64, ListItemState::Selected))
            .or_else(|| self.next(-1, ListItemState::Selected))
    }

    pub(super) fn selection(&self) -> Vec<usize> {
        std::iter::successors(self.next(-1, ListItemState::Selected), |row| {
            self.next(*row as i64, ListItemState::Selected)
        })
        .collect()
    }

    pub(super) fn entry(&self, row: usize) -> Option<Entry> {
        self.rows.borrow().get(row).map(|row| row.entry.clone())
    }

    pub(super) fn entries(&self, rows: &[usize]) -> Vec<(usize, Entry)> {
        let all = self.rows.borrow();
        rows.iter().filter_map(|row| all.get(*row)).map(|row| (row.origin, row.entry.clone())).collect()
    }

    pub(super) fn origin(&self, row: usize) -> Option<usize> {
        self.rows.borrow().get(row).map(|row| row.origin)
    }

    pub(super) fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    pub(super) fn tracks_from(&self, row: usize) -> (Vec<Track>, usize) {
        let rows = self.rows.borrow();
        let start = rows.iter().take(row).filter(|row| row.entry.track().is_some()).count();
        (rows.iter().filter_map(|row| row.entry.track()).cloned().collect(), start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::Item;

    fn rows(ids: &[&str]) -> Vec<Row> {
        ids.iter()
            .enumerate()
            .map(|(origin, id)| Row {
                origin,
                entry: Entry::Item(Item::Track(Track { id: (*id).to_owned(), ..Track::default() })),
            })
            .collect()
    }

    #[test]
    fn only_changed_rows_are_rewritten() {
        let old = rows(&["a", "b", "c"]);
        assert_eq!(Plan::between(&old, None, &old, None), Plan { rewrite: vec![], keep: 3, previous: 3 });
        let changed = rows(&["a", "x", "c"]);
        assert_eq!(Plan::between(&old, None, &changed, None).rewrite, [1]);
        assert_eq!(Plan::between(&old, Some(0), &old, Some(2)).rewrite, [0, 2]);
    }

    #[test]
    fn paging_appends_and_shrinking_trims() {
        let old = rows(&["a", "b"]);
        let longer = rows(&["a", "b", "c", "d"]);
        assert_eq!(Plan::between(&old, None, &longer, None), Plan { rewrite: vec![], keep: 2, previous: 2 });
        assert_eq!(Plan::between(&longer, None, &old, None), Plan { rewrite: vec![], keep: 2, previous: 4 });
    }
}

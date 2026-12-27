//! Per-matrix axis preference. Only this editor's view changes, including
//! its cursor, filter, selection and the clipboard. No project edit occurs.
use super::*;

impl CatalogUi {
    pub(in crate::desktop::catalog) fn axes(&self, a: Id) -> MatrixAxes {
        if self.transposed.contains(&a) {
            MatrixAxes::Transposed
        } else {
            MatrixAxes::Original
        }
    }
    pub(in crate::desktop::catalog) fn flip(&mut self, a: Id) {
        if !self.transposed.remove(&a) {
            self.transposed.insert(a);
        }
        self.matrix = None;
        self.grid.flip(a);
        self.pair.flip(a);
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_matrix_axes(&mut self, pair: bool) {
        self.switch(View::Matrix);
        let id = self.catalog.projection;
        self.catalog.flip(id);
        self.matrix_mode(id, pair);
    }
}

//! Byte offsets to line and column.

use crate::TextSize;

/// Maps byte offsets in one source file to 1-based line and column numbers. Columns count
/// characters, not bytes.
pub struct LineIndex<'a> {
  source: &'a str,
  /// Byte offset at which each line starts.
  line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
  pub fn new(source: &'a str) -> Self {
    let mut line_starts = vec![0];
    line_starts.extend(source.match_indices('\n').map(|(offset, _)| offset + 1));
    Self {
      source,
      line_starts,
    }
  }

  /// `(line, column)` of `offset`, both 1-based.
  pub fn line_column(&self, offset: TextSize) -> (usize, usize) {
    let offset = usize::from(offset).min(self.source.len());
    let line = self.line_starts.partition_point(|start| *start <= offset) - 1;
    let column = self.source[self.line_starts[line]..offset].chars().count();
    (line + 1, column + 1)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn line_column_is_one_based_and_counts_characters() {
    let index = LineIndex::new("a = 1\nné = 2\n");
    assert_eq!(index.line_column(TextSize::from(0)), (1, 1));
    assert_eq!(index.line_column(TextSize::from(4)), (1, 5));
    assert_eq!(index.line_column(TextSize::from(6)), (2, 1));
    // `é` is two bytes but one column.
    assert_eq!(index.line_column(TextSize::from(9)), (2, 3));
    assert_eq!(index.line_column(TextSize::from(14)), (3, 1));
  }
}

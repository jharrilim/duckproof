//! Displays, and text with values put in it (6.2.5 to 6.2.7, 2.4.3).

use crate::ty::SetKind;
use super::*;

impl<'m> TyCheck<'m> {
  /// `[a, b]` (6.2.5).
  pub(super) fn infer_list(&mut self, items: &[ExprId]) -> Ty {
    for item in items {
      self.note_alias(*item);
    }
    let items: Vec<Ty> = items.iter().map(|item| self.infer_expr(*item)).collect();
    self.alloc(Ty::list_of(items))
  }

  /// `{a, b}` (6.2.6).
  pub(super) fn infer_set(&mut self, items: &[ExprId]) -> Ty {
    for item in items {
      self.note_alias(*item);
    }
    let held: Vec<Ty> = items.iter().map(|item| self.infer_expr(*item)).collect();
    let elements = collections::element_of(held.clone());
    self.hashed_each(&elements);
    let elements = self.strings_written(items).unwrap_or(elements);
    let set = self.set_holding(SetKind::Set, held.into_iter().map(|item| (item, true)), elements);
    self.alloc(set)
  }

  /// `[first, *rest]`: a tuple, list or `range` of known items unpacked gives those, in order; anything
  /// else that can be gone through, its elements, how many not known.
  pub(super) fn infer_unpacking_display(
    &mut self,
    kind: hir::DisplayKind,
    items: &[(ExprId, bool)],
  ) -> Ty {
    let mut known: Option<Vec<Ty>> = Some(Vec::new());
    let mut elements = Vec::new();
    for (item, unpacked) in items {
      if !*unpacked {
        self.note_alias(*item);
        let ty = self.infer_expr(*item);
        elements.push(ty.clone());
        if let Some(known) = &mut known {
          known.push(ty);
        }
        continue;
      }
      let ty = self.read_only(*item);
      match self.items_unpacked(&ty) {
        Some(items) => {
          elements.extend(items.iter().cloned());
          if let Some(known) = &mut known {
            known.extend(items);
          }
        }
        None => {
          let held = self.load(&ty);
          if !call::known_empty(&held) {
            elements.push(self.elements_consumed(*item, &ty, held));
          }
          known = None;
        }
      }
    }
    match (kind, known) {
      (hir::DisplayKind::Tuple, Some(items)) => Ty::Tuple(items),
      (hir::DisplayKind::Tuple, None) => {
        Ty::Iterable(Box::new(collections::element_of(elements)))
      }
      (hir::DisplayKind::List, Some(items)) => self.alloc(Ty::list_of(items)),
      (hir::DisplayKind::List, None) => self.alloc(Ty::List(
        Box::new(collections::element_of(elements)),
        None,
      )),
      (hir::DisplayKind::Set, known) => {
        let elements = collections::element_of(elements);
        self.hashed_each(&elements);
        let set = match known {
          Some(items) => self.set_holding(SetKind::Set, items.into_iter().map(|item| (item, true)), elements),
          None => Ty::Set(SetKind::Set, Box::new(elements), None),
        };
        self.alloc(set)
      }
    }
  }

  /// `{**defaults, "k": v}`: a dict of known keys unpacked puts those, in order, as if written out;
  /// any other leaves which keys it holds not known.
  pub(super) fn infer_unpacking_dict(&mut self, items: &[(Option<ExprId>, ExprId)]) -> Ty {
    let mut key_tys = Vec::new();
    let mut value_tys = Vec::new();
    let mut entries = Some(ty::Shared::new(ty::Entries::default()));
    let mut known = None;
    for (key, value) in items {
      let Some(key) = key else {
        let ty = self.read_only(*value);
        match self.keys_unpacked(&ty) {
          Some((certain, maybe)) if maybe.is_empty() => {
            for (name, value) in certain {
              let key = Ty::Str(Some(name.into()));
              (entries, known) =
                collections::put_in(entries.as_deref(), known.as_deref(), &key, &value, &|key: &Ty| self.dict_key(key));
              key_tys.push(key);
              value_tys.push(value);
            }
          }
          _ => {
            // What was put in before, as an `update` with the dict leaves it.
            let before = Ty::Dict {
              key: Box::new(Ty::Never),
              value: Box::new(Ty::Never),
              entries: entries.take(),
              known: known.take(),
            };
            let unpacked = self.load(&ty);
            known = collections::updated_known(&before, &unpacked);
            match unpacked {
              Ty::Dict { key, value, .. } => {
                key_tys.push(*key);
                value_tys.push(*value);
              }
              _ => {
                // `{**globals()}`: what the module holds, gone through.
                let mut namespaces = Vec::new();
                ty.namespaces(&mut namespaces);
                for name in namespaces {
                  self.namespace_gone_through(&name);
                }
                key_tys.push(Ty::External);
                value_tys.push(Ty::External);
              }
            }
          }
        }
        continue;
      };
      self.note_alias(*value);
      let key = self.infer_expr(*key);
      let value = self.infer_expr(*value);
      self.hashed(&key);
      (entries, known) =
        collections::put_in(entries.as_deref(), known.as_deref(), &key, &value, &|key: &Ty| self.dict_key(key));
      key_tys.push(key);
      value_tys.push(value);
    }
    self.alloc(Ty::Dict {
      key: Box::new(collections::element_of(key_tys)),
      value: Box::new(collections::element_of(value_tys)),
      entries,
      known,
    })
  }

  /// `{k: v}` (6.2.7).
  pub(super) fn infer_dict(&mut self, items: &[(ExprId, ExprId)]) -> Ty {
    let (keys, values): (Vec<ExprId>, Vec<ExprId>) = items.iter().copied().unzip();
    // Evaluate in source order: key, value, key, value.
    let mut key_tys = Vec::new();
    let mut value_tys = Vec::new();
    for (key, value) in keys.into_iter().zip(values) {
      self.note_alias(value);
      key_tys.push(self.infer_expr(key));
      value_tys.push(self.infer_expr(value));
    }
    for key in &key_tys {
      self.hashed(key);
    }
    // With every key a string written out, what each holds is known.
    // One of a few known keys: an entry under each that may be there. A display of more keys
    // than are followed is not gone through for them.
    let (mut entries, mut known) = (None, None);
    if key_tys.len() <= ty::MAX_ENTRIES {
      entries = Some(ty::Shared::new(ty::Entries::default()));
      for (key, value) in key_tys.iter().zip(&value_tys) {
        (entries, known) =
          collections::put_in(entries.as_deref(), known.as_deref(), key, value, &|key: &Ty| self.dict_key(key));
      }
    }
    self.alloc(Ty::Dict {
      key: Box::new(collections::element_of(key_tys)),
      value: Box::new(collections::element_of(value_tys)),
      entries,
      known,
    })
  }

  /// The text of an f-string (2.4.3), as far as it is known: each piece written out, or put in from a
  /// string, number, `bool` or `None` whose `str` is known, and what it starts and ends with where some
  /// are not known.
  pub(super) fn infer_fstring(&mut self, id: ExprId, pieces: &[hir::FStringPiece]) -> Ty {
    // Its text, as far as it is known: each piece written out, or put in from a string,
    // number, `bool` or `None` whose `str` is known, and what it starts and ends with
    // where some are not known.
    let mut text = Ty::Str(Some(String::new().into()));
    let add = |text: &mut Ty, piece: Option<&str>| {
      let piece = match piece {
        Some(piece) => Ty::Str(Some(piece.into())),
        None => Ty::Str(None),
      };
      *text = Ty::str_concat(text, &piece, ops::MAX_STRING_VALUE).unwrap_or(Ty::Str(None));
    };
    for piece in pieces {
      match piece {
        hir::FStringPiece::Text(written) => {
          add(&mut text, Some(written));
        }
        hir::FStringPiece::Value(value) => {
          let ty = self.infer_expr(*value);
          let shown = match self.load(&ty) {
            Ty::Str(Some(value)) => Some(value.to_string()),
            Ty::Int(Some(value)) => Some(value.to_string()),
            Ty::Bool(Some(true)) => Some("True".to_string()),
            Ty::Bool(Some(false)) => Some("False".to_string()),
            Ty::None => Some("None".to_string()),
            _ => None,
          };
          match shown {
            Some(shown) if !self.scope.heap.is_declared(&ty) => add(&mut text, Some(&shown)),
            _ => add(&mut text, None),
          }
          // Made a string, by `__format__`.
          self.used_unseen(&ty);
        }
        // Shown by its `repr` or `str`, then formatted by the spec (see `strings`).
        hir::FStringPiece::Spec {
          value,
          conversion,
          spec,
        } => {
          let ty = self.infer_expr(*value);
          let shown = self.piece(&ty).and_then(|piece| {
            let piece = match conversion {
              Some('r') => strings::Piece::Str(strings::repr_of(&piece)?),
              Some(_) => strings::Piece::Str(strings::str_of(&piece)),
              None => piece,
            };
            Some(strings::format_spec(&piece, spec))
          });
          match shown {
            Some(strings::Folded::Text(shown)) => add(&mut text, Some(&shown)),
            Some(raised @ strings::Folded::Raises { .. }) => {
              let span = self.module.span(id);
              self.folded(raised, span);
              add(&mut text, None);
            }
            _ => add(&mut text, None),
          }
          self.used_unseen(&ty);
        }
        hir::FStringPiece::Formatted(parts) => {
          for part in parts {
            let ty = self.infer_expr(*part);
            self.used_unseen(&ty);
          }
          add(&mut text, None);
        }
      }
    }
    text
  }
}

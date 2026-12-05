//! `threading` (and `_thread`, where its `local` is defined).

use super::{Base, Known};

pub(super) const KNOWN: &[Known] = &[
  Known::base("_thread._local", Base::ThreadLocal),
  Known::base("_threading_local.local", Base::ThreadLocal),
];

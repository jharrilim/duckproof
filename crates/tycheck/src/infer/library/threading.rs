//! `threading` (and `_thread`, where its `local` is defined).

use super::{Base, Known};

pub(super) const KNOWN: &[Known] = &[
  Known {
    name: "_thread._local",
    maker: None,
    base: Some(Base::ThreadLocal),
  },
  Known {
    name: "_threading_local.local",
    maker: None,
    base: Some(Base::ThreadLocal),
  },
];

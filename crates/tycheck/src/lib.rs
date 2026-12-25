//! Type checking for Python built on duckstruct's ideas: values as types, and structural "duck
//! constraints" inferred for unannotated parameters from how a function uses them.

mod analysis;
mod hash;
mod heap;
mod infer;
mod project;
mod scope;
mod shared_map;
mod signature;
mod stubs;
mod ty;

pub use analysis::{Analysis, Class, Function, Inferred, Project};
pub use signature::{Signature, SignatureParam};
pub use stubs::{PythonVersion, newest_python};
pub use ty::{ClassId, DuckAttr, FuncId, Ty};

/// One file to check.
pub struct SourceFile<'a> {
  /// Its path, which decides its module name; see [`ProjectIndex::new`].
  pub path: &'a str,
  pub source: &'a str,
}

/// Records, for the checks run on this thread from now on, why each object that is given up on
/// was, so that `reveal_type` can say (see `duckproof check --why`).
pub fn set_explaining(on: bool) {
  heap::set_explaining(on);
}

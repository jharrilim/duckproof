//! The maps and sets the checker keeps, hashed with FxHash: names, object and class ids, which
//! it looks up all the time. SipHash, the standard library's default, resists inputs made to
//! collide, which matters to a server and costs a checker reading a project's own code several
//! percent of its time.

pub type IndexMap<K, V> = indexmap::IndexMap<K, V, rustc_hash::FxBuildHasher>;
pub type HashMap<K, V> = std::collections::HashMap<K, V, rustc_hash::FxBuildHasher>;
pub type HashSet<T> = std::collections::HashSet<T, rustc_hash::FxBuildHasher>;

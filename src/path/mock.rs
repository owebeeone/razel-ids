//! `razel-ids::path::mock` — the PATH-TYPES row's reference mock (ContractManifest: Mock path).
//! Deterministic, pure mocks for the two seams the conformance suite needs a producer for:
//! apparent→canonical repo resolution (REQ-PATHTYPES-005) and a `NodeKey` built over the rooted
//! vocabulary (REQ-PATHTYPES-002/006).

use super::{Root, RootId, RootKind, RootedPath, SourceRoot};
use crate::{ApparentRepoName, RepoId};
use razel_core::{Key, KindId};
use std::collections::BTreeMap;

/// The mock rooted node-kind discriminant ("pt").
pub const MOCK_ROOTED_KIND: KindId = KindId(0x7074);

/// Mock repository mapping (REQ-PATHTYPES-005): the ONLY way an apparent repo string becomes a canonical
/// `RepoId` is through a mapping VALUE — there is deliberately no direct conversion. Two different
/// mappings resolving the same apparent name yield distinct canonical ids.
#[derive(Clone, Default, Debug)]
pub struct MockRepoMapping {
    map: BTreeMap<String, RepoId>,
}
impl MockRepoMapping {
    pub fn new() -> MockRepoMapping {
        MockRepoMapping::default()
    }
    pub fn with(mut self, apparent: &str, canonical: &str) -> MockRepoMapping {
        self.map.insert(apparent.to_string(), RepoId::from_canonical(canonical));
        self
    }
    pub fn resolve(&self, apparent: &ApparentRepoName) -> Option<RepoId> {
        self.map.get(apparent.as_str()).cloned()
    }
}

/// Mock node key embedding a `RootedPath` (REQ-PATHTYPES-006 `rooted_path_is_node_key_safe`): the rooted
/// vocabulary is `Eq + Hash + Ord` with a deterministic canonical encoding, so it is a valid `NodeKey`
/// component. A `HostPath` can never appear here: `razel-ids` cannot even name it (the dependency wall),
/// and every carrier below this key rejects host-absolute content at construction
/// (REQ-PATHTYPES-002 `host_path_not_in_node_key`).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct MockRootedKey(pub RootedPath);
impl Key for MockRootedKey {
    fn kind(&self) -> KindId {
        MOCK_ROOTED_KIND
    }
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.0.encode_into(&mut out);
        out
    }
}

/// A ready-made workspace source root for suites.
pub fn mock_workspace_root() -> SourceRoot {
    SourceRoot(Root { id: RootId::from_logical("workspace").expect("logical token"), kind: RootKind::Workspace })
}

//! `razel-ids` — build-domain identities + the **build** progress vocabulary. Kept OUT of `razel-core` so
//! the engine stays build-agnostic (DRR48-3 core-split). Depends only on the generic spine. SKELETON shapes.

/// A label-set fingerprint — shows the (allowed) edge down to the generic spine.
pub type Fingerprint = razel_core::Digest;

// ──────────────── Identities — apparent vs canonical NEVER conflated (path-types REQ-005) ────────────────
/// An apparent repo name as written in a label. It deliberately does **not** convert to `RepoId`:
/// resolution to canonical requires a RepositoryMapping value (the conflation that bit v3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ApparentRepoName(String);
impl ApparentRepoName {
    pub fn new(s: impl Into<String>) -> Self { Self(s.into()) }
    pub fn as_str(&self) -> &str { &self.0 }
}

/// A CANONICAL repo id — constructible only from an already-resolved canonical name.
/// (Deliberately NO `impl From<ApparentRepoName> for RepoId`.)
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct RepoId(String);
impl RepoId {
    pub fn from_canonical(s: impl Into<String>) -> Self { Self(s.into()) }
    pub fn as_str(&self) -> &str { &self.0 }
}

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PackagePath(pub String);
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PackageId { pub repo: RepoId, pub path: PackagePath }
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct TargetName(pub String);
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Label { pub package: PackageId, pub name: TargetName }
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Mnemonic(pub String);

// ──────────────── Logical/build paths (exec-root-relative etc.) — NOT host paths ────────────────
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct RepoPath(pub String);
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ExecPath(pub String);
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct RootRelativePath(pub String);

// ──────────────── Build progress vocabulary (ADR-0007). Build-flavored → lives here, not the spine. ────────────────
/// CLOSED set (no `#[non_exhaustive]`): adding a build activity is an ADR, never a per-rule act.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActivityKind { Load, Eval, Configure, Resolve, Compile, Link, Fetch, Test, Run, Cache }

/// Structured operands — NO `display: String` field (the producer never formats; the display does).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Operands {
    pub target: Option<Label>,
    pub mnemonic: Option<Mnemonic>,
    pub primary_output: Option<ExecPath>,
    pub done: u64,
    pub total: u64,
}

//! `razel-ids::path` — the PATH-TYPES row's logical path/root vocabulary (dev-docs/contracts/path-types.md).
//! Pure values: no syscalls, no graph nodes. After the DRR48-3 core-split the contract's vocabulary spans
//! two crates: the LOGICAL half lives here; the OS-string half (`HostPath`, `OsPathFragment`,
//! `RawSymlinkTarget`, `OsPathPolicy`) lives in `razel-os-api`. This module never names a host-absolute
//! path — that is the point (REQ-PATHTYPES-001/002/006).
//!
//! Red-first mutants (Canonical Mutant Registry; NEVER enable in a real build):
//!   - `mutant_path_allow_dotdot` — `PathFragment::parse` accepts up-level `..` segments, so
//!     `uplevel_dotdot_is_rejected` goes RED.
//!   - `mutant_path_encode_nondeterministic` — the canonical encoding gains a process-varying salt, so
//!     `normalization_is_deterministic` goes RED.

use razel_core::Error;

pub mod mock;

/// True for anything that smells host-absolute: `/x`, `\x`, `C:\x`, `C:/x`, `//unc`.
fn is_host_absolute(raw: &str) -> bool {
    if raw.starts_with('/') || raw.starts_with('\\') {
        return true;
    }
    let b = raw.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' // drive-qualified
}

// ──────────────── PathFragment (REQ-PATHTYPES-001/004) ────────────────
/// Normalized logical path fragment: RELATIVE canonical segments only. Construction is fail-closed:
/// host-absolute forms, up-level `..` segments, empty segments (`a//b`), and platform separators as data
/// (`\`) are all rejected with a typed `Error::Invalid`. `.` segments are normalized away.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct PathFragment {
    segments: Vec<String>,
}
impl PathFragment {
    /// The empty fragment (the root package / an empty relative path).
    pub fn empty() -> PathFragment {
        PathFragment::default()
    }
    pub fn parse(raw: &str) -> Result<PathFragment, Error> {
        let invalid = |detail: String| Error::Invalid { what: "PathFragment".into(), detail };
        if is_host_absolute(raw) {
            return Err(invalid(format!("host-absolute path rejected: {raw:?}")));
        }
        if raw.contains('\\') {
            // Pinned policy: a platform separator is never logical-fragment data (fail-closed).
            return Err(invalid(format!("platform separator '\\' rejected: {raw:?}")));
        }
        let mut segments = Vec::new();
        if raw.is_empty() {
            return Ok(PathFragment { segments });
        }
        for seg in raw.split('/') {
            if seg.is_empty() {
                return Err(invalid(format!("empty segment (`//` or trailing `/`): {raw:?}")));
            }
            if seg == "." {
                continue; // normalized away
            }
            if seg == ".." {
                #[cfg(feature = "mutant_path_allow_dotdot")]
                {
                    segments.push(seg.to_string());
                    continue;
                }
                #[cfg(not(feature = "mutant_path_allow_dotdot"))]
                return Err(invalid(format!("up-level `..` segment rejected: {raw:?}")));
            }
            segments.push(seg.to_string());
        }
        Ok(PathFragment { segments })
    }
    pub fn segments(&self) -> &[String] {
        &self.segments
    }
    pub fn as_canonical_string(&self) -> String {
        self.segments.join("/")
    }
    /// Canonical deterministic encoding: u64-BE segment count, then length-framed segment bytes
    /// (REQ-PATHTYPES-004 determinism; the REQ-CORE-014 family).
    pub fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&(self.segments.len() as u64).to_be_bytes());
        for s in &self.segments {
            out.extend_from_slice(&(s.len() as u64).to_be_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        #[cfg(feature = "mutant_path_encode_nondeterministic")]
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SALT: AtomicU64 = AtomicU64::new(0);
            out.extend_from_slice(&SALT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
        }
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }
}

// ──────────────── Validated constructors for the shipped wrappers (REQ-PATHTYPES-001) ────────────────
// The v1 skeleton wrappers (`RepoPath(pub String)` etc., lib.rs) shipped with open fields — the engine row
// froze against them, so they are not re-shaped. `parse` is the VALIDATED path in: it normalizes via
// `PathFragment` and is what conformance pins. New code should construct through here.
macro_rules! validated_parse {
    ($t:ident) => {
        impl crate::$t {
            /// Fail-closed constructor: rejects host-absolute strings and `..` (REQ-PATHTYPES-001).
            pub fn parse(raw: &str) -> Result<crate::$t, Error> {
                Ok(crate::$t(PathFragment::parse(raw)?.as_canonical_string()))
            }
        }
    };
}
validated_parse!(RepoPath);
validated_parse!(PackagePath);
validated_parse!(RootRelativePath);
validated_parse!(ExecPath);

// ──────────────── Logical roots (REQ-PATHTYPES-006) ────────────────
/// Logical root identity: stable BUILD identity (workspace / canonical repo / output-tree), never a host
/// path. Construction rejects host-absolute strings and separators.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct RootId(String);
impl RootId {
    pub fn from_logical(s: &str) -> Result<RootId, Error> {
        if s.is_empty() || is_host_absolute(s) || s.contains('/') || s.contains('\\') {
            return Err(Error::Invalid {
                what: "RootId".into(),
                detail: format!("a root id is a logical token, never a path: {s:?}"),
            });
        }
        Ok(RootId(s.to_string()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum RootKind {
    Workspace,
    ExternalRepository,
    GeneratedOutput,
}
impl RootKind {
    fn tag(&self) -> u8 {
        match self {
            RootKind::Workspace => 0,
            RootKind::ExternalRepository => 1,
            RootKind::GeneratedOutput => 2,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Root {
    pub id: RootId,
    pub kind: RootKind,
}
impl Root {
    pub fn encode_into(&self, out: &mut Vec<u8>) {
        out.push(self.kind.tag());
        out.extend_from_slice(&(self.id.0.len() as u64).to_be_bytes());
        out.extend_from_slice(self.id.0.as_bytes());
    }
}

/// Root from which source/package files are read (Bazel `Root` as logical identity — it does NOT expose
/// the host path that backs it; binding to a host path happens at the `razel-os-api` seam).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct SourceRoot(pub Root);

/// A package lookup root: a source root plus the package-root-relative prefix being searched.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PackagePathRoot {
    root: SourceRoot,
    package_path: PathFragment,
}
impl PackagePathRoot {
    pub fn new(root: SourceRoot, package_path: &str) -> Result<PackagePathRoot, Error> {
        Ok(PackagePathRoot { root, package_path: PathFragment::parse(package_path)? })
    }
    pub fn root(&self) -> &SourceRoot {
        &self.root
    }
    pub fn package_path(&self) -> crate::PackagePath {
        crate::PackagePath(self.package_path.as_canonical_string())
    }
}

// ──────────────── RootedPath (REQ-PATHTYPES-006/007) ────────────────
/// A source path anchored at a LOGICAL root. `rel` is a normalized root-relative fragment and cannot
/// escape; the pair is a valid `NodeKey` component (see `mock::MockRootedKey`).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct RootedPath {
    root: SourceRoot,
    rel: PathFragment,
}
impl RootedPath {
    pub fn new(root: SourceRoot, rel: PathFragment) -> RootedPath {
        RootedPath { root, rel }
    }
    /// Fail-closed: `raw` goes through `PathFragment::parse` (rejects absolute / `..` / `\`).
    pub fn parse(root: SourceRoot, raw: &str) -> Result<RootedPath, Error> {
        Ok(RootedPath { root, rel: PathFragment::parse(raw)? })
    }
    pub fn root(&self) -> &SourceRoot {
        &self.root
    }
    pub fn rel_fragment(&self) -> &PathFragment {
        &self.rel
    }
    pub fn rel(&self) -> crate::RootRelativePath {
        crate::RootRelativePath(self.rel.as_canonical_string())
    }
    /// Canonical deterministic encoding: root, then rel (REQ-PATHTYPES-006 `rooted_path_is_node_key_safe`).
    pub fn encode_into(&self, out: &mut Vec<u8>) {
        self.root.0.encode_into(out);
        self.rel.encode_into(out);
    }
    /// Join a RAW relative symlink target (REQ-PATHTYPES-007): resolved against this path's PARENT
    /// directory, `.`/`..` interpreted, and the ORIGINAL `SourceRoot` preserved. Escaping past the root
    /// (or an absolute target) is a typed error — crossing a root/repository boundary is the
    /// source-leaves contract's explicit call, never an implicit join.
    pub fn join_raw_target(&self, raw_target: &str) -> Result<RootedPath, Error> {
        let invalid = |detail: String| Error::Invalid { what: "RootedPath::join_raw_target".into(), detail };
        if is_host_absolute(raw_target) {
            return Err(invalid(format!(
                "absolute symlink target crosses the root boundary: {raw_target:?}"
            )));
        }
        let mut stack: Vec<String> = self.rel.segments.to_vec();
        stack.pop(); // the link itself → its parent directory
        for seg in raw_target.split('/') {
            match seg {
                "" | "." => continue, // raw targets are OS-provided; tolerate `//` and `.`
                ".." => {
                    if stack.pop().is_none() {
                        return Err(invalid(format!(
                            "up-level escape past the source root: {raw_target:?}"
                        )));
                    }
                }
                s => stack.push(s.to_string()),
            }
        }
        Ok(RootedPath { root: self.root.clone(), rel: PathFragment { segments: stack } })
    }
}

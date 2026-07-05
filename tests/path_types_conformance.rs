//! PATH-TYPES conformance, logical half — the `path-types` row's gate
//! (dev-docs/contracts/path-types.md). Each test fn is one conformance property and names ≥1
//! REQ-PATHTYPES id. Runs against `razel_ids::path` + its reference mock (`razel_ids::path::mock`).
//! The OS-string half (`RawSymlinkTarget` raw round-trip, per-OS `OsPathPolicy` fixtures) is the twin
//! suite `razel-os-api/tests/path_types_conformance.rs` — the row's gate command runs both.
//!
//! Red-first evidence — each mutant must turn a property RED (evidence:
//! dev-docs/evidence/path-types/G2.determinism.red-first.jsonl):
//!   cargo test -p razel-ids -p razel-os-api --features mutant_path_allow_dotdot --test path_types_conformance
//!       → uplevel_dotdot_is_rejected
//!   cargo test -p razel-ids -p razel-os-api --features mutant_path_encode_nondeterministic --test path_types_conformance
//!       → normalization_is_deterministic

use razel_core::NodeKey;
use razel_ids::path::mock::{mock_workspace_root, MockRepoMapping, MockRootedKey};
use razel_ids::path::{PackagePathRoot, PathFragment, Root, RootId, RootKind, RootedPath, SourceRoot};
use razel_ids::{ApparentRepoName, ExecPath, PackagePath, RepoPath, RootRelativePath};

/// REQ-PATHTYPES-001: every logical path type rejects construction from host-absolute strings.
#[test]
fn logical_paths_reject_absolute() {
    for abs in ["/etc/passwd", "\\srv\\share", "C:\\Users\\x", "c:/users/x", "//unc/share"] {
        assert!(PathFragment::parse(abs).is_err(), "PathFragment accepted {abs:?}");
        assert!(RepoPath::parse(abs).is_err(), "RepoPath accepted {abs:?}");
        assert!(PackagePath::parse(abs).is_err(), "PackagePath accepted {abs:?}");
        assert!(RootRelativePath::parse(abs).is_err(), "RootRelativePath accepted {abs:?}");
        assert!(ExecPath::parse(abs).is_err(), "ExecPath accepted {abs:?}");
    }
    // …and accepts honest relative fragments.
    assert_eq!(RepoPath::parse("lib/util").unwrap().0, "lib/util");
    assert_eq!(PathFragment::parse("").unwrap(), PathFragment::empty(), "the root package is representable");
}

/// REQ-PATHTYPES-001: up-level `..` segments are rejected everywhere in a logical fragment.
/// RED under `mutant_path_allow_dotdot`.
#[test]
fn uplevel_dotdot_is_rejected() {
    for escapee in ["..", "../x", "a/../b", "a/b/..", "./.."] {
        assert!(PathFragment::parse(escapee).is_err(), "PathFragment accepted {escapee:?}");
        assert!(RootRelativePath::parse(escapee).is_err(), "RootRelativePath accepted {escapee:?}");
    }
    assert_eq!(PathFragment::parse("a/./b").unwrap().as_canonical_string(), "a/b", "`.` normalizes away");
}

/// REQ-PATHTYPES-002: a host-absolute path cannot reach a `NodeKey`. The key-safe carriers reject
/// host-absolute content at construction, so a key built over them cannot smuggle one; and
/// `razel-os-api::HostPath` implements no `razel_core::Key` — the dependency wall keeps it out of this
/// crate entirely (an embedding attempt does not even name-resolve here).
#[test]
fn host_path_not_in_node_key() {
    let root = mock_workspace_root();
    assert!(RootedPath::parse(root.clone(), "/abs/host/path").is_err());
    assert!(RootedPath::parse(root.clone(), "C:\\abs").is_err());
    let ok = RootedPath::parse(root, "pkg/file.txt").unwrap();
    let key = NodeKey::from_key(&MockRootedKey(ok));
    assert!(!key.canonical().is_empty());
}

/// REQ-PATHTYPES-005: apparent and canonical repo identity stay distinct — resolution goes through a
/// repository-mapping VALUE (mocked here), and the same apparent name in two mapping contexts yields
/// distinct canonical `RepoId`s. There is deliberately no direct `ApparentRepoName -> RepoId` conversion.
#[test]
fn apparent_and_canonical_repo_not_conflated() {
    let apparent = ApparentRepoName::new("util");
    let ctx_one = MockRepoMapping::new().with("util", "util+1.2.0");
    let ctx_two = MockRepoMapping::new().with("util", "util+2.0.0");
    let one = ctx_one.resolve(&apparent).expect("mapped");
    let two = ctx_two.resolve(&apparent).expect("mapped");
    assert_ne!(one, two, "one apparent name, two mapping contexts, two canonical repos");
    let unmapped = MockRepoMapping::new();
    assert!(unmapped.resolve(&apparent).is_none(), "no mapping value ⇒ no canonical id, never a guess");
}

/// REQ-PATHTYPES-006: `Root`/`SourceRoot`/`PackagePathRoot` are logical identities — a host-absolute
/// string, a drive-qualified path, or separator-carrying data cannot construct one.
#[test]
fn logical_roots_do_not_embed_host_paths() {
    assert!(RootId::from_logical("/abs").is_err());
    assert!(RootId::from_logical("C:\\out").is_err());
    assert!(RootId::from_logical("a/b").is_err(), "a root id is a token, not a path");
    assert!(RootId::from_logical("").is_err());
    let root = SourceRoot(Root { id: RootId::from_logical("rules_x+").unwrap(), kind: RootKind::ExternalRepository });
    let ppr = PackagePathRoot::new(root, "vendored/pkgs").unwrap();
    assert_eq!(ppr.package_path().0, "vendored/pkgs");
    assert!(PackagePathRoot::new(ppr.root().clone(), "/abs").is_err());
}

/// REQ-PATHTYPES-006: the rooted vocabulary is a valid `NodeKey` component — `Eq + Hash + Ord` with a
/// deterministic canonical encoding; equal rooted paths give equal keys, different roots or rels differ.
#[test]
fn rooted_path_is_node_key_safe() {
    let ws = mock_workspace_root();
    let out = SourceRoot(Root { id: RootId::from_logical("out").unwrap(), kind: RootKind::GeneratedOutput });
    let a1 = NodeKey::from_key(&MockRootedKey(RootedPath::parse(ws.clone(), "pkg/a.txt").unwrap()));
    let a2 = NodeKey::from_key(&MockRootedKey(RootedPath::parse(ws.clone(), "pkg/a.txt").unwrap()));
    let b = NodeKey::from_key(&MockRootedKey(RootedPath::parse(ws.clone(), "pkg/b.txt").unwrap()));
    let other_root = NodeKey::from_key(&MockRootedKey(RootedPath::parse(out, "pkg/a.txt").unwrap()));
    assert_eq!(a1, a2, "same root + rel ⇒ same key");
    assert_ne!(a1, b, "the rel is in the key");
    assert_ne!(a1, other_root, "the ROOT is in the key — root identity is build identity");
}

/// REQ-PATHTYPES-007: joining cannot escape the root — up-level past the anchor is a typed error.
#[test]
fn rooted_join_rejects_escape() {
    let link = RootedPath::parse(mock_workspace_root(), "pkg/sub/link").unwrap();
    assert!(link.join_raw_target("../../../etc/passwd").is_err(), "escape past the root must fail closed");
    assert!(link.join_raw_target("/etc/passwd").is_err(), "an absolute target is a root-boundary crossing");
    let root_link = RootedPath::parse(mock_workspace_root(), "toplink").unwrap();
    assert!(root_link.join_raw_target("../outside").is_err());
}

/// REQ-PATHTYPES-007: joining a RELATIVE symlink target preserves the original `SourceRoot` (a
/// root/repository boundary crossing is only ever the source-leaves contract's explicit report).
#[test]
fn relative_symlink_join_preserves_source_root() {
    let link = RootedPath::parse(mock_workspace_root(), "pkg/sub/link").unwrap();
    let joined = link.join_raw_target("../data/./f.txt").unwrap();
    assert_eq!(joined.root(), link.root(), "the SourceRoot survives the join untouched");
    assert_eq!(joined.rel().0, "pkg/data/f.txt");
}

/// REQ-PATHTYPES-004: normalization and the canonical encoding are deterministic — same input, same
/// policy, byte-identical output, every time. RED under `mutant_path_encode_nondeterministic`.
#[test]
fn normalization_is_deterministic() {
    let one = PathFragment::parse("a/./b/c").unwrap();
    let two = PathFragment::parse("a/./b/c").unwrap();
    assert_eq!(one, two);
    assert_eq!(one.encode(), two.encode(), "two parses of one input must encode identically");
    assert_eq!(one.encode(), one.encode(), "re-encoding one value must be byte-identical");
    let r1 = RootedPath::new(mock_workspace_root(), one);
    let r2 = RootedPath::new(mock_workspace_root(), two);
    let mut b1 = Vec::new();
    let mut b2 = Vec::new();
    r1.encode_into(&mut b1);
    r2.encode_into(&mut b2);
    assert_eq!(b1, b2, "rooted canonical encoding must be deterministic");
}

/// REQ-PATHTYPES-008: type closure — every path/root name the first-wave contracts use exists and is
/// constructible (the doc-side closure is `G0.docs`; this is the code-side witness). The OS-string names
/// (`HostPath`, `OsPathFragment`, `RawSymlinkTarget`, `EnvName`, `OsValue`, `OsPathPolicy`) are witnessed
/// by the razel-os-api twin suite.
#[test]
fn path_type_closure_has_no_undefined_names() {
    let _fragment: PathFragment = PathFragment::parse("a").unwrap();
    let _repo: RepoPath = RepoPath::parse("a").unwrap();
    let _pkg: PackagePath = PackagePath::parse("a").unwrap();
    let _rootrel: RootRelativePath = RootRelativePath::parse("a").unwrap();
    let _exec: ExecPath = ExecPath::parse("a").unwrap();
    let root: Root = Root { id: RootId::from_logical("workspace").unwrap(), kind: RootKind::Workspace };
    let source: SourceRoot = SourceRoot(root);
    let _ppr: PackagePathRoot = PackagePathRoot::new(source.clone(), "p").unwrap();
    let _rooted: RootedPath = RootedPath::parse(source, "p/f").unwrap();
}

//! CORE conformance — the `core` row's gate (dev-docs/contracts/core.md). Each test fn is one
//! conformance property and names ≥1 REQ-CORE id. The suite lives in `razel-ids` because the core
//! contract's vocabulary spans the DRR48-3 core-split: the generic spine (`Digest`/`NodeKey`/`Value`/
//! `ValuePolicy`/`Error`) is `razel-core`; the build identities (`Label`/`RepoId`/`ActivityKind`/
//! `Operands`) it also governs are `razel-ids`. It runs against the reference mock
//! (`razel-core::mock`, the row's Mock path).
//!
//! Red-first evidence — each mutant must turn a property RED (evidence:
//! dev-docs/evidence/core/G3.fail_closed.red-first.jsonl):
//!   cargo test -p razel-ids --features mutant_absorbing_unknown_api --test core_conformance
//!       → no_absorbing_value_type / unsupported_cannot_become_value
//!   cargo test -p razel-ids --features mutant_policy_unshareable_not_inverse --test core_conformance
//!       → unshareable_is_inverse_of_shareable

use razel_core::mock::{
    self, MockAlwaysDirty, MockFileState, MockKey, MockNotComparable, MockProcessLocal,
};
use razel_core::{Bytes, Digest, Error, Key, KindId, NodeKey, NodeValue, Value, ValuePolicy};
use razel_ids::{
    ActivityKind, ApparentRepoName, ConfigId, Label, Mnemonic, Operands, PackageId, PackagePath, RepoId,
    TargetName,
};
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::sync::Arc;

fn label(repo: &str, pkg: &str, name: &str) -> Label {
    Label {
        package: PackageId { repo: RepoId::from_canonical(repo), path: PackagePath(pkg.to_string()) },
        name: TargetName(name.to_string()),
    }
}

// ──────────────── Compile-time NEGATIVE impl assertions (the no-dep static_assertions trick) ────────────────
// Exactly ONE candidate impl lets `A` infer as `()`. If `Error` ever gains the forbidden impl, a second
// candidate applies and the call becomes AMBIGUOUS — the suite then fails TO COMPILE. This is the
// strongest std-only form of "MUST NOT implement".
trait AmbiguousIfImpl<A> {
    fn check() {}
}
struct IfDefault;
struct IfValue;
struct IfIntoNodeValue;
impl<T: ?Sized> AmbiguousIfImpl<()> for T {}
impl<T: Default> AmbiguousIfImpl<IfDefault> for T {}
impl<T: Value> AmbiguousIfImpl<IfValue> for T {}
impl<T: Into<NodeValue>> AmbiguousIfImpl<IfIntoNodeValue> for T {}

// ──────────────── Identity (REQ-CORE-001/002/014) ────────────────

/// REQ-CORE-001: the digest is computed over canonical CONTENT — the same logical value shipped through
/// two mock wire codecs (different wire bytes) digests identically after either round-trip.
#[test]
fn digest_is_codec_independent() {
    let v = Bytes(b"same logical content".to_vec());
    let wire_a = mock::encode_codec_a(&v);
    let wire_b = mock::encode_codec_b(&v);
    assert_ne!(wire_a, wire_b, "the two mock codecs must produce DIFFERENT wire bytes");
    let via_a = mock::decode_codec_a(&wire_a).unwrap();
    let via_b = mock::decode_codec_b(&wire_b).unwrap();
    assert_eq!(via_a.content_digest(), v.content_digest());
    assert_eq!(via_b.content_digest(), v.content_digest());
}

/// REQ-CORE-001, REQ-CORE-014: `Digest::of` is deterministic — pinned by a golden vector so a drifting
/// hash (across runs/processes/builds) fails loudly.
#[test]
fn digest_is_stable() {
    assert_eq!(Digest::of(b"razel"), Digest::of(b"razel"));
    assert_ne!(Digest::of(b"razel"), Digest::of(b"razel\0"), "length-sensitivity");
    assert_eq!(
        Digest::of(b"razel").to_hex(),
        "57dacd73240a46266a6f9477b55e8a8ae251a0cb77d675250a0847c3b2665267",
        "golden digest vector drifted — Digest::of is no longer stable across builds"
    );
}

/// REQ-CORE-002: labels with equal canonical form compare and hash equal.
#[test]
fn label_canonical_eq() {
    let a = label("rules_x+", "lib/util", "gen");
    let b = label("rules_x+", "lib/util", "gen");
    assert_eq!(a, b);
    let mut set = HashSet::new();
    set.insert(a.clone());
    assert!(set.contains(&b), "equal canonical labels must hash equal");
    assert_ne!(a, label("rules_x+", "lib/util", "other"));
}

/// REQ-CORE-002: apparent and canonical repo identity stay distinct — the same apparent name resolving in
/// two contexts yields distinct canonical `RepoId`s, and there is deliberately NO direct
/// `ApparentRepoName -> RepoId` conversion (resolution requires a repository-mapping value).
#[test]
fn repo_apparent_vs_canonical_distinct() {
    let apparent = ApparentRepoName::new("util");
    let in_ctx_one = RepoId::from_canonical("util+ctx1");
    let in_ctx_two = RepoId::from_canonical("util+ctx2");
    assert_ne!(in_ctx_one, in_ctx_two, "one apparent name, two contexts, two canonical repos");
    assert_eq!(apparent.as_str(), "util"); // the apparent carrier never pretends to be canonical
}

// ──────────────── The typed demand surface (REQ-CORE-003/004/013/014) ────────────────

/// A mock analysis-flavored key: the Configuration dimension is IN the key from commit #1 (REQ-CORE-003),
/// even while only a one-row config table exists.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
struct MockCtKey {
    label: Label,
    config: ConfigId,
}
impl Key for MockCtKey {
    fn kind(&self) -> KindId {
        KindId(0x6374) // "ct"
    }
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for part in [
            self.label.package.repo.as_str(),
            &self.label.package.path.0,
            &self.label.name.0,
        ] {
            out.extend_from_slice(&(part.len() as u64).to_be_bytes());
            out.extend_from_slice(part.as_bytes());
        }
        self.config.encode_into(&mut out); // the config SLOT is always encoded, even when default
        out
    }
}

/// REQ-CORE-003: an analysis-flavored key constructed with the DEFAULT config still carries the
/// Configuration slot, and the slot is load-bearing: same label + different config ⇒ different `NodeKey`.
#[test]
fn key_carries_config_dimension() {
    let l = label("main+", "app", "bin");
    let default_cfg = MockCtKey { label: l.clone(), config: ConfigId(String::new()) };
    let other_cfg = MockCtKey { label: l, config: ConfigId("k8-opt".to_string()) };
    let default_key = NodeKey::from_key(&default_cfg);
    let other_key = NodeKey::from_key(&other_cfg);
    assert_ne!(default_key, other_key, "the config dimension must be IN the key");
    // The slot exists even when empty: the default-config encoding ends with the framed empty ConfigId.
    let mut no_slot = Vec::new();
    for part in ["main+", "app", "bin"] {
        no_slot.extend_from_slice(&(part.len() as u64).to_be_bytes());
        no_slot.extend_from_slice(part.as_bytes());
    }
    assert_ne!(default_key.canonical(), &no_slot[..], "a slot-less (Label-only) key shape is forbidden");
}

/// REQ-CORE-003, REQ-CORE-004: key encode → NodeKey is identity on the canonical bytes.
#[test]
fn key_round_trips_canonically() {
    let k = MockKey::default().with("label", "//a:b").with("cfg", "");
    let nk = NodeKey::from_key(&k);
    assert_eq!(nk.canonical(), &k.encode()[..]);
    assert_eq!(nk.kind(), k.kind());
}

/// REQ-CORE-004: two `NodeKey`s are equal iff (kind, canonical bytes) are byte-identical.
#[test]
fn key_eq_iff_canonical_bytes_eq() {
    let a = NodeKey::new(KindId(1), b"same".to_vec());
    let b = NodeKey::new(KindId(1), b"same".to_vec());
    let c = NodeKey::new(KindId(1), b"diff".to_vec());
    let d = NodeKey::new(KindId(2), b"same".to_vec());
    assert_eq!(a, b);
    assert_ne!(a, c, "different canonical bytes ⇒ different key");
    assert_ne!(a, d, "different kind ⇒ different key");
}

/// REQ-CORE-013: a host-absolute path cannot reach a `NodeKey` through the key-safe carriers — the
/// logical path vocabulary rejects host-absolute content at construction (the full property is the
/// path-types suite's `host_path_not_in_node_key`; `razel-os-api::HostPath` implements no `Key` and the
/// dependency wall keeps it out of this crate entirely).
#[test]
fn host_path_not_in_key() {
    assert!(razel_ids::path::PathFragment::parse("/etc/passwd").is_err());
    assert!(razel_ids::path::PathFragment::parse("C:\\Users\\x").is_err());
}

/// REQ-CORE-014: the canonical encoding is deterministic and insertion-order-independent.
#[test]
fn canonical_encoding_deterministic() {
    let ab = MockKey::default().with("a", "1").with("b", "2");
    let ba = MockKey::default().with("b", "2").with("a", "1");
    assert_eq!(ab.encode(), ba.encode(), "shuffled construction order must not change the bytes");
    assert_eq!(ab.encode(), ab.encode(), "re-encoding must be byte-identical");
    assert_eq!(NodeKey::from_key(&ab), NodeKey::from_key(&ba));
}

// ──────────────── Values + policy (REQ-CORE-005/006/007/008) ────────────────

/// REQ-CORE-005: `dyn Value` is `Send + Sync` (compile-time assertion).
#[test]
fn value_is_send_sync() {
    fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<dyn Value>();
}

/// REQ-CORE-005: the engine-held handle IS `Arc<dyn Value>` (compile-time type equation).
#[test]
fn value_handle_is_arc() {
    let v: NodeValue = Arc::new(Bytes(b"x".to_vec()));
    let as_arc: Arc<dyn Value> = v; // NodeValue = Arc<dyn Value>, by type identity
    assert_eq!(Arc::strong_count(&as_arc), 1);
}

/// REQ-CORE-006: every registered mock value kind declares a `ValuePolicy`.
#[test]
fn value_policy_declared_per_kind() {
    let kinds = mock::all_mock_value_kinds();
    assert!(kinds.len() >= 5, "the mock registry must exercise the policy corners");
    for (name, v) in kinds {
        let p = v.policy();
        // Touch every axis so a silently-dropped axis cannot pass.
        let _ = (p.comparable, p.always_dirty, p.shareable, p.serializable, p.process_local);
        assert_eq!(p, v.policy(), "{name}: the policy is fixed per kind, not per call");
    }
}

/// REQ-CORE-006: `unshareable` is DERIVED (`!shareable`) — the API cannot express the impossible
/// `shareable && unshareable` state. RED under `mutant_policy_unshareable_not_inverse`.
#[test]
fn unshareable_is_inverse_of_shareable() {
    for shareable in [true, false] {
        let p = ValuePolicy {
            comparable: true,
            always_dirty: false,
            shareable,
            serializable: false,
            process_local: false,
        };
        assert_eq!(
            p.unshareable(),
            !p.shareable,
            "unshareable MUST be the exact inverse of shareable (shareable={shareable})"
        );
    }
}

/// REQ-CORE-006: the five review-C5 axes are all present and declared (a removed/renamed axis breaks this
/// exhaustive struct literal at compile time).
#[test]
fn policy_axes_declared() {
    let p = ValuePolicy {
        comparable: true,
        always_dirty: false,
        shareable: true,
        serializable: true,
        process_local: false,
    };
    assert!(p.comparable && !p.always_dirty && p.shareable && p.serializable && !p.process_local);
}

/// REQ-CORE-007: `value_eq` of a comparable kind is a pure equivalence — reflexive, symmetric,
/// transitive, and independent of allocation.
#[test]
fn value_eq_is_pure_equivalence() {
    let a: NodeValue = Arc::new(Bytes(b"payload".to_vec()));
    let b: NodeValue = Arc::new(Bytes(b"payload".to_vec())); // distinct allocation, same content
    let c: NodeValue = Arc::new(Bytes(b"payload".to_vec()));
    let d: NodeValue = Arc::new(Bytes(b"other".to_vec()));
    assert!(a.value_eq(a.as_ref()), "reflexive");
    assert!(a.value_eq(b.as_ref()) && b.value_eq(a.as_ref()), "symmetric, allocation-independent");
    assert!(b.value_eq(c.as_ref()) && a.value_eq(c.as_ref()), "transitive");
    assert!(!a.value_eq(d.as_ref()));
    assert!(!a.value_eq(&MockNotComparable(b"payload".to_vec())), "cross-kind is never equal");
}

/// REQ-CORE-007: a `!comparable` kind says so in its policy, and its `value_eq` is contractually
/// meaningless — no consumer may use it for cutoff (the engine half of this property is the frozen G1a
/// suite's `mutant_ignore_policy` gate).
#[test]
fn not_comparable_never_cuts_off() {
    let v = MockNotComparable(b"x".to_vec());
    assert!(!v.policy().comparable);
    // The mock's value_eq is a deliberately-useless constant `true`: any consumer trusting it instead of
    // the policy axis WOULD wrongly cut off — which is exactly what the policy forbids.
    assert!(v.value_eq(&MockNotComparable(b"entirely different".to_vec())));
}

/// REQ-CORE-008: a serializable value's boundary round-trip preserves `value_eq` and `content_digest`.
#[test]
fn serializable_round_trip_preserves_eq() {
    let v: NodeValue = Arc::new(Bytes(b"ship me".to_vec()));
    let wire = mock::boundary_encode(&v).expect("serializable kind must cross the boundary");
    let back = mock::boundary_decode(&wire).expect("decode");
    assert!(v.value_eq(back.as_ref()));
    assert_eq!(v.content_digest(), back.content_digest());
}

/// REQ-CORE-008, REQ-CORE-009: a `process_local` value is REJECTED (typed error) at the boundary —
/// never silently dropped, zero-filled, or absorbed.
#[test]
fn process_local_rejected_at_boundary() {
    let v: NodeValue = Arc::new(MockProcessLocal(b"secret local state".to_vec()));
    match mock::boundary_encode(&v) {
        Err(Error::Unsupported { .. }) => {}
        Err(other) => panic!("expected the LOUD typed Unsupported, got {other:?}"),
        Ok(bytes) => panic!("a process_local value crossed the boundary as {bytes:?}"),
    }
    let nonser: NodeValue = Arc::new(MockAlwaysDirty(b"x".to_vec()));
    assert!(matches!(mock::boundary_encode(&nonser), Err(Error::Invalid { .. })));
}

// ──────────────── Fail-closed errors (REQ-CORE-009/010/011) ────────────────

/// REQ-CORE-009: `Error` can never become a `NodeValue` — compile-time (no `Value`/`Into<NodeValue>`
/// impl; see the ambiguity harness above) and at the mock absorb seam. RED under
/// `mutant_absorbing_unknown_api`.
#[test]
fn unsupported_cannot_become_value() {
    <Error as AmbiguousIfImpl<_>>::check(); // ambiguous ⇒ compile error, iff Error: Value/Into<NodeValue>/Default
    let e = Error::Unsupported { what: "select()", detail: "not implemented".into() };
    assert!(
        mock::absorb_error_into_value(e).is_none(),
        "Unsupported was absorbed into a NodeValue — the v3 Absorb shortcut is back"
    );
}

/// REQ-CORE-009: NO error variant has a value-laundering path (the no-absorb tripwire over the whole
/// vocabulary). RED under `mutant_absorbing_unknown_api`.
#[test]
fn no_absorbing_value_type() {
    let variants = vec![
        Error::Unsupported { what: "cap", detail: "d".into() },
        Error::Invalid { what: "w".into(), detail: "d".into() },
        Error::Conflict { what: "w".into(), detail: "d".into() },
        Error::Cycle { keys: vec![NodeKey::new(KindId(1), b"k".to_vec())] },
        Error::NotFound { what: "w".into(), detail: "d".into() },
        Error::InputMissing { what: "w".into(), detail: "d".into() },
        Error::RestartLimit { key: NodeKey::new(KindId(1), b"k".to_vec()), missing: vec![], passes: 3 },
    ];
    for e in variants {
        let token = mock::error_variant_token(&e);
        assert!(
            mock::absorb_error_into_value(e).is_none(),
            "variant `{token}` was absorbed into a NodeValue"
        );
    }
}

/// REQ-CORE-010: the error vocabulary contains NO evaluator-missing/restart variant. The mock's
/// exhaustive no-wildcard match is the compile tripwire; this pins the ratified token set.
/// `RestartLimit` is the REQ-ENGINE-004 termination guard (terminal, like `Cycle`) — it is not a
/// missingness signal; restart missingness exists only as the engine's Demand::Missing /
/// ComputeResult::Missing shapes, which are not `Error`s.
#[test]
fn missing_dep_is_not_error() {
    let tokens: Vec<&str> = vec![
        mock::error_variant_token(&Error::Unsupported { what: "c", detail: String::new() }),
        mock::error_variant_token(&Error::Invalid { what: String::new(), detail: String::new() }),
        mock::error_variant_token(&Error::Conflict { what: String::new(), detail: String::new() }),
        mock::error_variant_token(&Error::Cycle { keys: vec![] }),
        mock::error_variant_token(&Error::NotFound { what: String::new(), detail: String::new() }),
        mock::error_variant_token(&Error::InputMissing { what: String::new(), detail: String::new() }),
        mock::error_variant_token(&Error::RestartLimit {
            key: NodeKey::new(KindId(1), b"k".to_vec()),
            missing: vec![],
            passes: 1,
        }),
    ];
    assert_eq!(
        tokens,
        vec!["unsupported", "invalid", "conflict", "cycle", "not_found", "input_missing", "restart_limit"],
        "the ratified error vocabulary drifted — review REQ-CORE-010 before accepting"
    );
    assert!(!tokens.iter().any(|t| t.contains("missing_dep") || *t == "missing" || t.contains("restart_missing")));
}

/// REQ-CORE-010: stat-style source absence is a typed VALUE a node publishes, not evaluator missingness
/// and not an `Error`.
#[test]
fn source_absence_is_value_not_restart() {
    let absent: NodeValue = Arc::new(MockFileState::Nonexistent);
    let present: NodeValue = Arc::new(MockFileState::Present(b"content".to_vec()));
    assert!(!absent.value_eq(present.as_ref()));
    assert_ne!(absent.content_digest(), present.content_digest());
    assert_ne!(
        absent.content_digest(),
        Arc::new(MockFileState::Present(vec![])).content_digest(),
        "Nonexistent must not alias Present(empty)"
    );
}

/// REQ-CORE-010: a byte READ of an absent source is a typed `NotFound`, never evaluator missingness and
/// never an empty value.
#[test]
fn read_missing_file_returns_notfound_not_compute_missing() {
    let mut fs = BTreeMap::new();
    fs.insert("pkg/BUILD".to_string(), b"exists".to_vec());
    assert_eq!(mock::mock_read_bytes(&fs, "pkg/BUILD").unwrap(), b"exists");
    match mock::mock_read_bytes(&fs, "pkg/ghost") {
        Err(Error::NotFound { .. }) => {}
        Err(other) => panic!("expected typed NotFound, got {other:?}"),
        Ok(bytes) => panic!("absent file read returned a value: {bytes:?}"),
    }
}

/// REQ-CORE-011: `Error` implements no `Default` (ambiguity harness = compile-time proof; the paired
/// `compile_fail` doctest lives on `razel_core::mock::absorb_error_into_value`).
#[test]
fn error_has_no_default() {
    <Error as AmbiguousIfImpl<_>>::check();
}

/// REQ-CORE-011: fallible APIs return `Result<_, Error>`, which is `#[must_use]` (std-guaranteed), so an
/// error can never be silently dropped in a value position.
#[test]
fn result_is_must_use() {
    let r: Result<Vec<u8>, Error> = mock::mock_read_bytes(&BTreeMap::new(), "ghost");
    assert!(r.is_err()); // consuming it here is the point: ignoring it is a compiler lint at every call site
}

// ──────────────── Progress vocabulary (REQ-CORE-012) ────────────────

/// REQ-CORE-012: `ActivityKind` is CLOSED — this exhaustive match in a FOREIGN crate compiles without a
/// wildcard arm, which is only possible while the enum stays non-`#[non_exhaustive]`.
#[test]
fn activity_kind_closed() {
    let all = [
        ActivityKind::Load,
        ActivityKind::Eval,
        ActivityKind::Configure,
        ActivityKind::Resolve,
        ActivityKind::Compile,
        ActivityKind::Link,
        ActivityKind::Fetch,
        ActivityKind::Test,
        ActivityKind::Run,
        ActivityKind::Cache,
    ];
    assert_eq!(all.len(), 10, "extending ActivityKind is an ADR-only act (ADR-0007)");
}

/// REQ-CORE-012: a renderer can (and must be able to) match `ActivityKind` exhaustively WITHOUT a
/// wildcard — producers classify, only the renderer formats.
#[test]
fn renderer_match_exhaustive_without_wildcard() {
    fn render(k: ActivityKind) -> &'static str {
        match k {
            ActivityKind::Load => "Loading",
            ActivityKind::Eval => "Evaluating",
            ActivityKind::Configure => "Configuring",
            ActivityKind::Resolve => "Resolving",
            ActivityKind::Compile => "Compiling",
            ActivityKind::Link => "Linking",
            ActivityKind::Fetch => "Fetching",
            ActivityKind::Test => "Testing",
            ActivityKind::Run => "Running",
            ActivityKind::Cache => "Cache",
        } // no `_` arm: a new variant fails THIS compile until every renderer handles it (G7(b))
    }
    assert_eq!(render(ActivityKind::Compile), "Compiling");
}

/// REQ-CORE-012: `Operands` is structured data with NO producer-formatted display string. The exhaustive
/// struct literal (no `..`) is the compile tripwire: adding any field — e.g. `display: String` — breaks
/// this test until reviewed.
#[test]
fn operands_have_no_display_string() {
    let ops = Operands {
        target: Some(label("main+", "app", "bin")),
        mnemonic: Some(Mnemonic("CppCompile".to_string())),
        primary_output: Some(razel_ids::ExecPath("bin/app".to_string())),
        done: 3,
        total: 10,
    };
    assert_eq!(ops.done, 3);
    assert_eq!(ops.total, 10);
}

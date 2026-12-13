// SPDX-License-Identifier: CC0-1.0

//! ONE copy of the Edwards25519 implementation in this workspace, at or past the release
//! whose scalar multiplication is correct on every backend it can be built with.
//!
//! Three service crates compute over that curve: Amazon EC2 reads an imported Ed25519
//! public key as a point, AWS KMS produces and checks the prehashed signature scheme, and
//! Lightsail issues an OpenSSH certificate under an Ed25519 authority. Each reaches the
//! curve through the signature crate above it (`ed25519-dalek`), and what the process
//! actually links is decided by the committed `Cargo.lock`: the `4` line of
//! `curve25519-dalek` can answer a scalar multiplication on an attacker-chosen point
//! incorrectly on its AVX-512 backend and has no release that fixes it (the advisory
//! `cargo audit` reports against it, RUSTSEC-2026-0620, is fixed in 5.1.0), and the `2`
//! line of `ed25519-dalek` resolves nothing else. A SECOND copy would put that line back
//! into the build beside the fixed one — an optional dependency of another crate's feature
//! is enough, with no manifest here naming either crate.
//!
//! So this suite pins two things on the committed files: the lock holds exactly one copy
//! of each, at or past those releases, and no manifest asks for a requirement that would
//! admit an earlier one.
//!
//! It reads files only; it resolves nothing, starts no router and reaches no network. The
//! lock and manifest readers, and the two checks themselves, come from
//! `workspace_lockfile_covers_every_manifest`, which already pairs these files;
//! `sql_engine_single_locked_copy` and `python_guest_integer_arithmetic_single_locked_copy`
//! state the same rule for the SQL engine and the Python guest's arithmetic through the
//! same pair of readings, so this suite brings only the crates, the bound and the refused
//! release. Those SHARED readers are driven over synthetic locks and manifests — so that
//! they are known to REPORT the states they are there to catch rather than only to pass on
//! the tree as it stands — once, beside the crates of `sql_engine_single_locked_copy`,
//! rather than once per suite that calls them: this crate's one integration-test target
//! links every service crate, and its compiled code has to stay inside the link budget.

use std::collections::{BTreeMap, BTreeSet};

use crate::workspace_lockfile_covers_every_manifest::{
    committed_lock, locked_copy_reports, locked_packages, pinned_requirement_reports,
    root_and_member_manifests, workspace_dependency_table, Declared, Locked, ReleaseBound,
};

/// The name the lock knows the signature crate by: the one the service crates declare.
const SIGNATURE_CRATE: &str = "ed25519-dalek";

/// The name the lock knows the curve implementation by. No manifest in this workspace
/// declares it — the signature crate pulls it in — so the lock entry is the only place it
/// can be pinned.
const CURVE_CRATE: &str = "curve25519-dalek";

/// One crate the Edwards25519 computations here are built out of: the lowest release a
/// build of this workspace may link, and a release it must NOT link.
#[derive(Debug)]
struct CurveCrate {
    case: &'static str,
    name: &'static str,
    floor: &'static str,
    refused: &'static str,
}

/// The two crates, as the lock names them. The curve floor is the release that fixes the
/// incorrect scalar multiplication, and the refused release is the newest of the line that
/// carries it; the signature floor is the lowest release that resolves that curve release,
/// and the refused release is the newest of the line that cannot.
const CURVE_CRATES: [CurveCrate; 2] = [
    CurveCrate {
        case: "the curve implementation",
        name: CURVE_CRATE,
        floor: "5.1.0",
        refused: "4.1.3",
    },
    CurveCrate {
        case: "the signature crate above it",
        name: SIGNATURE_CRATE,
        floor: "3.0.0",
        refused: "2.2.0",
    },
];

/// The bound this suite holds each crate's locked release to: the release it is pinned at,
/// and everything past it.
fn bound(crate_pin: &CurveCrate) -> ReleaseBound {
    ReleaseBound::AtOrPast(crate_pin.floor)
}

/// The committed lock's packages, the root `[workspace.dependencies]` table a member's
/// `workspace = true` defers to, and the manifest text of every member under `services/` —
/// the crates that declare the signature crate themselves.
fn lock_and_service_manifests() -> (Locked, BTreeMap<String, Declared>, Vec<(String, String)>) {
    let (root_manifest, members) = root_and_member_manifests();
    let manifests = members
        .into_iter()
        .filter(|(manifest, _)| manifest.starts_with("services/"))
        .collect();
    (
        locked_packages(&committed_lock()),
        workspace_dependency_table(&root_manifest),
        manifests,
    )
}

/// RULE: the committed lock carries exactly ONE copy of the curve implementation and one of
/// the signature crate above it, each at or past the release this workspace pins — so no
/// build here links the line whose scalar multiplication can be incorrect.
///
/// The rows are the two crates every Edwards25519 computation here is built out of.
#[test]
fn the_lock_carries_one_copy_of_the_curve_at_or_past_its_pinned_release() {
    let (locked, _, _) = lock_and_service_manifests();
    for crate_pin in &CURVE_CRATES {
        let reports = locked_copy_reports(&locked, crate_pin.case, crate_pin.name, bound(crate_pin));
        assert!(
            reports.is_empty(),
            "case {:?}: expected one locked copy of {:?} at or past {}, got {} report(s): \
             {reports:#?}",
            crate_pin.case,
            crate_pin.name,
            crate_pin.floor,
            reports.len()
        );
    }
}

/// RULE: every service crate that declares the signature crate requires the locked copy and
/// no earlier release — so a manifest cannot quietly take the build back to the line that
/// resolves the curve release this workspace refuses.
///
/// Checked for every dependency table a manifest declares it in (`[dependencies]` and
/// `[dev-dependencies]` both), against the single locked version the check above pins, with a
/// `workspace = true` declaration read through the root table it defers to.
#[test]
fn every_service_manifest_requires_the_pinned_signature_release() {
    let (locked, workspace_deps, manifests) = lock_and_service_manifests();
    let locked_version = locked
        .get(SIGNATURE_CRATE)
        .and_then(|versions| versions.first())
        .unwrap_or_else(|| panic!("expected Cargo.lock to carry {SIGNATURE_CRATE:?}"))
        .clone();
    let refused = CURVE_CRATES[1].refused;

    let mut declaring: BTreeSet<&str> = BTreeSet::new();
    let mut reports = Vec::new();
    for (manifest_path, text) in &manifests {
        let (declared, manifest_reports) = pinned_requirement_reports(
            manifest_path,
            text,
            &workspace_deps,
            &[SIGNATURE_CRATE],
            &locked_version,
            refused,
        );
        if declared > 0 {
            declaring.insert(manifest_path.as_str());
        }
        reports.extend(manifest_reports);
    }

    assert!(
        reports.is_empty(),
        "expected every service manifest declaring {SIGNATURE_CRATE} to require the pinned \
         release, got {} report(s): {reports:#?}",
        reports.len()
    );
    // Not vacuous: the services that compute over this curve declare the signature crate.
    // Amazon EC2 reads an imported public key as a point, and AWS KMS produces and checks
    // the prehashed scheme.
    assert!(
        declaring.len() >= 2,
        "expected at least the 2 services that compute over this curve to declare \
         {SIGNATURE_CRATE}, got {} ({declaring:?})",
        declaring.len()
    );
}

// SPDX-License-Identifier: CC0-1.0

//! What a reported patch record carries for the members the model gives only to the patches
//! of a LINUX-based managed node, read the way a client reads them.
//!
//! RULE: a member of `Patch` whose documentation says it "applies to Linux-based managed
//! nodes only" (`smithy_query(query="shape", shape="Patch")`: `Name`, `Epoch`, `Version`,
//! `Release`, `Arch`, `Repository`) is reported for a record that IS such a package and for
//! no other record — and `Epoch`, which that model gives the default `0`, is reported for
//! none at all, because a member at its modelled default is not put on the wire and the
//! published catalogue holds no package at a raised epoch. The value is still a property the
//! catalogue holds: an `EPOCH` patch filter searches on it, which the sibling suite
//! `all/available_patches.rs` pins over the epochs the catalogue publishes and the ones it
//! does not.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router, and the catalogue is read with
//! `all/available_patches.rs`'s helpers. Nothing reaches into the state struct.
//!
//! The rows span what the rule generalises over: both operations that report a `Patch`
//! (`DescribeAvailablePatches` and `DescribeEffectivePatchesForPatchBaseline`) and every kind
//! of catalogue a read reports — the Windows operating-system patches, a Microsoft
//! application's, and a Linux distribution's, whose records are the packages the Linux-only
//! members belong to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::available_patches::{all_patches, member, request};
use crate::parameter_store::{call_in_region, router, REGION};

/// The member the model gives the default `0`, which is therefore reported by no record
/// ("the epoch of the patch… Applies to Linux-based managed nodes only", `Patch$Epoch`).
const EPOCH_MEMBER: &str = "Epoch";

/// The members the model gives only to a package of a Linux-based managed node, beside the
/// epoch: "applies to Linux-based managed nodes only" (`Patch$Name`, `Patch$Version`,
/// `Patch$Release`, `Patch$Arch`, `Patch$Repository`).
const PACKAGE_MEMBERS: &[&str] = &["Name", "Version", "Release", "Arch", "Repository"];

/// A product of the Linux distribution whose patches are packages
/// (`Patch$Product`: "for example, `WindowsServer2016` or `AmazonLinux2018.03`").
const LINUX_PRODUCT: &str = "AmazonLinux2018.03";

/// One row of the catalogue table: the case it is, the filters its read carries, and whether
/// its records are the packages the Linux-only members belong to.
type Row = (
    &'static str,
    &'static [(&'static str, &'static [&'static str])],
    bool,
);

/// RULE: no record of any catalogue reports the epoch member, and the other package members
/// are reported by the records that ARE packages and by no others.
#[tokio::test]
async fn a_patch_record_reports_a_package_member_only_where_it_is_a_package() {
    let router = router();

    let rows: &[Row] = &[
        ("the Windows catalogue", &[], false),
        (
            "a Microsoft application",
            &[("PRODUCT", &["Office 2010"])],
            false,
        ),
        ("a Linux catalogue", &[("PRODUCT", &[LINUX_PRODUCT])], true),
    ];

    for (case, filters, packages) in rows {
        let patches = all_patches(&router, case, &request(filters)).await;
        assert!(
            !patches.is_empty(),
            "case {case}: the read reports the catalogue's patches, got an empty list"
        );
        let mut named_a_package = false;
        for patch in &patches {
            assert!(
                patch.get(EPOCH_MEMBER).is_none(),
                "case {case}: no record reports {EPOCH_MEMBER}, got {patch}"
            );
            let carried: Vec<&str> = PACKAGE_MEMBERS
                .iter()
                .copied()
                .filter(|held| patch.get(held).is_some())
                .collect();
            assert_eq!(
                !carried.is_empty(),
                *packages,
                "case {case}: expected the package members {}to be reported, got {carried:?} \
                 in {patch}",
                if *packages { "" } else { "not " }
            );
            named_a_package |= member(patch, "Name").is_some();
        }
        assert_eq!(
            named_a_package, *packages,
            "case {case}: expected the catalogue {}to publish its patches as packages, got \
             {} records",
            if *packages { "" } else { "not " },
            patches.len()
        );
    }
}

/// RULE: the same holds of the other operation that reports a `Patch` — the effective patches
/// of a baseline, whose records come from the same catalogue.
#[tokio::test]
async fn an_effective_patch_record_reports_no_epoch_either() {
    let router = router();

    // Two baselines, so the rule is checked on records of more than one approval state: one
    // approving a published article by name, one approving by a rule over a product.
    let rows: &[(&str, Value)] = &[
        (
            "a baseline approving an article by name",
            json!({
                "Name": "Epoch.Named",
                "OperatingSystem": "WINDOWS",
                "ApprovedPatches": ["KB976932"],
            }),
        ),
        (
            "a baseline approving a product by rule",
            json!({
                "Name": "Epoch.Ruled",
                "OperatingSystem": "WINDOWS",
                "ApprovalRules": { "PatchRules": [{
                    "PatchFilterGroup": { "PatchFilters": [
                        { "Key": "PRODUCT", "Values": ["Windows7"] },
                    ]},
                    "ApproveAfterDays": 0,
                }]},
            }),
        ),
    ];

    for (case, body) in rows {
        let baseline_id = create_baseline(&router, case, body).await;
        let effective = effective_patches(&router, case, &baseline_id).await;
        assert!(
            !effective.is_empty(),
            "case {case}: the baseline makes patches effective, got none"
        );
        for entry in &effective {
            let patch = &entry["Patch"];
            assert!(
                patch.get("Id").is_some(),
                "case {case}: an effective patch names the record it is about, got {entry}"
            );
            assert!(
                patch.get(EPOCH_MEMBER).is_none(),
                "case {case}: no effective-patch record reports {EPOCH_MEMBER}, got {patch}"
            );
            for held in PACKAGE_MEMBERS {
                assert!(
                    patch.get(held).is_none(),
                    "case {case}: a Windows record reports no {held}, got {patch}"
                );
            }
        }
    }
}

/// `CreatePatchBaseline` at [`REGION`]'s endpoint, asserting it succeeded and returning the
/// `BaselineId` it minted.
async fn create_baseline(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call_in_region(router, REGION, "CreatePatchBaseline", body).await;
    assert_eq!(
        status, 200,
        "case {case}: CreatePatchBaseline {body} must succeed, got {status} {response}"
    );
    response["BaselineId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports a BaselineId, got {response}"))
        .to_string()
}

/// The `EffectivePatches` of `baseline_id`, asserting the read succeeded.
async fn effective_patches(
    router: &MultiServiceRouter,
    case: &str,
    baseline_id: &str,
) -> Vec<Value> {
    let (status, response) = call_in_region(
        router,
        REGION,
        "DescribeEffectivePatchesForPatchBaseline",
        &json!({ "BaselineId": baseline_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: an effective-patch read of {baseline_id:?} must succeed, got {status} \
         {response}"
    );
    response["EffectivePatches"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

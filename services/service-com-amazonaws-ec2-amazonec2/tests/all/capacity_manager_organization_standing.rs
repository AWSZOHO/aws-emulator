// SPDX-License-Identifier: CC0-1.0

//! The STANDING in an AWS Organization that EC2 Capacity Manager's organization-wide
//! aggregation scope is judged by: EC2 and AWS Organizations over ONE shared engine, exactly as
//! the assembled router mounts them, driven over each service's own wire.
//!
//! The rule under test: **`UpdateCapacityManagerOrganizationsAccess` "controls whether Capacity
//! Manager can aggregate data from all accounts in your Amazon Web Services Organization or only
//! from the current account", so widening the scope to the organization is a statement about
//! every account in it — a facility the organization's MANAGEMENT account turns on ("the account
//! whose user is calling the CreateOrganization operation automatically becomes the management
//! account of the new organization"; every other account reads and changes nothing of the
//! organization). So the widening is served only for an account that ADMINISTERS an organization,
//! and refused 400 `CapacityManager.OrganizationTrustedAccessDisabled` for every account that
//! does not — one that belongs to no organization AND a MEMBER of an organization another
//! account manages — with nothing stored by the refusal.**
//!
//! Belonging to an organization is the standing this emulator used to judge by, which is what
//! made a member account's widening succeed; the member row below is what pins the difference.
//!
//! The standing is AWS Organizations' own record, which EC2 keeps no copy of: it READS it over
//! the emulator's in-process callback when the request arrives. So the cover needs both services,
//! and it mounts the one that OWNS organizations beside this one on a single engine — the way
//! [`super::image_organization_path_stamping`] and the KMS, Resource Groups and Amazon S3 suites
//! of this crate mount theirs — rather than growing the router's own test binary, which is at its
//! link ceiling.
//!
//! The `DryRun` flag asks about the CALLER rather than about the work, so it is answered ahead of
//! that standing: a dry run is answered 412 `DryRunOperation` from every standing alike and
//! performs nothing, and only the request behind it is answered by where the account stands.
//!
//! The rows differ along what the rule generalises over: the standing itself (none, a member of
//! another account's organization, the management account of one, and an account that managed one
//! and then deleted it — the standing is read at the moment of the call, not cached), the feature
//! set the organization holds, and the Region the EC2 call is signed for.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_organizations_awsorganizationsv20161128 as organizations;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::image_organization_path_stamping::organizations_call;
use super::wire::{param, Param};

/// The code EC2 answers a request for cross-account aggregation from an account that has no
/// standing to aggregate across an organization. Spelled out here rather than read from the
/// crate, because the wording IS the requirement.
const TRUSTED_ACCESS_DISABLED: &str = "CapacityManager.OrganizationTrustedAccessDisabled";

/// The sentence that refusal carries.
const TRUSTED_ACCESS_DISABLED_MESSAGE: &str = "This account can't access Capacity Manager with \
     AWS Organizations. Enable trusted access or use account mode.";

/// The code and the sentence EC2 answers a request that carries the `DryRun` flag and would have
/// been served. Spelled out here, like the refusal above, because the wording IS the requirement.
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_OPERATION_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// Where the calling account stands in an organization when the widening is asked for.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// The account belongs to NO organization: the membership a mounted Organizations control
    /// plane presents is left, the way that member account's own `LeaveOrganization` leaves it.
    NoOrganization,
    /// A MEMBER of an organization ANOTHER account manages — the position an account the
    /// organization's management account created inside it holds, which this emulator's mounted
    /// Organizations control plane presents.
    MemberOfAnothersOrganization,
    /// The MANAGEMENT account of an organization this account created over the wire.
    ManagementAccount,
    /// An account that managed an organization and then deleted it over the wire, so it stands
    /// nowhere again.
    ManagedThenDeleted,
}

/// EC2 and AWS Organizations over ONE shared engine, request authentication off (these tests
/// sign nothing — they only carry the `Credential=` scope the envelope and the Region are read
/// from). The engine is handed back so a row can put the account in the standing it is about.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(organizations::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// The Organizations store this engine bears, which is where a membership of an organization
/// ANOTHER account manages is recorded (no request of this account's own establishes one: only
/// that organization's management account could invite or create it).
fn organizations_store(
    engine: &Arc<engine::InMemoryEngine>,
) -> engine::ServiceState<
    organizations::state::ComAmazonawsOrganizationsAwsorganizationsv20161128State,
> {
    organizations::state::service_state(&**engine).expect("the engine bears the Organizations store")
}

/// Put the account in `standing`, with `feature_set` the mode the organization behind it holds.
async fn take_standing(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    standing: Standing,
    feature_set: &str,
) {
    // Every row starts from an account that belongs to nothing: mounting the control plane
    // presents a membership of an organization another account manages, which the rows that are
    // about another standing leave through the one definition of leaving the Organizations crate
    // owns.
    organizations_store(engine).lock().clear_membership();
    match standing {
        Standing::NoOrganization => {}
        Standing::MemberOfAnothersOrganization => {
            organizations_store(engine)
                .lock()
                .join_member_organization(feature_set);
        }
        Standing::ManagementAccount | Standing::ManagedThenDeleted => {
            let created = organizations_call(
                router,
                case,
                "CreateOrganization",
                &::serde_json::json!({ "FeatureSet": feature_set }),
            )
            .await;
            assert_eq!(
                created["Organization"]["MasterAccountId"].as_str(),
                Some(::engine::emulator_account_id()),
                "case {case:?}: the create makes the calling account the management account, \
                 got {created}"
            );
            if matches!(standing, Standing::ManagedThenDeleted) {
                organizations_call(router, case, "DeleteOrganization", &::serde_json::json!({}))
                    .await;
            }
        }
    }
}

/// `EnableCapacityManager` for the account's OWN scope, which every row starts from so that no
/// row is refused for Capacity Manager being off.
async fn enable_capacity_manager(router: &MultiServiceRouter, case: &str, region: &str) {
    let (status, body) = call(
        router,
        region,
        "EnableCapacityManager",
        &[param("OrganizationsAccess", "false")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EnableCapacityManager to be served in {region}, \
         got {status} with body {body}"
    );
}

/// Ask `UpdateCapacityManagerOrganizationsAccess` for `organizations_access` in `region`.
async fn update_scope(
    router: &MultiServiceRouter,
    region: &str,
    organizations_access: &str,
) -> (u16, String) {
    let params: Vec<Param> = vec![param("OrganizationsAccess", organizations_access)];
    call(
        router,
        region,
        "UpdateCapacityManagerOrganizationsAccess",
        &params,
    )
    .await
}

/// The `organizationsAccess` `GetCapacityManagerAttributes` reports in `region`, which must be
/// served: what the NEXT caller sees, as opposed to what this one was answered.
async fn reported_scope(router: &MultiServiceRouter, case: &str, region: &str) -> String {
    let (status, body) = call(router, region, "GetCapacityManagerAttributes", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCapacityManagerAttributes to be served in {region}, \
         got {status} with body {body}"
    );
    element(&body, "organizationsAccess")
        .unwrap_or_else(|| panic!("case {case:?}: expected an organizationsAccess, got {body}"))
}

/// The widening is served for the account that ADMINISTERS an organization and refused for every
/// other standing — including a member of an organization another account manages — and a refused
/// widening stores nothing.
#[tokio::test]
async fn the_organization_wide_scope_is_the_management_accounts_to_set() {
    /// One row: the standing, and whether the widening is served for it.
    struct Row {
        standing: Standing,
        served: bool,
    }
    let rows = [
        Row {
            standing: Standing::NoOrganization,
            served: false,
        },
        Row {
            standing: Standing::MemberOfAnothersOrganization,
            served: false,
        },
        Row {
            standing: Standing::ManagementAccount,
            served: true,
        },
        Row {
            standing: Standing::ManagedThenDeleted,
            served: false,
        },
    ];
    // The model's own `OrganizationFeatureSet` catalogue, which this scope does not turn on, and
    // the Regions the EC2 call is signed for: the setting is a fact of the ACCOUNT, so the Region
    // selects nothing, and a row of each is driven to say so.
    let feature_sets = organizations::ops::types::ORGANIZATION_FEATURE_SET_VALUES;
    let regions = ["us-west-2", "eu-central-1", "ap-southeast-1", "us-gov-west-1"];

    for Row { standing, served } in rows {
        for (index, feature_set) in feature_sets.iter().enumerate() {
            let region = regions[index % regions.len()];
            let case = format!("{standing:?} with FeatureSet={feature_set} in {region}");
            let (router, engine) = emulator();
            take_standing(&router, &engine, &case, standing, feature_set).await;
            enable_capacity_manager(&router, &case, region).await;
            assert_eq!(
                reported_scope(&router, &case, region).await,
                "false",
                "case {case:?}: expected the enable to leave the scope at the account"
            );

            let (status, body) = update_scope(&router, region, "true").await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the widening to be served, got {status} with \
                     body {body}"
                );
                assert_eq!(
                    element(&body, "organizationsAccess").as_deref(),
                    Some("true"),
                    "case {case:?}: expected the update to answer organizationsAccess true, \
                     got {body}"
                );
                assert_eq!(
                    reported_scope(&router, &case, region).await,
                    "true",
                    "case {case:?}: expected the stored organizationsAccess true"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: expected the widening to be refused, got {status} with body {body}"
            );
            assert_eq!(
                (error_code(&body), error_message(&body)),
                (
                    TRUSTED_ACCESS_DISABLED.to_string(),
                    TRUSTED_ACCESS_DISABLED_MESSAGE.to_string()
                ),
                "case {case:?}: expected the no-standing refusal, got {body}"
            );
            assert_eq!(
                reported_scope(&router, &case, region).await,
                "false",
                "case {case:?}: expected the refused widening to store nothing"
            );
        }
    }
}

/// The `DryRun` short-circuit stands AHEAD of the standing: a dry run asks whether the CALLER
/// may make the request, so it is answered 412 `DryRunOperation` from every standing alike — the
/// standing decides only what the request behind it is answered — and it performs nothing, so the
/// scope a later read reports is the one the account already held whichever way the real call
/// would have gone.
#[tokio::test]
async fn a_dry_run_is_answered_ahead_of_the_standing() {
    /// One row: the standing, and whether the real widening behind the dry run is served for it.
    struct Row {
        standing: Standing,
        served: bool,
    }
    let rows = [
        Row {
            standing: Standing::NoOrganization,
            served: false,
        },
        Row {
            standing: Standing::MemberOfAnothersOrganization,
            served: false,
        },
        Row {
            standing: Standing::ManagementAccount,
            served: true,
        },
        Row {
            standing: Standing::ManagedThenDeleted,
            served: false,
        },
    ];
    // The organization behind a standing holds one of the model's own `OrganizationFeatureSet`
    // values; this scope turns none of them on, and the suite above drives every one of them, so
    // one is enough here.
    let feature_set = organizations::ops::types::ORGANIZATION_FEATURE_SET_VALUES[0];
    let region = "us-east-1";

    for Row { standing, served } in rows {
        let case = format!("a dry-run widening as {standing:?}");
        let (router, engine) = emulator();
        take_standing(&router, &engine, &case, standing, feature_set).await;
        enable_capacity_manager(&router, &case, region).await;

        let (status, body) = call(
            &router,
            region,
            "UpdateCapacityManagerOrganizationsAccess",
            &[
                param("OrganizationsAccess", "true"),
                param("DryRun", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, 412,
            "case {case:?}: expected the dry run to be answered 412, got {status} with body {body}"
        );
        assert_eq!(
            (error_code(&body), error_message(&body)),
            (
                DRY_RUN_OPERATION.to_string(),
                DRY_RUN_OPERATION_MESSAGE.to_string()
            ),
            "case {case:?}: expected the dry-run answer, got {body}"
        );
        assert_eq!(
            reported_scope(&router, &case, region).await,
            "false",
            "case {case:?}: expected the dry run to perform nothing"
        );

        // The real call behind it is answered by where the account stands.
        let (status, body) = update_scope(&router, region, "true").await;
        let expected_status = if served { 200 } else { 400 };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected the widening behind the dry run to be answered \
             {expected_status}, got {status} with body {body}"
        );
        if !served {
            assert_eq!(
                (error_code(&body), error_message(&body)),
                (
                    TRUSTED_ACCESS_DISABLED.to_string(),
                    TRUSTED_ACCESS_DISABLED_MESSAGE.to_string()
                ),
                "case {case:?}: expected the no-standing refusal, got {body}"
            );
        }
        assert_eq!(
            reported_scope(&router, &case, region).await,
            if served { "true" } else { "false" },
            "case {case:?}: expected the stored organizationsAccess to follow the standing"
        );
    }
}

/// The standing is READ at the moment of the call rather than cached: one account walks the
/// standings over the wire, and each widening is answered by where it stands right then.
#[tokio::test]
async fn the_standing_is_read_at_the_moment_of_the_call() {
    let region = "us-east-1";
    let case = "one account walking the standings";
    let (router, engine) = emulator();
    enable_capacity_manager(&router, case, region).await;

    // As mounted: a MEMBER of an organization another account manages, which has no standing over
    // the accounts it would aggregate.
    let (status, body) = update_scope(&router, region, "true").await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a member account's widening to be refused, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        TRUSTED_ACCESS_DISABLED,
        "case {case:?}: expected {TRUSTED_ACCESS_DISABLED}, got {body}"
    );

    // It leaves that organization and creates one of its own, which it then MANAGES.
    organizations_store(&engine).lock().clear_membership();
    organizations_call(&router, case, "CreateOrganization", &::serde_json::json!({})).await;
    let (status, body) = update_scope(&router, region, "true").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the management account's widening to be served, got {status} \
         with body {body}"
    );
    assert_eq!(
        reported_scope(&router, case, region).await,
        "true",
        "case {case:?}: expected the stored organizationsAccess true"
    );

    // And once that organization is gone, the standing is gone with it: the next widening — after
    // a narrowing that has something to turn off — is refused again.
    let (status, body) = update_scope(&router, region, "false").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the narrowing to be served, got {status} with body {body}"
    );
    organizations_call(&router, case, "DeleteOrganization", &::serde_json::json!({})).await;
    let (status, body) = update_scope(&router, region, "true").await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the widening to be refused once the organization is gone, \
         got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        TRUSTED_ACCESS_DISABLED,
        "case {case:?}: expected {TRUSTED_ACCESS_DISABLED}, got {body}"
    );
    assert_eq!(
        reported_scope(&router, case, region).await,
        "false",
        "case {case:?}: expected the refused widening to store nothing"
    );
}

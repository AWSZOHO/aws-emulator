// SPDX-License-Identifier: CC0-1.0

//! What `CreateNetworkInterfacePermission` answers, end to end over the wire the service
//! actually speaks: `ec2Query`, an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=CreateNetworkInterfacePermission`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol"). ec2Query is selected by the `ec2` signing name in the
//! request's SigV4 credential scope, so every call here carries one.
//!
//! The rules under test:
//!
//! 1. the grantee of a cross-account grant over a network interface is not any account id: it
//!    is an account Amazon Web Services has ENABLED to receive one — "grants an Amazon Web
//!    Services-authorized account permission to attach the specified network interface to an
//!    instance in their account" (`CreateNetworkInterfacePermission`) — a standing no account
//!    of this emulator holds and no operation of this API grants, so a grant to an account is
//!    refused `OperationNotPermitted`, naming that account;
//! 2. the refusal RECORDS NOTHING: the grants the account holds are exactly the ones it held
//!    before the call, so `DescribeNetworkInterfacePermissions` reports no grant a create
//!    made — and a `DryRun` request reads the same refusal, because the dry run asks whether
//!    the request would have succeeded and this one would not;
//! 3. what is wrong with the REQUEST is answered first: a request that does not name exactly
//!    one readable grantee is refused for that (`MissingParameter`,
//!    `InvalidParameterCombination`, `UnsupportedOperation`, `InvalidParameterValue`), and so
//!    is an interface the account cannot name — something that is not an interface id
//!    (`InvalidNetworkInterfaceId.Malformed`), a well-formed id the account holds no interface
//!    for (`InvalidNetworkInterfaceID.NotFound`), and an interface another Amazon Web Services
//!    service manages, which is not the account's to share.
//!
//! Each table row is a distinct input along what the rules generalise over — which published
//! permission type, which interface, which grantee account and in which form, which interface
//! id, and whether the request is a dry run — so no row is the specification. The interfaces
//! are created through the API, the grants the store holds are SEEDED through its writer seam
//! ([`Ec2State::insert_network_interface_permission`]) the way the describe's own suite seeds
//! them, and what is asserted is the store both operations share.

use ec2::ops::types::INTERFACE_PERMISSION_TYPE_VALUES;
use ec2::state::{
    AWS_ACCOUNT_ID_DIGITS, ComAmazonawsEc2Amazonec2State as Ec2State,
    INVALID_NETWORK_INTERFACE_ID_MALFORMED, INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
    INVALID_PARAMETER_COMBINATION, INVALID_PARAMETER_VALUE, MISSING_PARAMETER,
    NetworkInterfacePermissionSpec, UNSUPPORTED_OPERATION,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message, filters};
use super::wire::{Param, param};

/// The Region every call here is signed for: the account's default VPC and its default
/// subnets are seeded for the emulator's default Region, and the interfaces these grants are
/// over are created in one of them.
const REGION: &str = "us-east-1";

/// EC2's code for an action the resource or the caller's standing forbids.
const OPERATION_NOT_PERMITTED: &str = "OperationNotPermitted";

/// One row of a table that expects a refusal: `(case, the parameters, the error code)`.
type RefusalRow = (&'static str, Vec<Param>, &'static str);

/// The whole sentence a grant to `account` is refused with, built here from the fixed text the
/// recordings of this operation pin and the account the REQUEST named — the one variable part.
fn grantee_not_permitted_message(account: &str) -> String {
    format!("The account {account} is not permitted to receive cross account permissions.")
}

/// The one account this emulator serves, which is therefore the account a grant to "another"
/// account is distinguished from. Read from the emulator rather than written as a literal, so
/// the test asks about what the service itself serves.
fn served_account() -> &'static str {
    ::engine::emulator_account_id()
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `CreateNetworkInterfacePermission` call carrying `params`.
async fn grant(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "CreateNetworkInterfacePermission", params).await
}

/// One `DescribeNetworkInterfacePermissions` call carrying `params`.
async fn describe(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "DescribeNetworkInterfacePermissions", params).await
}

/// The permission ids the describe reports for the whole account, in id order.
async fn described_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = describe(router, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the describe, got {status} with body {body}"
    );
    let mut ids = elements(&body, "networkInterfacePermissionId");
    ids.sort();
    ids
}

/// The first default subnet of the account's default VPC — a subnet the store really holds,
/// so an interface created into it is one the service itself minted.
fn default_subnet(engine: &engine::InMemoryEngine) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    let vpc_id = store
        .default_vpc_id(REGION)
        .expect("a fresh account has its default VPC");
    store
        .subnets
        .iter()
        .find(|(_, subnet)| subnet.vpc_id.as_deref() == Some(vpc_id.as_str()))
        .map(|(subnet_id, _)| subnet_id.clone())
        .expect("the default VPC comes with its default subnets")
}

/// Create one network interface through the API and answer the id it was given.
async fn create_interface(
    router: &MultiServiceRouter,
    subnet_id: &str,
    description: &str,
) -> String {
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkInterface",
        &[
            param("SubnetId", subnet_id),
            param("Description", description),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateNetworkInterface must succeed, got {status} with body {body}"
    );
    element(&body, "networkInterfaceId").unwrap_or_default()
}

/// Seed one grant through the store's writer seam — the grants the account HOLDS, which every
/// refusal below is asserted against — and answer the id it was given.
fn seed_permission(
    engine: &engine::InMemoryEngine,
    network_interface_id: &str,
    aws_account_id: &str,
    permission: &str,
) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_network_interface_permission(NetworkInterfacePermissionSpec {
            network_interface_id: network_interface_id.to_string(),
            aws_account_id: Some(aws_account_id.to_string()),
            aws_service: None,
            permission: permission.to_string(),
        })
        .expect("the store holds the seeded permission")
}

/// The store's permissions as a string, for the "nothing was recorded" assertions: a refused
/// call must leave every grant exactly as it found it.
fn snapshot(engine: &engine::InMemoryEngine) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    format!("{:?}", store.network_interface_permissions)
}

// ---------------------------------------------------------------------------
// Rules 1 and 2: the grantee is refused, and nothing is recorded
// ---------------------------------------------------------------------------

/// What one row of the grantee table asks for: a published permission type over one of the
/// interfaces the account created, to one grantee account, as a dry run or for real.
struct GrantCase {
    case: &'static str,
    /// Which of the seeded interfaces the grant would be over.
    interface: usize,
    /// The Amazon Web Services account id the request asks to share the interface with.
    grantee: String,
    /// One member of the `InterfacePermissionType` enum
    /// (`INTERFACE_PERMISSION_TYPE_VALUES`, the whole published catalog).
    permission: &'static str,
    /// Whether the request carries `DryRun`.
    dry_run: bool,
}

/// Every grant to an account is refused `OperationNotPermitted` naming that account, and
/// records nothing: the rows differ along which published type is granted, which interface it
/// would be over, which account it is to, and whether the request is a dry run.
#[tokio::test]
async fn a_grant_to_an_account_is_refused_and_records_nothing() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interfaces = [
        create_interface(&router, &subnet_id, "offered").await,
        create_interface(&router, &subnet_id, "also offered").await,
    ];

    // A grant the account DOES hold, seeded through the store's writer seam, so every row
    // below is asserted against a populated store rather than an empty one.
    let held = seed_permission(
        &engine,
        &interfaces[0],
        served_account(),
        INTERFACE_PERMISSION_TYPE_VALUES[0],
    );

    // An account one digit away from the one the emulator serves, so "another account" is a
    // row of the rule rather than one literal.
    let neighbouring_account = {
        let mut digits: Vec<char> = served_account().chars().collect();
        let last = digits.len() - 1;
        digits[last] = if digits[last] == '9' { '8' } else { '9' };
        digits.into_iter().collect::<String>()
    };
    // The two ends of the 12-digit account-id range, which are account ids the rule has to
    // cover as much as any other.
    let lowest_account = "0".repeat(AWS_ACCOUNT_ID_DIGITS);
    let highest_account = "9".repeat(AWS_ACCOUNT_ID_DIGITS);

    let cases = [
        GrantCase {
            case: "the first published type over the first interface, to another account",
            interface: 0,
            grantee: "111122223333".to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
            dry_run: false,
        },
        GrantCase {
            case: "the second published type over the first interface, to the served account",
            interface: 0,
            grantee: served_account().to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[1],
            dry_run: false,
        },
        GrantCase {
            case: "the second published type over the second interface, to a neighbouring \
                   account",
            interface: 1,
            grantee: neighbouring_account,
            permission: INTERFACE_PERMISSION_TYPE_VALUES[1],
            dry_run: false,
        },
        GrantCase {
            case: "the lowest account id of the published width",
            interface: 1,
            grantee: lowest_account,
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
            dry_run: false,
        },
        GrantCase {
            case: "the highest account id of the published width",
            interface: 0,
            grantee: highest_account,
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
            dry_run: false,
        },
        GrantCase {
            case: "a dry run of a grant to another account",
            interface: 0,
            grantee: "444455556666".to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
            dry_run: true,
        },
        GrantCase {
            case: "a dry run of the second published type",
            interface: 1,
            grantee: "444455556666".to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[1],
            dry_run: true,
        },
    ];

    let before = snapshot(&engine);
    for case in &cases {
        let label = case.case;
        let interface_id = interfaces[case.interface].as_str();
        let mut params = vec![
            param("NetworkInterfaceId", interface_id),
            param("AwsAccountId", &case.grantee),
            param("Permission", case.permission),
        ];
        if case.dry_run {
            params.push(param("DryRun", "true"));
        }
        let (status, body) = grant(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {label:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, OPERATION_NOT_PERMITTED,
            "case {label:?}: expected {OPERATION_NOT_PERMITTED}, got {code} with message {:?}",
            error_message(&body)
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            grantee_not_permitted_message(&case.grantee),
            "case {label:?}: the refusal must name the account the request asked to grant to, \
             got {message:?}"
        );
        assert_eq!(
            element(&body, "networkInterfacePermissionId"),
            None,
            "case {label:?}: a refused grant mints no permission id, got {body}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {label:?}: a refused grant must record nothing"
        );
    }

    assert_eq!(
        described_ids(&router, "after every refused grant").await,
        vec![held],
        "the refusals must have left the grants the account holds exactly as they were"
    );
}

// ---------------------------------------------------------------------------
// Rule 3: what is wrong with the request is answered first
// ---------------------------------------------------------------------------

/// A request that does not name exactly one readable grantee, and an interface the request
/// cannot name, are each refused with the code that says WHICH of them it was — ahead of the
/// grantee's own standing — and none of them records anything.
///
/// The rows differ along every form the two can take: an account that is not an account id
/// in three different ways, no grantee at all, two grantees, a service grantee, an interface
/// id of another shape and a well-formed id the account holds no interface for.
#[tokio::test]
async fn a_grantee_or_an_interface_the_service_cannot_accept_is_refused_and_records_nothing() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interface_id = create_interface(&router, &subnet_id, "not shareable like that").await;

    // A grant the account DOES hold, so every row below is asserted against a populated
    // store rather than an empty one.
    let held = seed_permission(
        &engine,
        &interface_id,
        served_account(),
        INTERFACE_PERMISSION_TYPE_VALUES[0],
    );

    // A well-formed interface id of the long form (17 hexadecimal digits) the account holds
    // no interface for.
    const UNHELD_INTERFACE: &str = "eni-000000000000000ff";

    let rows: Vec<RefusalRow> = vec![
        (
            "an account id too short to be one",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "12345"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an account id of the right length that is not digits",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "abcdefghijkl"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an account id one digit too long",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "0000000000000"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "no grantee at all",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            MISSING_PARAMETER,
        ),
        (
            "both grantees",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
                param("AwsService", "elasticloadbalancing.amazonaws.com"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_COMBINATION,
        ),
        (
            "a service grantee, which the model documents as not supported",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsService", "elasticloadbalancing.amazonaws.com"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            UNSUPPORTED_OPERATION,
        ),
        (
            "something that is not an interface id at all",
            vec![
                param("NetworkInterfaceId", "not-an-interface"),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_NETWORK_INTERFACE_ID_MALFORMED,
        ),
        (
            "an interface id the account holds no interface for",
            vec![
                param("NetworkInterfaceId", UNHELD_INTERFACE),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
        ),
        (
            "an interface id the account holds none of, in a dry run",
            vec![
                param("NetworkInterfaceId", UNHELD_INTERFACE),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[1]),
                param("DryRun", "true"),
            ],
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
        ),
    ];

    let before = snapshot(&engine);
    for (case, params, expected_code) in rows {
        let (status, body) = grant(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {case:?}: expected {expected_code}, got {code} with message {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {case:?}: a refusal has to say what was refused, got {body}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {case:?}: a refused grant must record nothing"
        );
    }
    assert_eq!(
        described_ids(&router, "after every refusal").await,
        vec![held],
        "the refusals must have left the grant the account holds exactly as it was"
    );
}

/// The refusal an unresolvable interface id earns NAMES that id: the sentence is the one EC2
/// words an absent interface with, over the id the REQUEST sent.
#[tokio::test]
async fn an_absent_interface_is_named_in_the_refusal_it_earns() {
    let (router, engine) = emulator();
    let _ = default_subnet(&engine);
    for requested in ["eni-000000000000000ff", "eni-0000000a"] {
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", requested),
                param("AwsAccountId", "111122223333"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {requested:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
            "case {requested:?}: expected {INVALID_NETWORK_INTERFACE_ID_NOT_FOUND}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The interface ID '{requested}' does not exist"),
            "case {requested:?}: the refusal must name the id the request sent, got {body}"
        );
    }
}

/// An interface another Amazon Web Services service created and manages for one of its own
/// resources — an interface VPC endpoint's — is not the account's to share, so the refusal a
/// grant over it earns is about THE INTERFACE, while a grant over an interface the account
/// created itself, in the same store, is refused for its GRANTEE: two refusals under one code,
/// each naming what it was about.
#[tokio::test]
async fn a_grant_over_an_interface_another_service_manages_is_refused_for_the_interface() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let own_interface = create_interface(&router, &subnet_id, "the account's own").await;

    // The endpoint whose interfaces the service manages, created through the API.
    let (status, body) = super::ec2_query::call(
        &router,
        REGION,
        "CreateVpcEndpoint",
        &[
            param("VpcEndpointType", "Interface"),
            param("ServiceName", &format!("com.amazonaws.{REGION}.sts")),
            param("VpcId", &vpc_of(&engine, &subnet_id)),
            param("SubnetId.1", &subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateVpcEndpoint must succeed, got {status} with body {body}"
    );

    // The managed interface is found the way a client finds one: the describe's own
    // `requester-managed` filter.
    let (status, body) = super::ec2_query::call(
        &router,
        REGION,
        "DescribeNetworkInterfaces",
        &filters(&[("requester-managed", &["true"])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeNetworkInterfaces must report the managed interfaces, got {status}: {body}"
    );
    let managed = elements(&body, "networkInterfaceId");
    let managed_interface = managed
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("an interface endpoint is served by a managed interface: {body}"));

    let before = snapshot(&engine);
    for permission in INTERFACE_PERMISSION_TYPE_VALUES {
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", &managed_interface),
                param("AwsAccountId", served_account()),
                param("Permission", permission),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {permission:?}: expected HTTP 400 for a managed interface, got {status} \
             with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, OPERATION_NOT_PERMITTED,
            "case {permission:?}: expected {OPERATION_NOT_PERMITTED}, got {code} with message \
             {:?}",
            error_message(&body)
        );
        let message = error_message(&body);
        assert!(
            message.contains(&managed_interface),
            "case {permission:?}: the refusal must be about the interface it names, got \
             {message:?}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {permission:?}: a refused grant must record nothing"
        );
    }

    // The interface the account created itself, in the same store, is refused about the
    // GRANTEE instead — so the refusal above is about the interface rather than about every
    // grant alike.
    let (status, body) = grant(
        &router,
        &[
            param("NetworkInterfaceId", &own_interface),
            param("AwsAccountId", served_account()),
            param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "a grant over the account's own interface is refused for its grantee, got {status}: \
         {body}"
    );
    assert_eq!(
        error_message(&body),
        grantee_not_permitted_message(served_account()),
        "the account's own interface must be refused about the grantee, got {body}"
    );
    assert!(
        described_ids(&router, "the grants the account holds")
            .await
            .is_empty(),
        "no create of this suite recorded a grant"
    );
}

/// The VPC the subnet `subnet_id` sits in, read from the store the service itself holds.
fn vpc_of(engine: &engine::InMemoryEngine, subnet_id: &str) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    store
        .subnets
        .get(subnet_id)
        .and_then(|subnet| subnet.vpc_id.clone())
        .expect("a seeded default subnet sits in the default VPC")
}

/// The account id length the service reads an `AwsAccountId` by
/// (`AWS_ACCOUNT_ID_DIGITS`), asserted here so the table's "too short", "too long" and
/// range-end rows are rows of the published rule rather than of a number written twice.
#[test]
fn the_account_id_length_the_rows_are_built_from_is_the_services_own() {
    assert_eq!(
        AWS_ACCOUNT_ID_DIGITS,
        served_account().len(),
        "the served account is an account id of the length the service reads one by"
    );
}

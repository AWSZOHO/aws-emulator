// SPDX-License-Identifier: CC0-1.0

//! What `CreateUserProfile` settles about the PRINCIPAL it is given before it stores a
//! profile for it.
//!
//! RULE: a user profile grants its principal access to the domain, so the principal is
//! validated against this account's own IAM first: a value naming a ROLE of this account that
//! IAM answers it does not hold is refused HTTP 403 `AccessDeniedException` (smithy_query
//! operation="CreateUserProfile" declares `AccessDeniedException`), with DataZone's own
//! sentence carrying IAM's sentence about that role in single quotes, and no profile is left
//! behind — a read of that principal's profile is refused `ResourceNotFoundException`. Only
//! what IAM ANSWERED is refused: a principal that is no role of this account (an IAM user,
//! another account's role, an identity-centre user) is nothing this emulator's IAM can be
//! asked about, so it is admitted, which is why every other suite in this crate, mounting
//! DataZone alone, creates profiles for roles no IAM record backs.
//!
//! The rows differ along what the rule generalises over: whether this account's IAM holds the
//! role, how the request names the principal (an ARN, a bare name with each `userType` that
//! means a role, a bare name that means a user), the PATH the ARN carries, which account it
//! names, and which identity system the principal belongs to.

use crate::domain_execution_role::{datazone_trust, seed_role};
use crate::domain_project_lifecycle::urlencode;
use crate::harness::Emulator;
use serde_json::{json, Value};

/// The role this account holds in every case below.
const HELD_ROLE: &str = "DataZoneReader";

/// The role a domain is RUN AS, which this account has to hold for a domain to be created at
/// all once IAM is mounted beside DataZone ([`crate::harness::domain_execution_role`]).
const DOMAIN_EXECUTION_ROLE: &str = "AmazonDataZoneDomainExecution";

/// Roles this account does NOT hold, which is what makes a create naming one a refusal.
const ABSENT_ROLE: &str = "DataZoneGhost";
const OTHER_ABSENT_ROLE: &str = "DataZone-Analyst_2+team.name";

/// The whole `message` a create naming a role IAM does not hold is refused with: DataZone's
/// fixed sentence carrying IAM's own sentence about that role, whose only variable part is
/// the role name the request named.
fn failed_to_validate(role_name: &str) -> String {
    format!(
        "Failed to validate IAM role with error: 'The role with name {role_name} cannot be \
         found.'"
    )
}

/// The `ResourceNotFoundException` message a read of a profile this domain does not hold is
/// refused with.
const PROFILE_NOT_FOUND: &str = "User profile not found";

fn profiles_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/user-profiles")
}

fn profile_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/user-profiles/{}",
        urlencode(identifier)
    )
}

/// One create this suite puts through: how it names its principal, and whether the create
/// must be admitted.
struct Row {
    case: &'static str,
    user_type: Option<&'static str>,
    user_identifier: String,
    /// The role name a refusal must name, or `None` for a row that must be admitted.
    refused_role: Option<String>,
}

fn rows(account: &str) -> Vec<Row> {
    vec![
        Row {
            case: "this account's ARN of a role IAM holds",
            user_type: Some("IAM_ROLE"),
            user_identifier: format!("arn:aws:iam::{account}:role/{HELD_ROLE}"),
            refused_role: None,
        },
        Row {
            case: "the same role under a service-role path, which IAM holds by name",
            user_type: Some("IAM_ROLE"),
            user_identifier: format!("arn:aws:iam::{account}:role/service-role/{HELD_ROLE}"),
            refused_role: None,
        },
        Row {
            case: "this account's ARN of a role IAM does not hold",
            user_type: Some("IAM_ROLE"),
            user_identifier: format!("arn:aws:iam::{account}:role/{ABSENT_ROLE}"),
            refused_role: Some(ABSENT_ROLE.to_string()),
        },
        Row {
            case: "an absent role whose name carries the characters a role name admits",
            user_type: Some("IAM_ROLE"),
            user_identifier: format!("arn:aws:iam::{account}:role/{OTHER_ABSENT_ROLE}"),
            refused_role: Some(OTHER_ABSENT_ROLE.to_string()),
        },
        Row {
            case: "an absent role named under a path, which IAM is asked about by name",
            user_type: Some("IAM_ROLE"),
            user_identifier: format!("arn:aws:iam::{account}:role/service-role/{ABSENT_ROLE}"),
            refused_role: Some(ABSENT_ROLE.to_string()),
        },
        Row {
            case: "a bare role NAME this account does not hold",
            user_type: Some("IAM_ROLE"),
            user_identifier: ABSENT_ROLE.to_string(),
            refused_role: Some(ABSENT_ROLE.to_string()),
        },
        Row {
            case: "a bare role name with the role-session type",
            user_type: Some("IAM_ROLE_SESSION"),
            user_identifier: ABSENT_ROLE.to_string(),
            refused_role: Some(ABSENT_ROLE.to_string()),
        },
        Row {
            case: "a bare role NAME this account does hold",
            user_type: Some("IAM_ROLE"),
            user_identifier: HELD_ROLE.to_string(),
            refused_role: None,
        },
        Row {
            case: "an IAM USER, which is no role for IAM to answer about",
            user_type: Some("IAM_USER"),
            user_identifier: format!("arn:aws:iam::{account}:user/ada"),
            refused_role: None,
        },
        Row {
            case: "a bare principal name with no type, which names a user",
            user_type: None,
            user_identifier: "untyped_principal".to_string(),
            refused_role: None,
        },
        Row {
            case: "another account's role ARN, which this IAM cannot be asked about",
            user_type: Some("IAM_ROLE"),
            user_identifier: "arn:aws:iam::123456789012:role/their-role".to_string(),
            refused_role: None,
        },
        Row {
            case: "an identity-centre user, which is no IAM principal at all",
            user_type: Some("SSO_USER"),
            user_identifier: "jane.doe@example.com".to_string(),
            refused_role: None,
        },
    ]
}

/// How many profiles this domain holds for `identifier`, as its own read reports: 1 when the
/// create stored one, 0 when it stored none.
async fn profiles_for(dz: &Emulator, domain: &str, identifier: &str) -> usize {
    let read = dz
        .call("GET", &profile_path(domain, identifier), None)
        .await;
    if read.status == 200 {
        return 1;
    }
    assert_eq!(
        (read.status, read.error_code.as_str(), read.s("message")),
        (404, "ResourceNotFoundException", PROFILE_NOT_FOUND.to_string()),
        "a profile this domain does not hold must be refused as a miss, got {} {:?}",
        read.status,
        read.body
    );
    0
}

#[tokio::test]
async fn a_profile_is_created_only_for_principals_iam_can_be_asked_about() {
    let (dz, engine) = Emulator::with_iam();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    seed_role(&engine, HELD_ROLE, None);
    let domain = dz.available_domain("user profile principals").await;
    let account = ::engine::emulator_account_id();

    for row in rows(account) {
        let body = match row.user_type {
            Some(user_type) => json!({
                "userIdentifier": row.user_identifier,
                "userType": user_type,
            }),
            None => json!({ "userIdentifier": row.user_identifier }),
        };
        let answer = dz
            .call("POST", &profiles_path(&domain), Some(body))
            .await;

        let Some(role) = row.refused_role else {
            assert_eq!(
                answer.status, 201,
                "case {:?}: expected the create to be admitted, got {} {:?}",
                row.case, answer.status, answer.body
            );
            // Round trip: the profile the create admitted is readable by the identifier the
            // request named.
            assert_eq!(
                profiles_for(&dz, &domain, &row.user_identifier).await,
                1,
                "case {:?}: an admitted create must store the profile",
                row.case
            );
            continue;
        };

        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {:?}: expected the create to be denied, got {} {:?}",
            row.case,
            answer.status,
            answer.body
        );
        let expected = failed_to_validate(&role);
        assert_eq!(
            answer.s("message"),
            expected,
            "case {:?}: expected the message {expected:?}, got {:?}",
            row.case,
            answer.body
        );
        assert!(
            answer.body.get("id").is_none(),
            "case {:?}: a denied create must mint no profile, got {:?}",
            row.case,
            answer.body
        );
        // And nothing is left behind: the principal has no profile to read.
        assert_eq!(
            profiles_for(&dz, &domain, &row.user_identifier).await,
            0,
            "case {:?}: a denied create must store no profile",
            row.case
        );
    }
}

/// The principal is resolved BEFORE the profile the identity may already have, so a create
/// for a role that has since been deleted reports the role rather than replaying the profile
/// — and a create for a role IAM still holds is the idempotent replay it always was.
#[tokio::test]
async fn the_principal_is_judged_before_the_profile_the_identity_already_has() {
    let (dz, engine) = Emulator::with_iam();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let held = seed_role(&engine, HELD_ROLE, None);
    let domain = dz.available_domain("user profile principal order").await;

    let created = dz
        .call(
            "POST",
            &profiles_path(&domain),
            Some(json!({ "userIdentifier": held, "userType": "IAM_ROLE" })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "the first create must be admitted, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");

    // The SAME create again answers the profile the first one stored.
    let replayed = dz
        .call(
            "POST",
            &profiles_path(&domain),
            Some(json!({ "userIdentifier": held, "userType": "IAM_ROLE" })),
        )
        .await;
    assert_eq!(
        (replayed.status, replayed.s("id")),
        (201, id),
        "a repeat of the create must answer the profile the first one stored, got {} {:?}",
        replayed.status,
        replayed.body
    );

    // Once IAM no longer holds the role, the same create reports the role: the principal is
    // settled before the profile it already has.
    {
        let state = engine.state::<service_com_amazonaws_iam_awsidentitymanagementv20100508::state::ComAmazonawsIamAwsidentitymanagementv20100508State>();
        let mut store = state.lock();
        store.roles.clear();
    }
    let after = dz
        .call(
            "POST",
            &profiles_path(&domain),
            Some(json!({ "userIdentifier": held, "userType": "IAM_ROLE" })),
        )
        .await;
    let expected = failed_to_validate(HELD_ROLE);
    assert_eq!(
        (after.status, after.error_code.as_str(), after.s("message")),
        (403, "AccessDeniedException", expected.clone()),
        "a create for a role IAM no longer holds must report the role, got {} {:?}",
        after.status,
        after.body
    );

    // The profile stored while the role was held is still there: a refused create removes
    // nothing.
    let read = dz.call("GET", &profile_path(&domain, &held), None).await;
    assert_eq!(
        read.status, 200,
        "the profile stored earlier must still be readable, got {} {:?}",
        read.status, read.body
    );
    assert!(
        matches!(read.body.get("details"), Some(Value::Object(_))),
        "the stored profile must still report its principal, got {:?}",
        read.body
    );
}

// SPDX-License-Identifier: CC0-1.0

//! WHICH resources an initialization counts as established, when the account already holds a
//! role under the path IAM files this service's SERVICE-LINKED role under.
//!
//! THE RULE UNDER TEST: an initialization has established what an initialized account holds
//! only once the service that OWNS those resources reports the very resources the
//! initialization would establish — and a role is that resource only when the party that has
//! to act under it can ASSUME it. For this service's service-linked role that party is THIS
//! SERVICE's own principal, the trust IAM writes into a role it links to a service, exactly as
//! it is the EC2 instance for the role a server instance profile holds. So an account holding
//! a role under that path whose trust goes to another principal, which denies this one, or
//! which grants it some action other than the assume has not got that resource
//! yet: the attempt cannot create the role (IAM already holds that name), records nothing, and
//! is answered with the modelled `ValidationException` whose sentence names the kind of
//! resource that could not be created. An account holding the role IAM would have composed is
//! holding it, so the same attempt answers the modelled empty 204.
//!
//! The rows differ along the FORM of the trust document the held role carries, which is what
//! the rule generalises over — not the request, which carries no members at all, but the state
//! the attempt reads. The path such a role is filed under is the one IAM RESERVES for its own
//! mint, so each precondition is seeded into IAM's own store: a role filed there carrying
//! anything but the document IAM composes is a state no sequence of client calls reaches.
//!
//! The sibling suite `initialization_establishes_each_profiles_own_role.rs` pins the same rule
//! for the roles a server INSTANCE PROFILE holds; `account_initialization.rs` pins what an
//! initialization establishes and how an attempt IAM refuses is worded. This one drives that
//! same shared harness.

use crate::account_initialization::{assert_refusal, assert_uninitialized, Emulator};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_mgn_applicationmigrationservice::state::SERVICE_PRINCIPAL;

/// The status the model states for this operation's success
/// (`smithy_query(query="operation",operation="InitializeService")`: `http` code 204).
const NO_CONTENT_STATUS: u16 = 204;

/// The sentence the refusal carries when the service-linked role alone could not be created:
/// the fixed text whose variable part names which kind of resource failed.
const FAILED_TO_CREATE_SLR: &str = "Failed to create SLR";

/// The role the account holds under that path, carrying `document`: the name IAM publishes for
/// this service's principal — so the attempt's own create finds the name taken — under the path
/// IAM files such a role under.
///
/// Written straight into IAM's store rather than through `CreateRole`, because that path is the
/// one IAM RESERVES for a service-linked role: `CreateRole` refuses it, and the service's own
/// mint composes the trust document itself, so a role filed there carrying any other document is
/// a state only the store can be put in ([`Emulator::seed_role_at`]).
async fn hold_service_linked_role(emulator: &Emulator, document: &str) {
    let path = iam::service_linked_role_path(SERVICE_PRINCIPAL);
    let name = iam::published_service_linked_role_name(SERVICE_PRINCIPAL)
        .expect("IAM publishes a service-linked role name for this service principal");
    emulator.seed_role_at(&path, name, document);
    let (status, body) = emulator.iam("GetRole", &[("RoleName", name)]).await;
    assert_eq!(
        status, 200,
        "seeding the role {name:?} under {path:?}: IAM must hold it, got {status} with {body}"
    );
}

/// RULE: only a role under that path which THIS SERVICE can assume is a resource the
/// initialization has established; a role the account filed there under another trust is not,
/// and the attempt that cannot create the role it needs is the modelled refusal naming that
/// kind of resource, having recorded nothing.
#[tokio::test]
async fn an_initialization_establishes_only_a_service_linked_role_this_service_can_assume() {
    // The document IAM itself composes for such a role, in the rendering the account holds it
    // in — the row where the account is already holding the resource.
    let composed = iam::service_linked_role_trust_policy(SERVICE_PRINCIPAL);
    // The documents a client could have filed there instead, each a policy that withholds the
    // trust this service needs.
    let elsewhere = composed.replace(SERVICE_PRINCIPAL, "lambda.amazonaws.com");
    let denied = composed.replace("\"Allow\"", "\"Deny\"");
    let another_action = composed.replace("sts:AssumeRole", "sts:TagSession");

    // (case, the document the held role carries, the sentence the refusal carries — `None`
    // for the row the initialization completes)
    let rows: [(&str, &str, Option<&str>); 4] = [
        (
            "the role carries the document IAM composes for it",
            &composed,
            None,
        ),
        (
            "the role's trust goes to another service principal",
            &elsewhere,
            Some(FAILED_TO_CREATE_SLR),
        ),
        (
            "the role explicitly denies this service",
            &denied,
            Some(FAILED_TO_CREATE_SLR),
        ),
        (
            "the role grants this service an action other than the assume",
            &another_action,
            Some(FAILED_TO_CREATE_SLR),
        ),
    ];

    for (case, document, refusal) in rows {
        let emulator = Emulator::new();
        // A FIRST initialization of an account nothing has recorded; the seam states that
        // precondition.
        emulator.withdraw_initialization();
        hold_service_linked_role(&emulator, document).await;

        let answer = emulator.initialize().await;
        let reported = emulator.service_linked_roles().await;
        // Whatever the attempt concluded, it took nothing over: the account still holds the
        // one role it filed under that path.
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected IAM to report the one role the account filed under that \
             path, got {reported:?}"
        );

        let Some(expected_message) = refusal else {
            assert_eq!(
                answer.status,
                NO_CONTENT_STATUS,
                "case {case:?}: expected {NO_CONTENT_STATUS}, got {} with {:?}",
                answer.status,
                answer.text()
            );
            continue;
        };

        assert_refusal(case, &answer, expected_message);
        assert_uninitialized(case, &emulator).await;
    }
}

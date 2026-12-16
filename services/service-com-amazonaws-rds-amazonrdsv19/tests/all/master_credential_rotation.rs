// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a master-credential rotation on a DB instance: where the requested
//! password lives between the request and the moment it lands, what the instance reports
//! while it is there, and which credential the engine endpoint admits once it has landed.
//!
//! Every control-plane call goes over the wire through `db_instances::emulator`, as a real
//! awsQuery form POST, and every session is opened on the endpoint the instance publishes,
//! with the PostgreSQL client the sibling engine suites speak the wire through.
//!
//! The rule under test: `MasterUserPassword` — "Changing this parameter doesn't result in an
//! outage and the change is asynchronously applied as soon as possible. Between the time of
//! the request and the completion of the request, the MasterUserPassword element exists in
//! the PendingModifiedValues element of the operation response." So the requested credential
//! is parked on the STORED instance, masked ("Amazon RDS API operations never return the
//! password"), where every later `DescribeDBInstances` reads it and not only the answer to
//! the modification; the instance it is parked on keeps the status it was running under; and
//! once the change has been applied nothing is pending, the instance reads `available`
//! again, and the endpoint admits the NEW credential and refuses the one it replaced. A
//! value outside the engine's published password policy is refused and changes none of that.
//!
//! The table spans what the rule generalises over: the lengths a password may have on this
//! engine — the published floor, a middling length and the published ceiling — staged for the
//! window and then applied, beside the single request that carries the credential and asks
//! for it at once, which is the other way a client rotates one. The engine's password POLICY
//! itself is the subject of
//! [`crate::instance_configuration_guards::a_master_user_password_outside_the_engines_policy_is_refused_on_every_path`],
//! which drives every bound and forbidden character of every engine through this same
//! operation; what is asserted here is the half that belongs to this rule instead — that a
//! refused rotation stages nothing and rotates nothing.
//!
//! Nothing here waits a span of wall-clock for a change this service's clock owes: each wait
//! polls a REPORTING call until the condition the case needs holds
//! (`pending_modified_values::poll_instance`), and the maintenance window a staged change is
//! left for is days away, so a row that must stay pending cannot be applied by the calendar
//! while the test runs.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    master_user_password_len, MASKED_PENDING_MASTER_USER_PASSWORD,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{
    available_instance, postgres_login, Transport, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, text, the_instance,
};
use crate::pending_modified_values::{describe, pending, poll_instance, window_days_ahead};

/// The engine every instance below runs: the one whose published password range the rows
/// span and whose wire the sessions here speak.
const ENGINE: &str = "postgres";

/// The published length of a `MasterUserPassword` on that engine: "RDS for PostgreSQL - Must
/// contain from 8 to 128 characters"
/// (`smithy_query(query="doc",shape="ModifyDBInstanceMessage",member="MasterUserPassword")`).
/// [`the_fixtures_are_well_formed`] holds the service's own bound for this engine to these.
const SHORTEST: usize = 8;
const LONGEST: usize = 128;

/// The characters every password below is built from: letters, a digit and punctuation the
/// member admits ("Can include any printable ASCII character except \"/\", \"\"\", or
/// \"@\"").
const ALPHABET: &str = "pw1-Secret!";

/// The SQLSTATE PostgreSQL refuses a login with when the credential is not the one in force.
const PASSWORD_AUTHENTICATION_FAILED: &str = "28P01";

/// The status a DB instance reports while it is serving.
const AVAILABLE: &str = "available";

/// A password of `length` characters, built from [`ALPHABET`].
fn password_of(length: usize) -> String {
    ALPHABET.chars().cycle().take(length).collect()
}

/// The rotations the rule is driven through: one row per length a password may have on this
/// engine, which is what the rule generalises over — each is staged, read back and applied
/// in turn, so every row rotates the credential the row before it installed.
const ROTATIONS: &[(&str, usize)] = &[
    ("the shortest password the engine takes", SHORTEST),
    ("a password of a middling length", 20),
    ("the longest password the engine takes", LONGEST),
];

/// The length a refused rotation asks for: one character under the published floor.
const TOO_SHORT: usize = SHORTEST - 1;

/// The sentence this Query API refuses such a password with, which names the member and the
/// constraint the value broke. Built with the floor itself, so the sentence cannot drift
/// from the bound the rows are written against.
fn too_short_refusal() -> String {
    format!(
        "The parameter MasterUserPassword is not a valid password because it is shorter than \
         {SHORTEST} characters."
    )
}

/// Create the instance these tests rotate the credential of: its maintenance window is days
/// away, so a change staged for that window stays staged while the test runs.
async fn an_instance(router: &MultiServiceRouter, identifier: &str) -> (String, u16) {
    available_instance(
        router,
        identifier,
        ENGINE,
        &[("PreferredMaintenanceWindow", window_days_ahead())],
    )
    .await
}

/// Whether `password` opens a session on the instance's own engine endpoint, and what went
/// wrong where it does not: a login the server refused, named by its code, or a session that
/// opened and could not run a statement — two different failures, each said as itself.
async fn logs_in(address: &str, port: u16, password: &str) -> Result<(), String> {
    match postgres_login(
        address,
        port,
        Transport::Tls,
        MASTER_USER,
        password,
        Some(DATABASE),
    )
    .await
    {
        Ok(mut session) => match session.query("SELECT 1").await {
            Ok(_) => Ok(()),
            Err(refusal) => Err(format!(
                "the session opened and the statement was refused: {refusal:?}"
            )),
        },
        Err(refusal) => Err(format!(
            "the login was refused {}: {}",
            refusal.code, refusal.message
        )),
    }
}

/// The refusal code a login answered with, for a login that must be refused.
async fn login_refusal(address: &str, port: u16, password: &str) -> Option<String> {
    match postgres_login(
        address,
        port,
        Transport::Tls,
        MASTER_USER,
        password,
        Some(DATABASE),
    )
    .await
    {
        Ok(_) => None,
        Err(refusal) => Some(refusal.code),
    }
}

#[tokio::test]
async fn a_requested_master_credential_is_pending_on_the_record_until_it_lands() {
    let router = emulator();
    let identifier = "emu-credential-rotation";
    let (address, port) = an_instance(&router, identifier).await;
    // The credential the instance is running under, which each row replaces in turn.
    let mut in_force = MASTER_PASSWORD.to_string();
    for (case, length) in ROTATIONS {
        let requested = password_of(*length);
        assert_ne!(
            requested, in_force,
            "case {case:?}: a rotation must ask for a credential other than the one in force"
        );

        // The change is left for the next maintenance window, which is days away.
        let modified = expect_ok(
            case,
            call(
                &router,
                "ModifyDBInstance",
                &[
                    ("DBInstanceIdentifier", identifier.to_string()),
                    ("MasterUserPassword", requested.clone()),
                    ("ApplyImmediately", "false".to_string()),
                ],
            )
            .await,
        );
        let answered = the_instance(case, &modified);
        let staged = pending(&answered).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the credential being changed must be reported as pending, got \
                 {answered}"
            )
        });
        let reported = optional_text(&staged, "MasterUserPassword");
        assert_eq!(
            reported.as_deref(),
            Some(MASKED_PENDING_MASTER_USER_PASSWORD),
            "case {case:?}: a pending credential is reported masked, got {reported:?}"
        );
        assert!(
            !modified.contains(&requested),
            "case {case:?}: no answer may carry the password itself, got {modified}"
        );

        // And an INDEPENDENT read says the same, because the pending change is on the stored
        // instance rather than in the one answer. The instance is applying nothing yet, so it
        // is still serving under the credential it had.
        let read_back = describe(&router, case, identifier).await;
        let staged = pending(&read_back).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a later DescribeDBInstances must report the pending credential, \
                 got {read_back}"
            )
        });
        let reported = optional_text(&staged, "MasterUserPassword");
        assert_eq!(
            reported.as_deref(),
            Some(MASKED_PENDING_MASTER_USER_PASSWORD),
            "case {case:?}: an independent read reports the pending credential masked, got \
             {reported:?}"
        );
        assert!(
            !read_back.contains(&requested),
            "case {case:?}: no read may carry the password itself, got {read_back}"
        );
        let status = optional_text(&read_back, "DBInstanceStatus");
        assert_eq!(
            status.as_deref(),
            Some(AVAILABLE),
            "case {case:?}: a credential change takes the instance out of service for \
             nothing, got {status:?}"
        );
        let admitted = logs_in(&address, port, &in_force).await;
        assert!(
            admitted.is_ok(),
            "case {case:?}: the credential in force must still open a session while the new \
             one is only staged, got {admitted:?}"
        );
        let refusal = login_refusal(&address, port, &requested).await;
        assert_eq!(
            refusal.as_deref(),
            Some(PASSWORD_AUTHENTICATION_FAILED),
            "case {case:?}: a credential that has not been applied must open no session, got \
             {refusal:?}"
        );

        // "The modifications in this request and any pending modifications are asynchronously
        // applied as soon as possible": the staged credential is what this request applies.
        expect_ok(
            case,
            call(
                &router,
                "ModifyDBInstance",
                &[
                    ("DBInstanceIdentifier", identifier.to_string()),
                    ("ApplyImmediately", "true".to_string()),
                ],
            )
            .await,
        );
        // The staged credential is applied asynchronously, so what is waited for is the
        // CONDITION: the instance reporting nothing pending any more. The status is then
        // asserted on THAT SAME read, because the rule is that no read can show the change
        // applied while the instance still reports itself busy — polling for both together
        // would pass an instance that cleared the pending set first and came back later.
        let settled = poll_instance(
            &router,
            case,
            "the staged credential applied",
            identifier,
            |instance| pending(instance).is_none(),
        )
        .await;
        let status = optional_text(&settled, "DBInstanceStatus");
        assert_eq!(
            status.as_deref(),
            Some(AVAILABLE),
            "case {case:?}: the read that first reports the credential applied must report the \
             instance serving again, got {status:?}"
        );
        assert!(
            !settled.contains(&requested),
            "case {case:?}: an applied credential is reported nowhere, got {settled}"
        );

        // From here the new credential is the one that opens a session, and the one it
        // replaced stops working — which is what changing it means.
        let admitted = logs_in(&address, port, &requested).await;
        assert!(
            admitted.is_ok(),
            "case {case:?}: the applied credential must open a session, got {admitted:?}"
        );
        let refusal = login_refusal(&address, port, &in_force).await;
        assert_eq!(
            refusal.as_deref(),
            Some(PASSWORD_AUTHENTICATION_FAILED),
            "case {case:?}: the credential that was replaced must open no session, got \
             {refusal:?}"
        );
        in_force = requested;
    }
}

#[tokio::test]
async fn a_credential_changed_in_one_request_settles_without_parking_the_instance() {
    let case = "the credential and ApplyImmediately=true in one request";
    let router = emulator();
    let identifier = "emu-credential-at-once";
    let (address, port) = an_instance(&router, identifier).await;
    let requested = password_of(SHORTEST + 4);
    assert_ne!(
        requested, MASTER_PASSWORD,
        "case {case:?}: the request must ask for a credential other than the one in force"
    );
    // One request, carrying the credential AND asking for it as soon as possible: the shape a
    // client rotating a password sends.
    let modified = expect_ok(
        case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("MasterUserPassword", requested.clone()),
                ("ApplyImmediately", "true".to_string()),
            ],
        )
        .await,
    );
    let answered = the_instance(case, &modified);
    // "Between the time of the request and the completion of the request, the
    // MasterUserPassword element exists in the PendingModifiedValues element."
    let staged = pending(&answered).unwrap_or_else(|| {
        panic!("case {case:?}: the credential being changed must be reported as pending, got {answered}")
    });
    let reported = optional_text(&staged, "MasterUserPassword");
    assert_eq!(
        reported.as_deref(),
        Some(MASKED_PENDING_MASTER_USER_PASSWORD),
        "case {case:?}: a pending credential is reported masked, got {reported:?}"
    );
    assert!(
        !modified.contains(&requested),
        "case {case:?}: no answer may carry the password itself, got {modified}"
    );

    // The change is applied on its own, and the instance is serving again on the very read
    // that first reports it applied: a credential rotation leaves it parked nowhere.
    let settled = poll_instance(
        &router,
        case,
        "the credential applied",
        identifier,
        |instance| pending(instance).is_none(),
    )
    .await;
    let status = optional_text(&settled, "DBInstanceStatus");
    assert_eq!(
        status.as_deref(),
        Some(AVAILABLE),
        "case {case:?}: the read that first reports the credential applied must report the \
         instance serving again, got {status:?}"
    );
    let admitted = logs_in(&address, port, &requested).await;
    assert!(
        admitted.is_ok(),
        "case {case:?}: the applied credential must open a session, got {admitted:?}"
    );
    let refusal = login_refusal(&address, port, MASTER_PASSWORD).await;
    assert_eq!(
        refusal.as_deref(),
        Some(PASSWORD_AUTHENTICATION_FAILED),
        "case {case:?}: the credential that was replaced must open no session, got {refusal:?}"
    );
}

#[tokio::test]
async fn a_refused_credential_change_rotates_nothing() {
    let case = "one character under the published floor";
    let router = emulator();
    let identifier = "emu-credential-refused";
    let (address, port) = an_instance(&router, identifier).await;
    let requested = password_of(TOO_SHORT);
    let refused = expect_error(
        case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("MasterUserPassword", requested.clone()),
                ("ApplyImmediately", "true".to_string()),
            ],
        )
        .await,
        400,
        "InvalidParameterValue",
    );
    let message = text(&refused, "Message");
    let expected = too_short_refusal();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the refusal to name the member and the constraint, got \
         {message:?}"
    );
    assert!(
        !refused.contains(&requested),
        "case {case:?}: a refusal may not echo the password, got {refused}"
    );

    // What this row is here for: a refused modification changes nothing. Nothing is staged,
    // the instance never left service, and the credential in force is still the one that
    // opens a session.
    let read_back = describe(&router, case, identifier).await;
    assert!(
        pending(&read_back).is_none(),
        "case {case:?}: a refused credential change stages nothing, got {read_back}"
    );
    let status = optional_text(&read_back, "DBInstanceStatus");
    assert_eq!(
        status.as_deref(),
        Some(AVAILABLE),
        "case {case:?}: a refused credential change leaves the instance serving, got {status:?}"
    );
    let admitted = logs_in(&address, port, MASTER_PASSWORD).await;
    assert!(
        admitted.is_ok(),
        "case {case:?}: the credential in force must still open a session, got {admitted:?}"
    );
    let refusal = login_refusal(&address, port, &requested).await;
    assert_eq!(
        refusal.as_deref(),
        Some(PASSWORD_AUTHENTICATION_FAILED),
        "case {case:?}: a refused credential must open no session, got {refusal:?}"
    );
}

/// The lengths the tables above are written with are the ones this service holds for the
/// engine under test, so a row named for a published bound really sits on that bound.
#[test]
fn the_fixtures_are_well_formed() {
    let allowed = master_user_password_len(ENGINE);
    assert_eq!(
        (*allowed.start(), *allowed.end()),
        (SHORTEST, LONGEST),
        "the published length of a master user password on {ENGINE:?} must be the one the \
         tables are written against, got {allowed:?}"
    );
    for (case, length) in ROTATIONS {
        assert!(
            allowed.contains(length),
            "case {case:?}: a rotated password of {length} characters must be inside the \
             published length {allowed:?}"
        );
        assert_eq!(
            password_of(*length).chars().count(),
            *length,
            "case {case:?}: the built password must have the length the row names"
        );
    }
    assert!(
        !allowed.contains(&TOO_SHORT),
        "a refused password of {TOO_SHORT} characters must be outside the published length \
         {allowed:?}"
    );
}

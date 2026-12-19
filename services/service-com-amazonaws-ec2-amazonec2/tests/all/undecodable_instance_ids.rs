// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the instance ids the operations that DECODE one cannot read, driven
//! over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=…`, answered with XML
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE: EC2 hands a long-form resource id out as an OBFUSCATED identifier and decodes it
//! back to the resource it names BEFORE it looks anything up, so an operation that decodes
//! answers `InvalidInstanceID.Malformed` for every value it cannot read — one outside the id
//! form EC2 issues, and one spelled in the long form whose identifier the service never
//! issued — while an id inside that form the account holds no instance for is
//! `InvalidInstanceID.NotFound`. The check is made over the WHOLE request before any id of it
//! is resolved, so an unreadable id refuses the call wherever it sits among ids that merely
//! name nothing, and the refusal names only the value at fault.
//!
//! The rows below span that class rather than one recorded request: the values differ along
//! the id's length, its alphabet, its prefix, its leading digit, the all-zero placeholder and
//! free text, and each is driven through BOTH of the operations that this service decodes ids
//! for while acting on the instances it was given — one that takes a batch of entries and one
//! that takes a batch of ids — beside the instance the store really minted, which both serve.
//! Which SENTENCE each answers, and how each reads the retired SHORT form, are facts of that
//! operation, so every row carries the answer of each.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: the one the default network is seeded for.
const REGION: &str = "us-east-1";

/// An AMI id of the right FORM that this account holds no image for: these rows are about the
/// id of the instance, which is independent of the image it runs.
const UNHELD_AMI: &str = "ami-0123456789abcdef0";

/// One instance type the emulator offers, for the launch these rows name beside a bad id.
const INSTANCE_TYPE: &str = "t3.micro";

/// The code EC2 answers for a value it cannot read as an instance id.
const MALFORMED: &str = "InvalidInstanceID.Malformed";

/// The code EC2 answers for an instance id in a published form the account holds no instance
/// for.
const NOT_FOUND: &str = "InvalidInstanceID.NotFound";

/// One ec2Query call, as its HTTP status and XML body.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Launch one instance and answer the id the mint drew for it.
async fn launch(router: &MultiServiceRouter) -> String {
    let (status, body) = api(
        router,
        "RunInstances",
        &[
            param("ImageId", UNHELD_AMI),
            param("InstanceType", INSTANCE_TYPE),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "RunInstances must succeed, got {status} with body {body}"
    );
    element(&body, "instanceId").unwrap_or_else(|| panic!("no <instanceId> in {body}"))
}

/// `(case, the value, the code `ModifyInstanceCreditSpecification` answers, the code
/// `StartInstances` answers)`.
///
/// Every row but the last two is a value neither operation can read, each for a different
/// reason; the last two are values inside a published FORM, which is where the two readings
/// part — WHICH of them an operation takes is a fact of that operation, recorded by its
/// caller. The long-form rows carry identifiers no mint of this store drew, which is what
/// makes the difference between a decoding reading and a plain lookup.
fn rows() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("free text", "not-an-instance", MALFORMED, MALFORMED),
        (
            "another resource kind's prefix",
            "vol-0a1b2c3d4e5f60718",
            MALFORMED,
            MALFORMED,
        ),
        ("the prefix with no digits at all", "i-", MALFORMED, MALFORMED),
        (
            "one digit short of the short form",
            "i-0a1b2c3",
            MALFORMED,
            MALFORMED,
        ),
        (
            "one digit past the long form",
            "i-0a1b2c3d4e5f607189",
            MALFORMED,
            MALFORMED,
        ),
        (
            "upper-case digits, which no issued id carries",
            "i-0A1B2C3D",
            MALFORMED,
            MALFORMED,
        ),
        (
            "a long form whose leading digit is above zero",
            "i-9a1b2c3d4e5f60718",
            MALFORMED,
            MALFORMED,
        ),
        (
            "the all-zero long id",
            "i-00000000000000000",
            MALFORMED,
            MALFORMED,
        ),
        (
            "a long form this service never issued",
            "i-0a1b2c3d4e5f60718",
            MALFORMED,
            MALFORMED,
        ),
        (
            "another long form this service never issued",
            "i-0123456789abcdef0",
            MALFORMED,
            MALFORMED,
        ),
        (
            "the retired short form, nothing launched for it",
            "i-0abc1234",
            NOT_FOUND,
            NOT_FOUND,
        ),
        // The all-zero placeholder is where the two readings part: this operation's own
        // recorded contract looks it up and reports it absent, while the start reads ids
        // through the form EC2 ISSUES, which no mint can produce the null id in.
        ("the all-zero short id", "i-00000000", NOT_FOUND, MALFORMED),
    ]
}

/// How `ModifyInstanceCreditSpecification` words a value it cannot read: it names the instance
/// id, the sentence the operations whose own validator says an id "is malformed" answer.
fn credit_specification_malformed(instance_id: &str) -> String {
    format!("The instance ID '{instance_id}' is malformed")
}

/// How `StartInstances` words a value it cannot read: EC2's id parser quotes the value it was
/// given, which is the other of the two sentences this service answers that cause with.
fn start_malformed(instance_id: &str) -> String {
    format!("Invalid id: \"{instance_id}\"")
}

#[tokio::test]
async fn a_long_form_instance_id_this_service_never_issued_cannot_be_decoded() {
    let (router, engine) = super::ec2_query::emulator();
    let launched = launch(&router).await;

    for (case, named, credit_expected, start_expected) in rows() {
        // The bad id travels BESIDE the instance the store really minted, so what the refusal
        // answers is that one value rather than the request as a whole.
        let credit_entries = vec![
            param("InstanceCreditSpecification.1.InstanceId", &launched),
            param("InstanceCreditSpecification.1.CpuCredits", "standard"),
            param("InstanceCreditSpecification.2.InstanceId", named),
            param("InstanceCreditSpecification.2.CpuCredits", "standard"),
        ];
        let (status, body) = api(
            &router,
            "ModifyInstanceCreditSpecification",
            &credit_entries,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from ModifyInstanceCreditSpecification, got \
             {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, credit_expected,
            "case {case:?}: expected {credit_expected} for {named}, got {code:?} in {body}"
        );
        if credit_expected == MALFORMED {
            let message = error_message(&body);
            assert_eq!(
                message,
                credit_specification_malformed(named),
                "case {case:?}: expected the sentence naming only {named}, got {message:?}"
            );
            assert!(
                !message.contains(launched.as_str()),
                "case {case:?}: a value the service cannot read must not implicate the \
                 instance beside it, got {message:?}"
            );
        }

        let (status, body) = api(
            &router,
            "StartInstances",
            &[
                param("InstanceId.1", &launched),
                param("InstanceId.2", named),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from StartInstances, got {status} with body \
             {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, start_expected,
            "case {case:?}: expected {start_expected} for {named} from StartInstances, got \
             {code:?} in {body}"
        );
        if start_expected == MALFORMED {
            let message = error_message(&body);
            assert_eq!(
                message,
                start_malformed(named),
                "case {case:?}: expected the id parser's own template for {named}, got \
                 {message:?}"
            );
            assert!(
                !message.contains(launched.as_str()),
                "case {case:?}: a value the service cannot read must not implicate the \
                 instance beside it, got {message:?}"
            );
        }
    }

    // The id the mint DREW is decoded, so both operations serve it: the refusals above are
    // about the identifier a hand-written id carries, not about the long form itself.
    let (status, body) = api(
        &router,
        "ModifyInstanceCreditSpecification",
        &[
            param("InstanceCreditSpecification.1.InstanceId", &launched),
            param("InstanceCreditSpecification.1.CpuCredits", "standard"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a minted instance id must be decoded by ModifyInstanceCreditSpecification, got \
         {status} with body {body}"
    );
    let (status, body) = api(&router, "StartInstances", &[param("InstanceId.1", &launched)]).await;
    assert_eq!(
        status, 200,
        "a minted instance id must be decoded by StartInstances, got {status} with body {body}"
    );

    // Every long-form row carries an identifier this service never drew, which is what the
    // decoder answers on — read off the store rather than assumed here.
    let state = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
    let store = state.lock();
    for (case, named, _, _) in rows() {
        if let Some(identifier) = ec2::state::long_form_identifier(named) {
            assert!(
                !store.instance_identifier_was_issued(identifier),
                "case {case:?}: this suite's row must carry an identifier no mint drew, \
                 {named} is one that was issued"
            );
        }
    }
    assert!(
        ec2::state::long_form_identifier(&launched)
            .is_some_and(|identifier| store.instance_identifier_was_issued(identifier)),
        "the launched instance's id must carry an identifier the mint drew, got {launched}"
    );
}

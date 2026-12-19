// SPDX-License-Identifier: CC0-1.0

//! The ordering invariant every instant this service PERSISTS satisfies.
//!
//! RULE: an operation that records a change stamps the instant it persists from the
//! store's own instant accessor, so every recorded instant is strictly later than every
//! instant the store has already handed out — two changes recorded inside the same
//! millisecond never collapse onto the same stamp, and a stamp a write persists is never
//! earlier than one an earlier write persisted. The accessor exists because
//! `creationTime`/`updateTime` are millisecond-resolution on the wire
//! (`smithy_query(query="shape",shape="EmailContact")` carries them as
//! `@timestampFormat("date-time")`), which would otherwise order two changes made inside
//! one millisecond wrongly or not at all.
//!
//! Three operations of this service record an instant: `CreateEmailContact` (the
//! contact's creation and update instants), `SendActivationCode` (the issue instant the
//! activation code's documented 12-hour lifetime runs from) and `ActivateEmailContact`
//! (the update instant of the status change it makes). Every case below drives them
//! through the harness `email_contacts.rs` builds — the production
//! `MultiServiceRouter`, restJson1 serialization and the modelled-constraint walk —
//! back to back, so the whole sequence lands inside a millisecond or two and the
//! ordering is a property of the stamps rather than of the wall clock.
//!
//! The other half of the same rule, pinned by the tests at the end: a call this service
//! REFUSES records nothing beyond the attempt the call itself spends, so it draws no
//! recorded instant and leaves the store's timeline where it found it — otherwise a caller
//! repeating a refusal would push that timeline past the clock and every instant recorded
//! afterwards with it. The one thing a refusal of this service spends is an attempt of an
//! outstanding activation token, the budget the submitted code's own documentation bounds;
//! that spend moves the token's attempt count and nothing else, the timeline included.

use serde_json::Value;
use service_com_amazonaws_notificationscontacts_notificationscontacts::state::{
    self, MAX_EMAIL_CONTACTS, STATUS_ACTIVE,
};

use crate::email_contacts::{
    activate, as_millis, create_ok, emulator, get_ok, issued_code, send_code, unknown_arn,
    Emulator,
};

/// The issue instant the store holds for the activation token of `arn`.
///
/// `SendActivationCode` has an empty output and no response of this service carries the
/// instant, so the store is the only place it can be read — the same door
/// `activation_code_bounds.rs` reads the token through.
fn issued_at(em: &Emulator, arn: &str) -> i64 {
    state::service_state(&*em.engine)
        .expect("the emulator's own engine must expose this service's store")
        .lock()
        .contact(arn)
        .and_then(|contact| {
            contact
                .activation_token
                .as_ref()
                .map(|token| token.issued_at_millis)
        })
        .unwrap_or_else(|| panic!("{arn} must hold an activation token after a send"))
}

/// Assert that `recorded` — instants in the order the calls persisted them — rises
/// strictly.
fn assert_strictly_increasing(case: &str, recorded: &[(String, i64)]) {
    assert!(
        recorded.len() >= 2,
        "case {case:?}: the sequence must record at least two instants to order, got {recorded:?}"
    );
    for pair in recorded.windows(2) {
        let (earlier_label, earlier) = &pair[0];
        let (later_label, later) = &pair[1];
        assert!(
            later > earlier,
            "case {case:?}: {later_label} was recorded after {earlier_label}, so it must be \
             strictly later; got {later} against {earlier} (whole sequence: {recorded:?})"
        );
    }
}

/// One row of the table below: a write sequence, described by what it writes.
struct Row {
    label: &'static str,
    /// Further contacts created after the subject and before the first send. Each
    /// records its own creation instant, so a send that follows has to be stamped past
    /// all of them.
    bystanders: usize,
    /// How many activation codes are sent for the subject; each send mints a code and
    /// records the instant that code's lifetime runs from.
    sends: usize,
    /// Whether the subject is activated at the end with the last code sent, which
    /// records the update instant of the status change.
    activates: bool,
}

/// Drive `row`'s write sequence on a fresh emulator and return every instant it
/// recorded, in the order the calls recorded them.
async fn recorded_instants(row: &Row) -> Vec<(String, i64)> {
    let case = row.label;
    let em = emulator();
    let mut recorded: Vec<(String, i64)> = Vec::new();

    let arn = create_ok(&em, "subject", "subject@example.com").await;
    let subject = get_ok(&em, &arn).await;
    let created = as_millis(&subject, "creationTime");
    assert_eq!(
        as_millis(&subject, "updateTime"),
        created,
        "case {case:?}: a contact nothing has changed since its creation carries one \
         instant for both members, got {subject:?}"
    );
    recorded.push(("the subject's creationTime".to_string(), created));

    for n in 0..row.bystanders {
        let name = format!("bystander-{n}");
        let other = create_ok(&em, &name, &format!("{name}@example.com")).await;
        let instant = as_millis(&get_ok(&em, &other).await, "creationTime");
        recorded.push((format!("{name}'s creationTime"), instant));
    }

    for n in 0..row.sends {
        let (status, body) = send_code(&em, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: send {} must answer 200, got {status} / {body:?}",
            n + 1
        );
        recorded.push((
            format!("the issue instant of the code send {} minted", n + 1),
            issued_at(&em, &arn),
        ));
    }

    if row.activates {
        let code = issued_code(&em, &arn)
            .unwrap_or_else(|| panic!("case {case:?}: the send must persist a code to activate"));
        let (status, body) = activate(&em, &arn, &code).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the issued code must activate the contact, got {status} / {body:?}"
        );
        let activated = get_ok(&em, &arn).await;
        assert_eq!(
            activated.get("status").and_then(Value::as_str),
            Some(STATUS_ACTIVE),
            "case {case:?}: the activated contact must read back {STATUS_ACTIVE}, got {activated:?}"
        );
        recorded.push((
            "the subject's updateTime after its activation".to_string(),
            as_millis(&activated, "updateTime"),
        ));
    }

    recorded
}

#[tokio::test]
async fn every_recorded_instant_is_strictly_later_than_the_ones_before_it() {
    // Rows differ along what the rule generalises over: WHICH writes record an instant,
    // how many of them there are, and in which order they run. Every row's calls run
    // back to back, so each one exercises several writes inside the same millisecond —
    // the case the store's accessor exists for. The bystander counts stay inside
    // MAX_EMAIL_CONTACTS, the quota a create is refused past.
    let rows = [
        Row {
            label: "one send straight after the create",
            bystanders: 0,
            sends: 1,
            activates: false,
        },
        Row {
            label: "one send, then the activation",
            bystanders: 0,
            sends: 1,
            activates: true,
        },
        Row {
            label: "two sends, the second superseding the first",
            bystanders: 0,
            sends: 2,
            activates: false,
        },
        Row {
            label: "five sends, then the activation",
            bystanders: 0,
            sends: 5,
            activates: true,
        },
        Row {
            label: "a send behind one other contact's create",
            bystanders: 1,
            sends: 1,
            activates: true,
        },
        Row {
            label: "a send behind a burst of creates",
            bystanders: MAX_EMAIL_CONTACTS - 2,
            sends: 1,
            activates: false,
        },
        Row {
            label: "sends and an activation behind a full store of creates",
            bystanders: MAX_EMAIL_CONTACTS - 1,
            sends: 3,
            activates: true,
        },
    ];

    for row in &rows {
        assert!(
            row.bystanders < MAX_EMAIL_CONTACTS,
            "case {:?}: the row must stay inside the {MAX_EMAIL_CONTACTS}-contact quota",
            row.label
        );
        let recorded = recorded_instants(row).await;
        assert_strictly_increasing(row.label, &recorded);
    }
}

/// The seed the randomized sequences are drawn from. Fixed, so a failing case replays
/// exactly, and named in every assertion message below.
const SEED: u64 = 0x2545_f491_4f6c_dd1d;

/// How many randomized sequences run — bounded, so the suite stays quick and writes
/// nothing to disk.
const SEQUENCE_CASES: u64 = 8;

/// How many operations each randomized sequence drives.
const STEPS_PER_SEQUENCE: u64 = 14;

/// SplitMix64, so the step choices below are reproducible from [`SEED`] alone without a
/// generator dependency.
fn next_u64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[tokio::test]
async fn a_randomized_write_sequence_still_records_strictly_increasing_instants() {
    // The invariant is an ORDERING one, so it is checked over generated sequences as
    // well as the table above: whichever writes a caller interleaves, and in whatever
    // order, the instants the store persisted rise strictly.
    for case in 0..SEQUENCE_CASES {
        let label = format!("seed {SEED:#x}, sequence {case}");
        let mut rng = SEED ^ case;
        let em = emulator();
        // Each contact, with whether it has been activated: a send is refused for an
        // active contact and an activation of one records nothing, so neither is driven
        // here — the refused send is driven by the last test of this suite, and the
        // refused activation by its own suite.
        let mut contacts: Vec<(String, bool)> = Vec::new();
        let mut recorded: Vec<(String, i64)> = Vec::new();

        for step in 0..=STEPS_PER_SEQUENCE {
            // The first step always creates, so the later steps have a contact to work
            // on; after that the operation is drawn.
            let roll = if step == 0 { 0 } else { next_u64(&mut rng) % 3 };
            let pick = next_u64(&mut rng) as usize;
            match roll {
                0 if contacts.len() < MAX_EMAIL_CONTACTS => {
                    let name = format!("seq{case}-{step}");
                    let arn = create_ok(&em, &name, &format!("{name}@example.com")).await;
                    let instant = as_millis(&get_ok(&em, &arn).await, "creationTime");
                    contacts.push((arn, false));
                    recorded.push((format!("step {step}: {name}'s creationTime"), instant));
                }
                1 | 2 if contacts.iter().any(|(_, active)| !active) => {
                    let inactive: Vec<usize> = contacts
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, active))| !active)
                        .map(|(index, _)| index)
                        .collect();
                    let index = inactive[pick % inactive.len()];
                    let arn = contacts[index].0.clone();
                    let (status, body) = send_code(&em, &arn).await;
                    assert_eq!(
                        status, 200,
                        "case {label:?} step {step}: a send for an inactive contact must \
                         answer 200, got {status} / {body:?}"
                    );
                    recorded.push((
                        format!("step {step}: the issue instant of the code minted for {arn}"),
                        issued_at(&em, &arn),
                    ));

                    if roll == 2 {
                        let code = issued_code(&em, &arn).unwrap_or_else(|| {
                            panic!("case {label:?} step {step}: the send must persist a code")
                        });
                        let (status, body) = activate(&em, &arn, &code).await;
                        assert_eq!(
                            status, 200,
                            "case {label:?} step {step}: the issued code must activate the \
                             contact, got {status} / {body:?}"
                        );
                        contacts[index].1 = true;
                        recorded.push((
                            format!("step {step}: {arn}'s updateTime after its activation"),
                            as_millis(&get_ok(&em, &arn).await, "updateTime"),
                        ));
                    }
                }
                // Nothing to do: the store is at its quota, or every contact is already
                // active. The sequence keeps going.
                _ => {}
            }
        }

        assert_strictly_increasing(&label, &recorded);
    }
}

/// EVERYTHING this service's store holds, as its own `Debug` rendering.
///
/// The whole store rather than the records alone, because what a refusal must leave alone
/// includes the state no response carries: the generator the ids and activation codes are
/// drawn from, and the timeline the instants above are stamped from. Comparing the
/// rendering across a burst of refusals needs no clock, and a refusal that touched any of
/// it fails the comparison.
fn store_debug(em: &Emulator) -> String {
    let store = state::service_state(&*em.engine)
        .expect("the emulator's own engine must expose this service's store");
    format!("{:?}", *store.lock())
}

/// How many times each refusal below is repeated. What the rule rules out is an advance per
/// REFUSAL, so a store that moved its timeline on each one would be this many milliseconds
/// past the clock by the end.
const REFUSALS: usize = 300;

/// The most milliseconds a RECORDED instant may legitimately lead the clock by.
///
/// A recorded instant is stamped one millisecond past the clock for each earlier change
/// recorded inside the same millisecond — the monotonic guarantee the suite above is about —
/// so the reading below allows one millisecond per recorded write this test makes, of which
/// there are a handful.
const MONOTONIC_LEAD_MILLIS: i64 = 32;

#[tokio::test]
async fn a_refused_send_records_nothing_and_leaves_the_instant_timeline_alone() {
    let em = emulator();
    let inactive = create_ok(&em, "inactive", "inactive@example.com").await;
    let active = create_ok(&em, "active", "active@example.com").await;
    let (status, body) = send_code(&em, &active).await;
    assert_eq!(
        status, 200,
        "the send that mints the code must answer 200, got {status} / {body:?}"
    );
    let code =
        issued_code(&em, &active).expect("that send must have persisted a code to activate");
    let (status, body) = activate(&em, &active, &code).await;
    assert_eq!(
        status, 200,
        "the issued code must activate the contact, got {status} / {body:?}"
    );

    // The two refusals `SendActivationCode` answers, over what each generalises over: the
    // modelled 404 for an ARN the store does not hold (whatever its well-formed id looks
    // like) and the modelled 409 for a contact that is already active.
    let letters = unknown_arn('b');
    let digits = unknown_arn('4');
    let cases: [(&str, &str, u16); 3] = [
        ("an unused ARN whose id is 27 letters", &letters, 404),
        ("an unused ARN whose id is 27 digits", &digits, 404),
        ("the ARN of an already-active contact", &active, 409),
    ];

    for (case, arn, expected) in cases {
        let before = store_debug(&em);
        for attempt in 1..=REFUSALS {
            let (status, body) = send_code(&em, arn).await;
            assert_eq!(
                status, expected,
                "case {case:?}: refusal {attempt} must answer {expected}, got {status} / \
                 {body:?}"
            );
        }
        assert_eq!(
            before,
            store_debug(&em),
            "case {case:?}: {REFUSALS} refused sends persist nothing, so the store must read \
             exactly as it did before them"
        );
    }

    // So the timeline the refusals left alone is still the clock's: the instant the next
    // send RECORDS is not past a clock reading taken after it.
    let (status, body) = send_code(&em, &inactive).await;
    assert_eq!(
        status, 200,
        "the send for the inactive contact must answer 200, got {status} / {body:?}"
    );
    let recorded = issued_at(&em, &inactive);
    let clock = state::now_epoch_millis();
    assert!(
        recorded <= clock + MONOTONIC_LEAD_MILLIS,
        "case the recorded issue instant after {} refusals: it must still be stamped on the \
         clock, within the {MONOTONIC_LEAD_MILLIS}ms lead a burst of recorded writes may \
         carry; got {recorded} against the clock reading {clock}, which is {} ms ahead",
        REFUSALS * cases.len(),
        recorded - clock
    );
}

/// The same rule over EVERY refusal this service answers, not just the two
/// `SendActivationCode` has: a refused call persists nothing beyond the attempt the call
/// ITSELF spends, so what it draws from the store's recording accessors is that attempt and
/// nothing more — the record set, the generator the ids and activation codes come from, and
/// the instant timeline a recorded `creationTime`/`updateTime` is stamped from are otherwise
/// exactly as the refusal found them — and the next change the service records is therefore
/// still stamped on the real clock however many refusals preceded it.
///
/// The attempt a call spends is what the submitted activation code's own documentation
/// bounds (`smithy_query(query="doc",shape="ActivateEmailContactRequest",member="code")`
/// reads "An email contact has a maximum of five activation attempts."), so exactly one
/// refusal of this service spends anything: a code compared against an OUTSTANDING token,
/// which takes one of that token's attempts before it is refused. Every other refusal
/// spends nothing at all, which is why the rule splits into the two tests below rather than
/// into a rule that would have to call that one spend a defect:
///
/// * [`a_refused_call_records_nothing_and_leaves_the_instant_timeline_alone`] spans the
///   refusals that spend nothing — WHICH refusal the call earns (the modelled 404 for an ARN
///   no record uses, the 400 for an input the shape refuses, the 402 for a create past the
///   published quota), WHICH operation answers it (`GetEmailContact`,
///   `DeleteEmailContact`, `ActivateEmailContact` where it resolves no token,
///   `CreateEmailContact`, `SendActivationCode` for a deleted contact) and how MANY times
///   the caller repeats it ([`REFUSALS`]) — and reads the whole store back unchanged.
/// * [`a_refused_activation_against_an_outstanding_token_spends_only_that_attempt`] spans
///   the one refusal that does spend: it must move that token's attempt count by exactly
///   one and leave every other thing the same comparison covers — the other records, their
///   own attempt counts, the generator and the instant timeline — where it found them.
mod a_refusal_records_only_the_attempt_it_spends {
    use serde_json::{json, Value};
    use service_com_amazonaws_notificationscontacts_notificationscontacts::state::{
        self, MAX_ACTIVATION_ATTEMPTS, MAX_EMAIL_CONTACTS, STATUS_ACTIVE, STATUS_INACTIVE,
    };

    use crate::activation_code_bounds::{status_of, token_attempts, wrong_codes};
    use crate::email_contacts::{
        activate, as_millis, create, create_ok, delete, emulator, error_code, get, get_ok,
        issued_code, send_code, unknown_arn, Emulator,
    };

    use super::{store_debug, MONOTONIC_LEAD_MILLIS, REFUSALS};

    /// A well-formed activation code — 7 lowercase alphanumerics — so an activation row is
    /// refused for the ARN or the absent token and never for the code's shape.
    const WELL_FORMED_CODE: &str = "a1b2c3d";

    /// Which refused call a row repeats.
    #[derive(Debug, Clone, Copy)]
    enum Refusal {
        /// `SendActivationCode` for a contact that was created and then deleted.
        SendToADeletedContact,
        /// `GetEmailContact` for an ARN no record uses.
        GetAnUnknownArn,
        /// `DeleteEmailContact` for an ARN no record uses.
        DeleteAnUnknownArn,
        /// `ActivateEmailContact` for an ARN no record uses.
        ActivateAnUnknownArn,
        /// `ActivateEmailContact` for a contact no send has issued a code for.
        ActivateAContactWithNoToken,
        /// `CreateEmailContact` with an address the modelled pattern refuses.
        CreateWithAMalformedAddress,
        /// `CreateEmailContact` with the store already at the published quota.
        CreateAtTheQuota,
    }

    /// One row: a refusal with the status and error shape this service answers it with
    /// (`smithy_query(query="operation",operation="SendActivationCode")` and its siblings).
    #[derive(Debug, Clone, Copy)]
    struct Row {
        refusal: Refusal,
        status: u16,
        error: &'static str,
    }

    /// What one row's refusal addresses, built before the repetitions begin.
    struct Fixture {
        /// Inactive, with no activation token — the contact an activation row addresses.
        untokened: String,
        /// The ARN a row's refusal names, where it names one.
        addressed: String,
        /// The contacts a quota row filled the store with, one of which is deleted to make
        /// room for the probe create below.
        fillers: Vec<String>,
    }

    /// Build the fixture `row` repeats its refusal against.
    async fn setup(em: &Emulator, case: &str, row: Row) -> Fixture {
        let untokened = create_ok(em, "untokened", "untokened@example.com").await;
        let mut fillers: Vec<String> = Vec::new();
        let addressed = match row.refusal {
            Refusal::SendToADeletedContact => {
                let doomed = create_ok(em, "doomed", "doomed@example.com").await;
                let (status, body) = delete(em, &doomed).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the fixture delete must answer 200, got {status} / {body:?}"
                );
                doomed
            }
            Refusal::GetAnUnknownArn => unknown_arn('q'),
            Refusal::DeleteAnUnknownArn => unknown_arn('5'),
            Refusal::ActivateAnUnknownArn => unknown_arn('z'),
            Refusal::ActivateAContactWithNoToken => untokened.clone(),
            Refusal::CreateWithAMalformedAddress => String::new(),
            Refusal::CreateAtTheQuota => {
                // The fixture already holds one contact; fill the rest of the quota.
                for index in 0..MAX_EMAIL_CONTACTS.saturating_sub(1) {
                    fillers.push(
                        create_ok(em, &format!("filler{index}"), &format!("f{index}@example.com"))
                            .await,
                    );
                }
                String::new()
            }
        };
        Fixture {
            untokened,
            addressed,
            fillers,
        }
    }

    /// Make the row's refused call once.
    async fn refused_call(em: &Emulator, row: Row, fixture: &Fixture) -> (u16, Value) {
        match row.refusal {
            Refusal::SendToADeletedContact => send_code(em, &fixture.addressed).await,
            Refusal::GetAnUnknownArn => get(em, &fixture.addressed).await,
            Refusal::DeleteAnUnknownArn => delete(em, &fixture.addressed).await,
            Refusal::ActivateAnUnknownArn | Refusal::ActivateAContactWithNoToken => {
                activate(em, &fixture.addressed, WELL_FORMED_CODE).await
            }
            // `emailAddress` carries `^(.+)@(.+)$`, which this address does not satisfy.
            Refusal::CreateWithAMalformedAddress => {
                create(
                    em,
                    &json!({ "name": "malformed", "emailAddress": "no-at-sign.example" }),
                )
                .await
            }
            Refusal::CreateAtTheQuota => {
                create(
                    em,
                    &json!({
                        "name": "past-the-quota",
                        "emailAddress": "past-the-quota@example.com",
                    }),
                )
                .await
            }
        }
    }

    #[tokio::test]
    async fn a_refused_call_records_nothing_and_leaves_the_instant_timeline_alone() {
        let rows = [
            Row {
                refusal: Refusal::SendToADeletedContact,
                status: 404,
                error: "ResourceNotFoundException",
            },
            Row {
                refusal: Refusal::GetAnUnknownArn,
                status: 404,
                error: "ResourceNotFoundException",
            },
            Row {
                refusal: Refusal::DeleteAnUnknownArn,
                status: 404,
                error: "ResourceNotFoundException",
            },
            Row {
                refusal: Refusal::ActivateAnUnknownArn,
                status: 404,
                error: "ResourceNotFoundException",
            },
            Row {
                refusal: Refusal::ActivateAContactWithNoToken,
                status: 404,
                error: "ResourceNotFoundException",
            },
            Row {
                refusal: Refusal::CreateWithAMalformedAddress,
                status: 400,
                error: "ValidationException",
            },
            Row {
                refusal: Refusal::CreateAtTheQuota,
                status: 402,
                error: "ServiceQuotaExceededException",
            },
        ];

        for row in rows {
            let case = format!("{:?}", row.refusal);
            let em = emulator();
            let fixture = setup(&em, &case, row).await;

            let before = store_debug(&em);
            for attempt in 1..=REFUSALS {
                let (status, body) = refused_call(&em, row, &fixture).await;
                assert_eq!(
                    status, row.status,
                    "case {case:?}: refusal {attempt} must answer {}, got {status} / {body:?}",
                    row.status
                );
                assert_eq!(
                    error_code(&body),
                    row.error,
                    "case {case:?}: refusal {attempt} must report {}, got {body:?}",
                    row.error
                );
            }
            assert_eq!(
                before,
                store_debug(&em),
                "case {case:?}: {REFUSALS} refused calls persist nothing, so the store must read \
                 exactly as it did before them"
            );

            // The record the refusals addressed still reads back as itself, so the comparison
            // above is over a store that really holds it.
            let read = get_ok(&em, &fixture.untokened).await;
            assert_eq!(
                read["arn"].as_str(),
                Some(fixture.untokened.as_str()),
                "case {case:?}: the fixture contact must still read back after the refusals, got \
                 {read:?}"
            );

            // A store at its quota refuses a create, so the quota row frees one of its own
            // filler slots first — after the snapshot comparison, so what it records is its own.
            if let Some(filler) = fixture.fillers.first() {
                let (status, body) = delete(&em, filler).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: deleting the filler must answer 200, got {status} / {body:?}"
                );
            }

            // So the timeline the refusals left alone is still the clock's: the instants the
            // next create RECORDS are not past a clock reading taken after it.
            let probe = create_ok(&em, "probe", "probe@example.com").await;
            let clock = state::now_epoch_millis();
            let contact = get_ok(&em, &probe).await;
            let created = as_millis(&contact, "creationTime");
            let updated = as_millis(&contact, "updateTime");
            assert_eq!(
                created, updated,
                "case {case:?}: nothing has changed the probe contact since its creation, so \
                 both instants must be the one stamp; got creationTime {created} and updateTime \
                 {updated}"
            );
            assert!(
                created <= clock + MONOTONIC_LEAD_MILLIS,
                "case {case:?}: the recorded creationTime must still be stamped on the clock \
                 after {REFUSALS} refusals, within the {MONOTONIC_LEAD_MILLIS}ms lead a burst of \
                 recorded writes may carry; got {created} against the clock reading {clock}, \
                 which is {} ms ahead",
                created - clock
            );
        }
    }

    /// Put the attempt count of the token `arn` holds back to `attempts`.
    ///
    /// The one change the rule lets a refusal make, undone — so what the comparison that
    /// follows asks is whether the refusal made any OTHER change. The same door
    /// `activation_code_bounds.rs` ages a token through, rather than a second one.
    fn restore_token_attempts(em: &Emulator, arn: &str, attempts: u32) {
        let store = state::service_state(&*em.engine)
            .expect("the emulator's own engine must expose this service's store");
        let mut store = store.lock();
        let token = store
            .contact_mut(arn)
            .and_then(|contact| contact.activation_token.as_mut())
            .unwrap_or_else(|| panic!("{arn} must hold an activation token to restore"));
        token.attempts = attempts;
    }

    /// A contact holding an OUTSTANDING token with `already_spent` of the attempts that
    /// token admits taken, ACTIVE when `active`, plus the code the token holds.
    ///
    /// Every attempt is spent the way the service spends one — a well-formed code compared
    /// against the token — so the fixture is a state a caller really reaches. The call that
    /// ACTIVATES a contact is one of those attempts too, which is why an active row starts
    /// at one rather than at none.
    async fn contact_with_spent_attempts(
        em: &Emulator,
        label: &str,
        active: bool,
        already_spent: u32,
    ) -> (String, String) {
        let arn = create_ok(em, label, &format!("{label}@example.com")).await;
        let (status, body) = send_code(em, &arn).await;
        assert_eq!(
            status, 200,
            "case {label:?}: the send must mint an activation token, got {status} / {body:?}"
        );
        let code = issued_code(em, &arn).expect("the send must persist a code");

        if active {
            let (status, body) = activate(em, &arn, &code).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the issued code must activate the contact, got {status} / \
                 {body:?}"
            );
        }

        let taken = token_attempts(em, &arn)
            .unwrap_or_else(|| panic!("case {label:?}: the contact must hold a token to spend"));
        for (index, wrong) in wrong_codes(&code, already_spent.saturating_sub(taken) as usize)
            .iter()
            .enumerate()
        {
            let (status, body) = activate(em, &arn, wrong).await;
            assert_eq!(
                status, 400,
                "case {label:?}: fixture attempt {} is inside the budget, so it must be the \
                 modelled 400, got {status} / {body:?}",
                index + 1
            );
        }
        assert_eq!(
            token_attempts(em, &arn),
            Some(already_spent),
            "case {label:?}: the fixture must hold a token with {already_spent} of its \
             attempts spent"
        );

        (arn, code)
    }

    /// The carve-out: the ONE refusal of this service that spends something must spend
    /// exactly that one thing.
    ///
    /// A well-formed code compared against an outstanding token takes one of that token's
    /// documented attempts and only then answers the modelled 400, so the comparison here is
    /// the whole store with that one spend undone: everything else the rendering covers —
    /// the other records, their own attempt counts, the generator the ids and codes are
    /// drawn from, and the instant timeline — must read exactly as the refusal found it.
    #[tokio::test]
    async fn a_refused_activation_against_an_outstanding_token_spends_only_that_attempt() {
        // Rows span what the carve-out generalises over: how much of the documented budget
        // is already spent when the refused code arrives (from none of it through to its
        // last admitted attempt, the whole range in which a token is still outstanding) and
        // whether the contact that holds the token is already active — a status the spend
        // does not turn on.
        for active in [false, true] {
            // Activating a contact spends one of its attempts, so an active row's budget is
            // one in already.
            let least_spent = u32::from(active);
            for already_spent in least_spent..MAX_ACTIVATION_ATTEMPTS {
                let case = format!(
                    "{already_spent} of {MAX_ACTIVATION_ATTEMPTS} attempts spent, on an \
                     {} contact",
                    if active { STATUS_ACTIVE } else { STATUS_INACTIVE }
                );
                let em = emulator();

                // A bystander holding an outstanding token of its own, so the comparison
                // below covers a second record and a second attempt count the refusal has
                // no business touching.
                let (bystander, _) =
                    contact_with_spent_attempts(&em, "bystander", false, 1).await;
                let (arn, code) =
                    contact_with_spent_attempts(&em, "subject", active, already_spent).await;

                // Which well-formed code is submitted makes no difference: anything that is
                // not the token's own code is compared against it and refused.
                let wrong = wrong_codes(&code, 1).remove(0);
                let before = store_debug(&em);
                let (status, body) = activate(&em, &arn, &wrong).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: the token is outstanding, so a disagreeing code must be \
                     the modelled 400, got {status} / {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: expected ValidationException, got {body:?}"
                );

                assert_eq!(
                    token_attempts(&em, &arn),
                    Some(already_spent + 1),
                    "case {case:?}: a call compared against an outstanding token spends one \
                     of its attempts, so the count must read {}",
                    already_spent + 1
                );
                assert_eq!(
                    token_attempts(&em, &bystander),
                    Some(1),
                    "case {case:?}: the refusal addressed another contact's token, so this \
                     one's attempt count must be as it was"
                );

                // The one spend undone, the whole store must read exactly as it did before
                // the refusal — the instant timeline it is stamped from included.
                restore_token_attempts(&em, &arn, already_spent);
                assert_eq!(
                    before,
                    store_debug(&em),
                    "case {case:?}: a refused activation persists nothing but the attempt it \
                     spends, so the store with that spend undone must read exactly as it did \
                     before the refusal"
                );

                let expected_status = if active { STATUS_ACTIVE } else { STATUS_INACTIVE };
                assert_eq!(
                    status_of(&em, &arn).await,
                    expected_status,
                    "case {case:?}: a refused activation must leave the contact \
                     {expected_status}"
                );

                // So the timeline that refusal left alone is still the clock's: the instant
                // the next create RECORDS is not past a clock reading taken after it.
                let probe = create_ok(&em, "probe", "probe@example.com").await;
                let clock = state::now_epoch_millis();
                let created = as_millis(&get_ok(&em, &probe).await, "creationTime");
                assert!(
                    created <= clock + MONOTONIC_LEAD_MILLIS,
                    "case {case:?}: the recorded creationTime must still be stamped on the \
                     clock after the refused activation, within the \
                     {MONOTONIC_LEAD_MILLIS}ms lead a burst of recorded writes may carry; got \
                     {created} against the clock reading {clock}, which is {} ms ahead",
                    created - clock
                );
            }
        }
    }
}

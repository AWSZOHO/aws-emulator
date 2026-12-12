// SPDX-License-Identifier: CC0-1.0

//! What a MEMBERSHIP write does to the billing group it was written to, end to end over
//! the service's real `restJson1` wire through [`MultiServiceRouter::dispatch`] — the same
//! path the production router serves.
//!
//! RULE: a read of a billing group reports the membership the group holds (`Size` is "the
//! number of accounts in the particular billing group",
//! `smithy_query(query="doc",shape="BillingGroupListElement",member="Size")`), so a write
//! that changes which accounts a standing group holds leaves that group MODIFIED, whatever
//! asked for the write: `LastModifiedTime` becomes the instant of the write and the
//! generation that move supersedes is frozen, so a read scoped to a period the previous
//! generation held still reports the group as it stood then. A call or a look that changes
//! no membership modifies nothing, so the group keeps the instant and the generation it
//! had.
//!
//! The rows span what the rule generalises over — WHICH writer records the membership, and
//! how many accounts it moves: an account joining the consolidated billing family that the
//! group electing `AccountGrouping.AutoAssociate` takes in with no request of this API
//! involved (one account, three), an `AssociateAccounts` naming accounts the group does not
//! hold (one, two), a `DisassociateAccounts` taking a member out, and the three ways a
//! write changes no membership at all (nobody joins, somebody joins while no group elects
//! the flag, and an `AssociateAccounts` restating a membership the group already holds).
//! The two kinds of write are reported the same way, which is the point: a client cannot
//! tell from the group which kind produced the membership it sees.
//!
//! `tests/all/membership_writes_keep_superseded_generations.rs` owns the generation rule
//! for the REQUESTED writes in depth, and `tests/all/auto_associate_new_family_accounts.rs`
//! owns which accounts the automatic rule takes in; this suite is about what either write
//! leaves on the group record.
//!
//! The wire cannot write in a PAST billing period — a write happens now — so a row writes
//! through the real wire and then backdates the stored instants, which is the one thing the
//! test cannot ask the service for.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::{
    ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::billing_family_membership::record_billing_family;
use crate::billing_group_billing_periods::{assert_members, current_period};
use crate::pricing_rule_association_periods::{period_start_millis, shift_period};

/// The routes these rows drive, at the methods their modelled HTTP bindings name
/// (`smithy_query(query="operation",operation="AssociateAccounts,DisassociateAccounts")`:
/// both are `POST`).
const CREATE_PLAN_PATH: &str = "/create-pricing-plan";
const CREATE_GROUP_PATH: &str = "/create-billing-group";
const LIST_GROUPS_PATH: &str = "/list-billing-groups";
const ASSOCIATE_PATH: &str = "/associate-accounts";
const DISASSOCIATE_PATH: &str = "/disassociate-accounts";

/// The two accounts every row's group is created over: twelve digits, as `AccountId`'s
/// modelled `^[0-9]{12}$` requires. [`PRIMARY`] is the group's primary account, which no
/// disassociation may take out, so [`MEMBER`] is the plain member a row may release.
const PRIMARY: &str = "100000000001";
const MEMBER: &str = "100000000002";

/// The accounts a row brings INTO its group — by joining the consolidated billing family,
/// or by being named in an `AssociateAccounts`. Each row runs on an engine of its own, so
/// the same ids serve every row.
const NEWCOMERS: [&str; 3] = ["200000000001", "200000000002", "200000000003"];

/// Which writer records the membership this row's group ends up with.
#[derive(Clone, Copy, Debug)]
enum Write {
    /// This many accounts JOIN the consolidated billing family after the group was
    /// created, and nothing of this API is called to associate them: the group electing
    /// `AccountGrouping.AutoAssociate` owes them a membership, which the service settles
    /// on its own.
    FamilyJoin(usize),
    /// `AssociateAccounts` names this many accounts of the family that the group does not
    /// hold.
    Associate(usize),
    /// `AssociateAccounts` names the account the group already holds, so the association
    /// it asks for already stands.
    Restate,
    /// `DisassociateAccounts` names the group's one plain member.
    Disassociate,
}

/// One row: the flag the group is created with, the write that follows, and what the
/// group reports afterwards.
struct Row {
    case: &'static str,
    /// `AccountGrouping.AutoAssociate` as the create carries it.
    auto: bool,
    write: Write,
    /// `Size` the group reports for the current billing period once the write is served.
    size_after: i64,
    /// Did the write change the membership — and so modify the group?
    modified: bool,
}

/// The table: rows differ along which writer records the membership, how many accounts it
/// moves, and whether it changes the membership at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one account joins the family and the electing group takes it in",
            auto: true,
            write: Write::FamilyJoin(1),
            size_after: 3,
            modified: true,
        },
        Row {
            case: "three accounts join the family and the electing group takes them in",
            auto: true,
            write: Write::FamilyJoin(3),
            size_after: 5,
            modified: true,
        },
        Row {
            case: "nobody joins the family while the group elects the flag",
            auto: true,
            write: Write::FamilyJoin(0),
            size_after: 2,
            modified: false,
        },
        Row {
            case: "an account joins the family while no group elects the flag",
            auto: false,
            write: Write::FamilyJoin(1),
            size_after: 2,
            modified: false,
        },
        Row {
            case: "AssociateAccounts brings one account in",
            auto: false,
            write: Write::Associate(1),
            size_after: 3,
            modified: true,
        },
        Row {
            case: "AssociateAccounts brings two accounts in",
            auto: false,
            write: Write::Associate(2),
            size_after: 4,
            modified: true,
        },
        Row {
            case: "AssociateAccounts restates a membership the group already holds",
            auto: false,
            write: Write::Restate,
            size_after: 2,
            modified: false,
        },
        Row {
            case: "DisassociateAccounts takes the plain member out",
            auto: false,
            write: Write::Disassociate,
            size_after: 1,
            modified: true,
        },
    ]
}

/// A live emulator holding only this service, with the emulated account designated the
/// organization's PAYER account — Billing Conductor's control plane is authorized for the
/// payer account alone, so this is the world in which these calls are reachable. The
/// engine is kept so a row can record the family's roster and backdate the group the wire
/// could only create now.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        engine
            .state::<BillingConductorState>()
            .lock()
            .payer_account_id = Some(::engine::emulator_account_id().to_string());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST a JSON body to one of this service's routes and answer the status plus the
    /// parsed response body.
    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!(
                "https://billingconductor.us-east-1.amazonaws.com{path}"
            ))
            .header("host", "billingconductor.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/billingconductor/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// `CreatePricingPlan`: the created plan's ARN — a billing group's computation
    /// preference must name a plan that exists.
    async fn create_plan(&self, case: &str, name: &str) -> String {
        let (status, body) = self.post(CREATE_PLAN_PATH, &json!({"Name": name})).await;
        assert_eq!(
            status, 200,
            "case {case}: setup CreatePricingPlan expected 200, got {status} with {body:?}"
        );
        body["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: no Arn in {body:?}"))
            .to_string()
    }

    /// `CreateBillingGroup` over [`PRIMARY`] and [`MEMBER`], carrying `auto` in
    /// `AccountGrouping.AutoAssociate`: the created group's ARN.
    async fn create_group(&self, case: &str, name: &str, plan: &str, auto: bool) -> String {
        let (status, body) = self
            .post(
                CREATE_GROUP_PATH,
                &json!({
                    "Name": name,
                    "PrimaryAccountId": PRIMARY,
                    "AccountGrouping": {
                        "LinkedAccountIds": [PRIMARY, MEMBER],
                        "AutoAssociate": auto,
                    },
                    "ComputationPreference": {"PricingPlanArn": plan},
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: setup CreateBillingGroup expected 200, got {status} with {body:?}"
        );
        body["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: no Arn in {body:?}"))
            .to_string()
    }

    /// Backdate `group`'s creation AND its only generation to `period`, as if the creating
    /// call had been made in that billing period: the world in which the write under test
    /// lands in a LATER period than the generation it displaces, which no request can ask
    /// for (a create happens now).
    fn created_in(&self, group: &str, period: &str) {
        let at = period_start_millis(period);
        let state = self.engine.state::<BillingConductorState>();
        let mut state = state.lock();
        let record = state
            .billing_groups
            .get_mut(group)
            .expect("setup created_in: the group was created above");
        record.creation_time_millis = at;
        record.last_modified_time_millis = at;
    }

    /// How many SUPERSEDED generations of `group` the store holds. Counted from the store
    /// because no read reports the size of that bounded history.
    fn superseded_generations(&self, group: &str) -> usize {
        let state = self.engine.state::<BillingConductorState>();
        let state = state.lock();
        state
            .billing_groups
            .get(group)
            .expect("superseded_generations: the group was created above")
            .superseded_versions
            .len()
    }

    /// The `BillingGroupListElement` `ListBillingGroups` reports for ONE group in `period`
    /// (`None` names no period at all).
    ///
    /// The read is payer-gated, so it is also the call in front of which the service
    /// settles the automatic associations the family's roster has made due — which is how
    /// a row that writes no request at all gets its membership written.
    async fn element_in(&self, case: &str, group: &str, period: Option<&str>) -> Value {
        let mut body = json!({"Filters": {"Arns": [group]}});
        if let Some(period) = period {
            body["BillingPeriod"] = json!(period);
        }
        let (status, answer) = self.post(LIST_GROUPS_PATH, &body).await;
        assert_eq!(
            status, 200,
            "case {case}: ListBillingGroups expected 200, got {status} with {answer:?}"
        );
        answer["BillingGroups"]
            .as_array()
            .and_then(|groups| groups.first())
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case}: the group existed then, so it is reported: {answer:?}")
            })
    }

    /// `LastModifiedTime` as the listing reports the group for `period`.
    async fn last_modified_in(&self, case: &str, group: &str, period: Option<&str>) -> i64 {
        let element = self.element_in(case, group, period).await;
        element["LastModifiedTime"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case}: no LastModifiedTime in {element:?}"))
    }
}

#[tokio::test]
async fn a_membership_write_modifies_the_group_whichever_writer_records_it() {
    let now = current_period();
    // One billing period back: the group is created there, so the write under test lands
    // in a later period and must freeze the generation it displaces.
    let before = shift_period(&now, -1);
    let generation_start = period_start_millis(&before);

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let em = Emulator::new();
        let name = format!("MembershipInstant{index}");

        // The accounts the family holds before the group is created: its own two, plus the
        // accounts a REQUESTED write will name — `AssociateAccounts` takes only accounts
        // the consolidated billing family already holds. The accounts a FAMILY JOIN brings
        // in are not here: joining the family is exactly what they do below.
        let mut family = vec![PRIMARY, MEMBER];
        if let Write::Associate(count) = row.write {
            family.extend(&NEWCOMERS[..count]);
        }
        record_billing_family(&em.engine, &family);

        // The plan the group computes with. This payer-gated call is also the first look
        // at the family, so every account above is one the store has OBSERVED: none of
        // them is newly added once the group comes to elect the flag.
        let plan = em.create_plan(case, &format!("{name}Plan")).await;
        let group = em.create_group(case, &name, &plan, row.auto).await;
        em.created_in(&group, &before);

        // The write under test.
        match row.write {
            Write::FamilyJoin(count) => {
                family.extend(&NEWCOMERS[..count]);
                record_billing_family(&em.engine, &family);
            }
            Write::Associate(count) => {
                let (status, body) = em
                    .post(
                        ASSOCIATE_PATH,
                        &json!({"Arn": group, "AccountIds": NEWCOMERS[..count]}),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case}: AssociateAccounts expected 200, got {status} with {body:?}"
                );
            }
            Write::Restate => {
                let (status, body) = em
                    .post(ASSOCIATE_PATH, &json!({"Arn": group, "AccountIds": [MEMBER]}))
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case}: AssociateAccounts expected 200, got {status} with {body:?}"
                );
            }
            Write::Disassociate => {
                let (status, body) = em
                    .post(
                        DISASSOCIATE_PATH,
                        &json!({"Arn": group, "AccountIds": [MEMBER]}),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case}: DisassociateAccounts expected 200, got {status} with {body:?}"
                );
            }
        }

        // The membership the write left, as the current period reports it. For a row whose
        // writer is the family roster, this very read is the call in front of which the
        // service settles the association it owed.
        let element = em.element_in(case, &group, None).await;
        assert_members(case, &element, &json!({"Size": row.size_after}));

        // `LastModifiedTime` and the generation history: a write that changed the
        // membership moved the instant into the period it was made in and froze the
        // generation it displaced; one that changed nothing left both where they were.
        let modified_now = em.last_modified_in(case, &group, None).await;
        let superseded = em.superseded_generations(&group);
        if row.modified {
            assert!(
                modified_now > generation_start,
                "case {case}: expected a membership write to move LastModifiedTime past \
                 {generation_start}, got {modified_now}"
            );
            assert_eq!(
                superseded, 1,
                "case {case}: expected the write to freeze the one generation it \
                 superseded, got {superseded} kept generations"
            );
            // The frozen generation answers for the period it was in force in, with the
            // instant it reported then — the reason moving the instant has to keep it.
            let earlier = format!("{case}, read at {before}");
            let element = em.element_in(&earlier, &group, Some(&before)).await;
            assert_members(
                &earlier,
                &element,
                &json!({"Name": name, "LastModifiedTime": generation_start}),
            );
        } else {
            assert_eq!(
                modified_now, generation_start,
                "case {case}: expected a call that changed no membership to leave \
                 LastModifiedTime at {generation_start}, got {modified_now}"
            );
            assert_eq!(
                superseded, 0,
                "case {case}: expected a call that changed no membership to open no \
                 generation, got {superseded} kept generations"
            );
        }

        // Reading again changes nothing: the settlement in front of every payer-gated
        // operation has no association left to owe, so a later caller sees the same
        // instant, the same history and the same size as the one before it.
        let again = format!("{case}, read again");
        let modified_again = em.last_modified_in(&again, &group, None).await;
        assert_eq!(
            modified_again, modified_now,
            "case {again}: expected a second read to report the same LastModifiedTime \
             {modified_now}, got {modified_again}"
        );
        let superseded_again = em.superseded_generations(&group);
        assert_eq!(
            superseded_again, superseded,
            "case {again}: expected a second read to leave {superseded} kept generations, \
             got {superseded_again}"
        );
        let element = em.element_in(&again, &group, None).await;
        assert_members(&again, &element, &json!({"Size": row.size_after}));
    }
}

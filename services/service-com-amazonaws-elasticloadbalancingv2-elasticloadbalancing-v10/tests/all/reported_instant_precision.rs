// SPDX-License-Identifier: CC0-1.0

//! The PRECISION this API reports an instant at, over the wire.
//!
//! The rule under test: **every timestamp member of an Elastic Load Balancing v2 response is
//! written as ISO 8601 UTC with exactly three fractional-second digits and the `Z` zone —
//! `YYYY-MM-DDTHH:MM:SS.mmmZ`, one width for every member, every operation and whatever
//! precision the clock that read the instant carried.** The INSTANT itself is the clock's and
//! is not asserted: no row compares it with a literal, only with the same instant as another
//! read of the same resource reports.
//!
//! The model declares no `@timestampFormat` on any of these members
//! (`smithy_query(query="shape",shape="LoadBalancer")`), so the rendering is the service's
//! own; a value carrying the clock's full precision — five, seven or nine fractional digits,
//! or none at all when the instant landed on a whole second — is a value no Elastic Load
//! Balancing response carries, and a client sorting, comparing or re-parsing the text reads
//! it as a different instant or rejects it.
//!
//! The rows span what the rule generalises over: the OPERATION the instant is reported by
//! (two load-balancer operations and two capacity-reservation ones, so the create path and
//! the describe path are each asserted), the MEMBER (`LoadBalancer$CreatedTime` and the
//! capacity reservation's `LastModifiedTime`) and the family of load balancer the record
//! belongs to (every value of `LoadBalancerTypeEnum`). The rendering of an instant of any
//! precision, including the ones a clock rarely produces, is pinned beside the renderer in
//! `src/service/reported_timestamps.rs`.
//!
//! The wire harness (`emulator`, `call`, `action`, `p`, `members`, `first_text`) comes from
//! `provisioning_loop`, and the request builder for a call addressed to one load balancer
//! from `load_balancer_network_capacity_and_policy`; nothing here restates either.

use std::sync::LazyLock;

use crate::load_balancer_network_capacity_and_policy::call_on;
use crate::provisioning_loop::{action, call, emulator, first_text, members, p, Reply};
use smithy_server_runtime::MultiServiceRouter;

/// The form every instant a response carries is written in: the date, the `T`, the time,
/// exactly three fractional-second digits and the UTC designator. Compiled once for the
/// suite rather than per row.
static MILLISECOND_FORM: LazyLock<::regex::Regex> = LazyLock::new(|| {
    ::regex::Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")
        .expect("the form is a valid expression")
});

/// Every family of load balancer the model names (`LoadBalancerTypeEnum`), so a rendering
/// that held for one family alone fails a row.
const FAMILIES: [&str; 3] = ["application", "network", "gateway"];

/// Assert `value` is an instant in the millisecond form, and answer it.
///
/// The text is also read back by the maintained date-time reader a client parses a response
/// with, so a row fails both when the WIDTH is wrong and when the text names no instant at
/// all.
fn assert_millisecond_instant(case: &str, member: &str, value: Option<String>) -> String {
    let text = value
        .unwrap_or_else(|| panic!("case {case:?}: the response reports no {member} at all"));
    assert!(
        MILLISECOND_FORM.is_match(&text),
        "case {case:?}: expected {member} as an ISO 8601 UTC instant with exactly three \
         fractional-second digits, got {text:?}"
    );
    assert!(
        ::aws_smithy_types::DateTime::from_str(
            &text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok(),
        "case {case:?}: expected {member} to name an instant a date-time reader takes, got \
         {text:?}"
    );
    text
}

/// Create one load balancer of `family` under `name`, and answer the whole reply.
///
/// Built here rather than taken from the shared creator (`load_balancer_attributes`'s
/// `create_load_balancer`), which answers the ARN alone: the instant the CREATE reports is
/// half of what is under test, so this suite needs the create's own body.
///
/// Two subnets, which every family can be placed in — an Application Load Balancer needs at
/// least two — so the placement is never what a row turns on.
async fn create(router: &MultiServiceRouter, name: &str, family: &str) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", family));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    call(router, &form).await
}

/// What `DescribeLoadBalancers` answers for the load balancer called `name`.
async fn describe(router: &MultiServiceRouter, name: &str) -> Reply {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("Names.member.1", name));
    call(router, &form).await
}

/// The `CreatedTime` of the one load balancer `reply` reports, read out of the list member
/// rather than off the response root — which is where both operations carry it.
fn created_time(case: &str, reply: &Reply) -> Option<String> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let reported = members(&reply.body, "LoadBalancers")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no load balancer in {}", reply.body));
    first_text(&reported, "CreatedTime")
}

/// `LoadBalancer$CreatedTime` is reported in the millisecond form by the create that minted
/// the load balancer and by a later read of it, and the two report the same instant.
#[tokio::test]
async fn a_load_balancers_creation_instant_is_reported_in_milliseconds() {
    let (router, _engine) = emulator();

    for family in FAMILIES {
        let name = format!("created-time-{family}");
        let case = format!("a {family} load balancer");

        let created = create(&router, &name, family).await;
        let on_create = assert_millisecond_instant(
            &format!("{case}, as the create reports it"),
            "CreatedTime",
            created_time(&case, &created),
        );

        let described = describe(&router, &name).await;
        let on_read = assert_millisecond_instant(
            &format!("{case}, as a later read reports it"),
            "CreatedTime",
            created_time(&case, &described),
        );

        assert_eq!(
            on_create, on_read,
            "case {case:?}: the create and the read must report one instant, got {on_create:?} \
             and {on_read:?}"
        );
    }
}

/// The capacity reservation's `LastModifiedTime` — the other instant this API reports, off
/// another pair of operations — is written in the same form: the write that recorded it and
/// the read that reports it afterwards both carry it that way.
#[tokio::test]
async fn a_capacity_reservation_write_is_reported_in_milliseconds() {
    let (router, _engine) = emulator();

    for family in FAMILIES {
        let name = format!("reservation-time-{family}");
        let case = format!("a {family} load balancer");
        let created = create(&router, &name, family).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from the create, got {} body {}",
            created.status, created.body
        );
        let arn = created.text("LoadBalancerArn").unwrap_or_else(|| {
            panic!("case {case:?}: no LoadBalancerArn in {}", created.body)
        });

        // A RESET is the capacity-reservation write this account is entitled to make
        // (`all/capacity_reservation.rs` pins which writes are served), and it records the
        // instant it happened — which is the member under test here.
        let written = call_on(
            &router,
            "ModifyCapacityReservation",
            &arn,
            &[("ResetCapacityReservation", "true")],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected 200 from the reset, got {} body {}",
            written.status, written.body
        );
        let on_write = assert_millisecond_instant(
            &format!("{case}, as the write reports it"),
            "LastModifiedTime",
            written.text("LastModifiedTime"),
        );

        let read = call_on(&router, "DescribeCapacityReservation", &arn, &[]).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from the read, got {} body {}",
            read.status, read.body
        );
        let on_read = assert_millisecond_instant(
            &format!("{case}, as a later read reports it"),
            "LastModifiedTime",
            read.text("LastModifiedTime"),
        );

        assert_eq!(
            on_write, on_read,
            "case {case:?}: the write and the read must report one instant, got {on_write:?} \
             and {on_read:?}"
        );
    }
}

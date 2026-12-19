// SPDX-License-Identifier: CC0-1.0

//! What a client that holds nothing but `LoadBalancer$DNSName` is answered with ACROSS a cutover:
//! the listener's `forward` moved, all at once, from the target group one revision's workload is
//! registered in to the group the other's is.
//!
//! The rule under test: **the value a load balancer publishes as its `DNSName` is an authority of
//! this emulator a client dials as it stands — never a NAME only this emulator's own resolvers
//! answer, and never such a name with the socket's port written into it — and what answers there
//! is whatever the listener's default action names AT THAT MOMENT: a call that moves the action
//! from one target group to another changes which registered workload's own bytes the SAME
//! published address serves, and changes the published address not at all.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`): it is the ONE value a
//! client is handed, and what a client does with it is open a connection and send its request, so
//! a host nothing outside this process resolves leaves every effect of a cutover unreadable —
//! a promotion and a stalled one answer a client alike, which is to say not at all.
//! `ModifyListener` "replaces the specified properties of the specified listener. Any properties
//! that you do not specify remain unchanged", and an action's `TargetGroupArn` is the group to
//! "route to a single target group" while `ForwardConfig` is "information for creating an action
//! that distributes requests among multiple target groups" whose `TargetGroupTuple$Weight` is "the
//! weight. The range is 0 to 999" — so a client shifts all of the traffic at once either by
//! replacing the group the action names or by giving the whole weight to the other group of a
//! pair. `TargetGroup$TargetType` `ip` means "targets are specified by IP address" and
//! `TargetDescription$Port` is "the port on which the target is listening", so what the forward
//! reaches is the server listening at that `address:port` and the answer a client reads is that
//! server's own.
//!
//! What this suite adds beside its siblings. `load_balancer_dns_name_form`,
//! `published_dns_name_is_a_host_name` and `a_published_address_is_no_resolvable_name` pin the FORM
//! of the published value; `published_dns_name_is_dialled_as_it_stands` and
//! `published_address_by_family_and_scheme` dial it for a listener's own `fixed-response`;
//! `published_address_forwards_to_an_ip_target` dials it for ONE `ip` registration;
//! `weighted_forward_and_target_group_stickiness` drives the WEIGHTING rule itself — which group
//! of a weighted `forward` answers, at every weighting the model admits — so the weighted rows
//! here table the cutover and not the weighting; and
//! `published_address_outlives_a_configuration_change` re-reads and re-dials it across the calls
//! that change the LOAD BALANCER. What none of them holds is the change a client makes to the
//! LISTENER in front of two registered workloads: the published address read, dialled and read
//! again while the action behind it moves from one group to the other, which is the only way a
//! client of this emulator can observe that traffic moved at all.
//!
//! The rows differ along what the rule generalises over: the FORM the cutover is written in (the
//! action's single `TargetGroupArn` replaced, and a two-group `ForwardConfig` whose whole weight
//! moves), the DIRECTION of the move (onto the second workload's group, and back onto the first's),
//! the `Port` the listener declares — which the published authority does not carry, since the core
//! assigns the port of the socket it opened — and the document the client asks for. Each row is
//! judged on the bytes of the workload the group it names is registered against, so a cutover that
//! moved nothing fails its row with the other workload's document.
//!
//! The deployment seams are this crate's own: the wire harness (`provisioning_loop`), the workload
//! interface and the `ip` target group (`alb_data_plane`), the servers a workload of this emulator
//! is listening with (`service_common::served_http_addresses`), the wait for a registration's own
//! checks and the reading of a published value
//! (`published_address_forwards_to_an_ip_target`), and the one raw exchange on a published address
//! (`alb_lambda_target_published_address::exchange`). Nothing here restates them, nothing is timed
//! by the wall clock — the clock-owed moves are placed and every wait looks for its CONDITION under
//! one generous deadline — and no assertion is made on elapsed time.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ::service_common::served_http_addresses::{
    AddressAnswer, ServedAddressHandle, ServedAddresses, ServesHttp,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    body_of, described_dns_name, ip_target_group, seed_workload_interface, settle,
    WORKLOAD_ADDRESS, WORKLOAD_VPC,
};
use crate::alb_lambda_target_published_address::exchange;
use crate::provisioning_loop::{action, call, emulator, first_text, members, p};
use crate::load_balancer_dns_name_form::published_port;
use crate::published_address_forwards_to_an_ip_target::{
    healthy, is_an_address_of_this_emulator,
};

/// The marker every document below carries, so an answer anything but a registered workload
/// produced fails its row.
const MARKER: &str = "SERVED-BY";

/// The media type the workloads answer with.
const TEXT: &str = "text/plain";

/// The status a workload answers a document it holds with.
const SERVED: u16 = 200;

/// The status the LOAD BALANCER answers for a target it could not establish a connection to, and
/// the one it answers when the group an action names holds no healthy target — neither of which a
/// row whose registrations are healthy may be answered with. Named so a row's message says what
/// the status it got would have meant.
const UNREACHABLE: u16 = 502;
const NO_HEALTHY_TARGET: u16 = 503;

/// The documents the rows ask for: the root of what a workload serves and one deeper inside it.
const ROOT_PATH: &str = "/";
const DEEP_PATH: &str = "/pages/deep.html";

/// The whole weight, and none of it — the two ends of a shift written as weights, inside the range
/// `TargetGroupTuple$Weight` publishes ("the range is 0 to 999").
const ALL_OF_IT: i32 = 100;
const NONE_OF_IT: i32 = 0;

/// WHICH of the two revisions of a workload a request reached.
///
/// Both are servers of the SAME address — the one interface the account holds below — listening on
/// ports of their own, and each target group registers one of those ports: the port in the document
/// that comes back is therefore which group the forward chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Revision {
    /// The revision the listener is created in front of.
    Original,
    /// The revision installed beside it, which a cutover moves the traffic to.
    Replacement,
}

impl Revision {
    /// The label this revision's own server writes into every document it serves.
    fn label(self) -> &'static str {
        match self {
            Self::Original => "the-original-revision",
            Self::Replacement => "the-replacement-revision",
        }
    }

    /// The port this revision's server is listening on, which is the port the target group it is
    /// registered in receives traffic on.
    fn port(self) -> i32 {
        match self {
            Self::Original => 80,
            Self::Replacement => 8081,
        }
    }

    /// The other revision: the one a request that reached this group did NOT reach.
    fn other(self) -> Self {
        match self {
            Self::Original => Self::Replacement,
            Self::Replacement => Self::Original,
        }
    }

    /// The document this revision's server answers `path` with.
    fn document(self, path: &str) -> String {
        format!("{MARKER} {} {} GET {path}", self.label(), self.port())
    }
}

/// The server ONE revision's workload is listening with: every document it serves names the
/// revision and the port it was reached on, so an answer carries which group the forward chose.
#[derive(Debug)]
struct Workload {
    revision: Revision,
}

impl ServesHttp for Workload {
    fn serve(&self, method: &str, path: &str) -> Option<AddressAnswer> {
        Some(AddressAnswer {
            status: SERVED,
            content_type: Some(TEXT.to_string()),
            body: format!(
                "{MARKER} {} {} {method} {path}",
                self.revision.label(),
                self.revision.port()
            )
            .into_bytes(),
        })
    }
}

/// One row: the load balancer and the two target groups it stands up, the listener it answers on,
/// the FORM the cutover is written in, the revision served before it and the one served after it,
/// and the document the client asks for.
struct Row {
    case: &'static str,
    /// The `Name` the load balancer is created with.
    name: &'static str,
    /// The `Name` of the target group each revision is registered in.
    original_group: &'static str,
    replacement_group: &'static str,
    /// The `Port` the listener declares, which the published authority does not carry.
    listener_port: &'static str,
    /// Whether the action names its target groups through a weighted `ForwardConfig` rather than
    /// through the single `TargetGroupArn`.
    weighted: bool,
    /// The revision the listener serves when it is created, and the one it serves after the
    /// cutover.
    before: Revision,
    after: Revision,
    path: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the single target group of the action, replaced by the replacement revision's",
        name: "cut-one-to-new",
        original_group: "cut-one-to-new-a",
        replacement_group: "cut-one-to-new-b",
        listener_port: "80",
        weighted: false,
        before: Revision::Original,
        after: Revision::Replacement,
        path: ROOT_PATH,
    },
    Row {
        case: "a weighted forward whose whole weight moves to the replacement revision's group",
        name: "cut-weighted-to-new",
        original_group: "cut-weighted-to-new-a",
        replacement_group: "cut-weighted-to-new-b",
        listener_port: "8080",
        weighted: true,
        before: Revision::Original,
        after: Revision::Replacement,
        path: DEEP_PATH,
    },
    Row {
        case: "the single target group of the action, moved back to the original revision's",
        name: "cut-one-back",
        original_group: "cut-one-back-a",
        replacement_group: "cut-one-back-b",
        listener_port: "9000",
        weighted: false,
        before: Revision::Replacement,
        after: Revision::Original,
        path: DEEP_PATH,
    },
    Row {
        case: "a weighted forward whose whole weight moves back to the original revision's group",
        name: "cut-weighted-back",
        original_group: "cut-weighted-back-a",
        replacement_group: "cut-weighted-back-b",
        listener_port: "1234",
        weighted: true,
        before: Revision::Replacement,
        after: Revision::Original,
        path: ROOT_PATH,
    },
];

/// What one row stands up: the load balancer, the value it published, its listener, and the target
/// group each revision is registered in.
struct Deployed {
    load_balancer_arn: String,
    published: String,
    listener_arn: String,
    original_group: String,
    replacement_group: String,
}

impl Deployed {
    /// The ARN of the target group `revision` is registered in.
    fn group_of(&self, revision: Revision) -> &str {
        match revision {
            Revision::Original => &self.original_group,
            Revision::Replacement => &self.replacement_group,
        }
    }
}

/// Create the load balancer `row` asks for, and answer its ARN beside the `DNSName` the create
/// published.
async fn load_balancer(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    (arn, published)
}

/// Register [`WORKLOAD_ADDRESS`] with the target group `arn` names, on the port `revision`'s own
/// server is listening on — "the port on which the target is listening".
async fn register(router: &MultiServiceRouter, case: &str, arn: &str, revision: Revision) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", WORKLOAD_ADDRESS));
    form.push(p("Targets.member.1.Port", &revision.port().to_string()));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// The fields of the `forward` action that serves `serving`, written in the FORM `row` asks for:
/// the single `TargetGroupArn` of the group to route to, or a `ForwardConfig` naming BOTH groups
/// with the whole weight on the one serving.
fn forward_fields(row: &Row, deployed: &Deployed, serving: Revision) -> Vec<(String, String)> {
    let prefix = "DefaultActions.member.1.";
    let mut form = vec![p(&format!("{prefix}Type"), "forward")];
    if !row.weighted {
        form.push(p(
            &format!("{prefix}TargetGroupArn"),
            deployed.group_of(serving),
        ));
        return form;
    }
    for (at, revision) in [Revision::Original, Revision::Replacement]
        .into_iter()
        .enumerate()
    {
        let member = at + 1;
        form.push(p(
            &format!("{prefix}ForwardConfig.TargetGroups.member.{member}.TargetGroupArn"),
            deployed.group_of(revision),
        ));
        form.push(p(
            &format!("{prefix}ForwardConfig.TargetGroups.member.{member}.Weight"),
            &weight_for(revision, serving).to_string(),
        ));
    }
    form
}

/// The weight the group of `revision` carries while `serving` is the revision the traffic goes
/// to: all of it for that group and none of it for the other.
fn weight_for(revision: Revision, serving: Revision) -> i32 {
    match revision == serving {
        true => ALL_OF_IT,
        false => NONE_OF_IT,
    }
}

/// Create the listener `row` declares, whose DEFAULT action forwards to the revision it serves
/// before the cutover, and answer its ARN.
async fn listener(router: &MultiServiceRouter, row: &Row, deployed: &Deployed) -> String {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &deployed.load_balancer_arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", row.listener_port));
    form.extend(forward_fields(row, deployed, row.before));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateListener, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("case {:?}: no ListenerArn in {}", row.case, reply.body))
}

/// Move the listener's default action onto the group of `serving`, all at once, the way a client
/// shifts production traffic.
async fn cut_over(router: &MultiServiceRouter, row: &Row, deployed: &Deployed, serving: Revision) {
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", &deployed.listener_arn));
    form.extend(forward_fields(row, deployed, serving));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from ModifyListener, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// The listener `arn` names, as a client reads it back.
async fn described_listener(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let mut form = action("DescribeListeners");
    form.push(p("ListenerArns.member.1", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeListeners, got {} body {}",
        reply.status, reply.body
    );
    reply.body
}

/// Assert that the listener a client reads back names the group of `serving` as what its default
/// action forwards to, in the form `row` wrote it.
async fn assert_listener_forwards_to(
    router: &MultiServiceRouter,
    row: &Row,
    deployed: &Deployed,
    stage: &str,
    serving: Revision,
) {
    let case = row.case;
    let body = described_listener(router, case, &deployed.listener_arn).await;
    let actions = members(&body, "DefaultActions");
    assert_eq!(
        actions.len(),
        1,
        "case {case:?} ({stage}): expected the one default action the listener was given, got \
         {actions:?}"
    );
    let performed = &actions[0];
    assert_eq!(
        first_text(performed, "Type").as_deref(),
        Some("forward"),
        "case {case:?} ({stage}): expected a forward action, got {performed:?}"
    );
    if !row.weighted {
        assert!(
            performed.contains(deployed.group_of(serving)),
            "case {case:?} ({stage}): expected the action to name the group of {:?}, got \
             {performed:?}",
            serving.label()
        );
        assert!(
            !performed.contains(deployed.group_of(serving.other())),
            "case {case:?} ({stage}): expected the group of {:?} to be named nowhere in the \
             action, got {performed:?}",
            serving.other().label()
        );
        return;
    }
    // The weighted form names BOTH groups: what moves is which of them carries the weight.
    let reported: Vec<(String, String)> = members(performed, "TargetGroups")
        .iter()
        .map(|tuple| {
            (
                first_text(tuple, "TargetGroupArn").unwrap_or_default(),
                first_text(tuple, "Weight").unwrap_or_default(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = [Revision::Original, Revision::Replacement]
        .into_iter()
        .map(|revision| {
            (
                deployed.group_of(revision).to_string(),
                weight_for(revision, serving).to_string(),
            )
        })
        .collect();
    assert_eq!(
        reported, expected,
        "case {case:?} ({stage}): expected the whole weight on the group of {:?}, got \
         {reported:?}",
        serving.label()
    );
}

/// Dial the published address and assert the document that comes back is the one the server of
/// `serving` is listening with — the only externally observable statement of WHICH group the
/// listener forwards to.
async fn assert_served_by(row: &Row, deployed: &Deployed, stage: &str, serving: Revision) {
    let case = row.case;
    let answered = exchange(case, &deployed.published, row.path).await;
    assert_eq!(
        answered.status, SERVED,
        "case {case:?} ({stage}): expected the workload's own HTTP {SERVED} from the published \
         address, got {} in {:?} (a {UNREACHABLE} would be the load balancer's answer for a target \
         it could not connect to and a {NO_HEALTHY_TARGET} its answer for a group holding none, \
         neither of which a healthy registration may earn)",
        answered.status, answered.raw
    );
    let body = body_of(case, &answered.raw);
    assert_eq!(
        body,
        serving.document(row.path),
        "case {case:?} ({stage}): expected the document of the server {:?} is listening with on \
         {}, got {body:?}",
        serving.label(),
        serving.port()
    );
    assert!(
        !body.contains(serving.other().label()),
        "case {case:?} ({stage}): expected nothing of {:?} in the answer, got {body:?}",
        serving.other().label()
    );
}

/// RULE: see the module docs — the published address is an address of this emulator, what answers
/// there is the workload registered in the group the listener's default action names at that
/// moment, and a cutover of that action moves the answer without moving the address.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_serves_whichever_group_the_cutover_left_the_action_naming() {
    let (router, engine) = emulator();
    // The address both revisions' servers listen at belongs to an interface of the account, so a
    // registration of it is one this emulator holds something behind.
    seed_workload_interface(&engine);

    // The two revisions' own servers, listening for the whole run on the ports their groups
    // receive traffic on: published where the service that RUNS a workload publishes one, before
    // anything is dialled.
    let addresses = ServedAddresses::of(&*engine).expect("the shared engine vends the records");
    let _listening: Vec<ServedAddressHandle> = [Revision::Original, Revision::Replacement]
        .into_iter()
        .map(|revision| {
            addresses.publish(
                WORKLOAD_ADDRESS,
                revision.port(),
                Arc::new(Workload { revision }),
            )
        })
        .collect();

    // Every row's topology is stood up before anything is dialled, so each published address is
    // dialled with the other rows' load balancers live beside it and can answer for no other one.
    let mut deployed: Vec<Deployed> = Vec::new();
    for row in ROWS {
        let (load_balancer_arn, published) = load_balancer(&router, row).await;
        let original_group = ip_target_group(&router, row.original_group, WORKLOAD_VPC).await;
        let replacement_group = ip_target_group(&router, row.replacement_group, WORKLOAD_VPC).await;
        register(&router, row.case, &original_group, Revision::Original).await;
        register(&router, row.case, &replacement_group, Revision::Replacement).await;
        let mut stood_up = Deployed {
            load_balancer_arn,
            published,
            listener_arn: String::new(),
            original_group,
            replacement_group,
        };
        stood_up.listener_arn = listener(&router, row, &stood_up).await;
        // The move to `active` the clock owes the load balancer: placed rather than slept for.
        settle(
            &engine,
            &stood_up.load_balancer_arn,
            SystemTime::now() - Duration::from_secs(1),
        );
        deployed.push(stood_up);
    }

    for (row, stood_up) in ROWS.iter().zip(deployed.iter()) {
        let case = row.case;
        // The ONE value a client is handed: the create's and a later read's agree on it, and it is
        // an address of this emulator rather than a name only this emulator resolves.
        let reported = described_dns_name(&router, case, &stood_up.load_balancer_arn).await;
        assert_eq!(
            &reported, &stood_up.published,
            "case {case:?}: the create and a later read must publish one value, got {:?} then \
             {reported:?}",
            stood_up.published
        );
        is_an_address_of_this_emulator(case, &engine, &stood_up.published);
        // And the port it carries is the SOCKET's, the one the core assigned when it opened this
        // load balancer's address — never the `Port` the listener declares, which is the port a
        // request is addressed to in a real network and no part of the address this emulator
        // serves the load balancer at.
        assert_ne!(
            published_port(&stood_up.published).to_string(),
            row.listener_port,
            "case {case:?}: expected the port of the socket the core opened, got the listener's \
             own {:?} in {:?}",
            row.listener_port,
            stood_up.published
        );

        // The registration behind the group the action names is one the load balancer's own
        // checks found healthy, so which group answers is the ACTION's doing and not a verdict
        // about a target. A group no action names receives no traffic from the load balancer and
        // its registration is reported `unused` rather than checked, so the wait is for the group
        // the listener is in front of right now.
        healthy(&router, &engine, case, stood_up.group_of(row.before)).await;

        // Before the cutover: the group the listener was created in front of answers.
        assert_listener_forwards_to(&router, row, stood_up, "before the cutover", row.before).await;
        assert_served_by(row, stood_up, "before the cutover", row.before).await;

        // The cutover itself, written in the form this row asks for.
        cut_over(&router, row, stood_up, row.after).await;
        assert_listener_forwards_to(&router, row, stood_up, "after the cutover", row.after).await;
        // The group the action now names is one the load balancer checks and finds healthy: the
        // registration it has held since before the cutover is the one the traffic now reaches.
        healthy(&router, &engine, case, stood_up.group_of(row.after)).await;

        // After it: the SAME published address, unmoved by the change, now answers with the other
        // workload's own document.
        let after = described_dns_name(&router, case, &stood_up.load_balancer_arn).await;
        assert_eq!(
            &after, &stood_up.published,
            "case {case:?}: a cutover moves no published address, got {:?} then {after:?}",
            stood_up.published
        );
        is_an_address_of_this_emulator(case, &engine, &stood_up.published);
        assert_served_by(row, stood_up, "after the cutover", row.after).await;
    }
}

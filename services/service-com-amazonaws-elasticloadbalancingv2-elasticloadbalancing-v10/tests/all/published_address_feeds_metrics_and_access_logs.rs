// SPDX-License-Identifier: CC0-1.0

//! What a client that does EXACTLY what the contract tells it to do — read `DNSName`, dial it,
//! send its request — can then OBSERVE about the load balancer that answered it.
//!
//! The rule under test: **the value a load balancer publishes as `LoadBalancer$DNSName` is the
//! ONE address a client is handed, so it is an address this emulator answers at AS IT STANDS —
//! every read of the load balancer reports the same value, a connection opened to it is accepted
//! and the request written on it is answered by that load balancer's listener — and the traffic
//! that address carries is metered into that family's own CloudWatch namespace and delivered to
//! the access-log destination the load balancer's attributes name, so the two observability
//! planes describe THE SAME request: the end that produced the answer decides both the series the
//! request feeds and the `target_status_code` / `target_group_arn` / `actions_executed` fields of
//! its record.**
//!
//! Grounded in the model and in the published metric and log formats: `LoadBalancer$DNSName` is
//! "the public DNS name of the load balancer" (`smithy_query(query="shape",shape="LoadBalancer")`),
//! `LoadBalancerAttribute$Key` states the destination — "`access_logs.s3.enabled` - Indicates
//! whether access logs are enabled", "`access_logs.s3.bucket` - The name of the S3 bucket for the
//! access logs", "`access_logs.s3.prefix` - The prefix for the location in the S3 bucket for the
//! access logs" — the series names, their dimensions and their reporting criteria ("there is a
//! non-zero value", and `RequestCount`'s own "this metric is only incremented for requests where
//! the load balancer node was able to choose a target") are Elastic Load Balancing's published
//! CloudWatch metrics for the Application Load Balancer family, and the record's field order is
//! that family's documented access-log format (read here through
//! [`crate::alb_lambda_target_access_log`], the crate's one indexing of those fields).
//!
//! What this suite drives that its siblings do not: those pin ONE plane each — the series a mix
//! of traffic leaves (`alb_generated_replies_are_not_target_traffic`,
//! `alb_target_metric_rate_alarms`) or the record one request earns
//! (`alb_lambda_target_access_log`) — and the first of them dispatches its traffic into the
//! router by the published name. Here ONE request at a time is written on a REAL connection to the
//! published authority, and BOTH planes are read back about it through their owners' own APIs
//! (CloudWatch's `GetMetricStatistics`, Amazon S3's `ListObjectsV2` + `GetObject`) on the shared
//! engine, so a published value a client cannot reach — and a request that reaches the load
//! balancer but is observable in neither plane — fails a row.
//!
//! The rows differ along what the rule generalises over: which END produced the answer (the
//! listener's default action, a rule's action, the chosen target), the terminating ACTION that
//! produced it (`fixed-response`, `forward`) and the status CLASS the request ended in (a client
//! error and a success the load balancer generated, a success and a server error the target
//! returned) — so no row's expectation can be met by keying on a status, and the server error a
//! TARGET returned is seen to feed the target class series and not the load balancer's own.
//!
//! The server behind the registered target is published where the service that RUNS a workload
//! publishes one (`service_common::served_http_addresses`), which is the seam the load balancer
//! resolves a registration through; the clock-owed moves (the load balancer's to `active`, the
//! registration's to `healthy`) are placed in the store or polled for rather than slept through.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ::service_common::served_http_addresses::{AddressAnswer, ServedAddresses, ServesHttp};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    add_rule, create_listener, create_load_balancer, described_dns_name, fixed_response,
    forward_to, health_reaching, ip_target_group, path_pattern, register_address,
    seed_workload_interface, settle, WORKLOAD_ADDRESS, WORKLOAD_VPC,
};
use crate::alb_lambda_target_access_log::{
    fields, log_bucket, record_of, ABSENT, ACTIONS_FIELD, BUCKET_ATTRIBUTE, ELB_FIELD,
    ELB_STATUS_FIELD, ENABLED_ATTRIBUTE, PREFIX_ATTRIBUTE, REQUEST_FIELD, TARGET_GROUP_FIELD,
    TARGET_STATUS_FIELD, TYPE_FIELD,
};
use crate::alb_lambda_target_published_address::exchange;
use crate::alb_target_metric_rate_alarms::{
    load_balancer_dimension, now_secs, statistic, target_group_dimension, APPLICATION_NAMESPACE,
    LOAD_BALANCER_DIMENSION, PERIOD, TARGET_GROUP_DIMENSION, TOLERANCE,
};
use crate::load_balancer_dns_name_form::{is_reachable_authority, published_host_and_port};
use crate::provisioning_loop::{action, call, p};

/// The load balancer, the `ip` target group its one `forward` rule reaches, and the bucket and
/// prefix its attributes send the access log to.
const LOAD_BALANCER: &str = "alb-observed-published";
const TARGET_GROUP: &str = "alb-observed-served";
const LOG_BUCKET: &str = "elbv2-observed-access-logs";
const LOG_PREFIX: &str = "observed";

/// The port the registration receives traffic on, which is the port the workload's server is
/// published at, and the port the listener answers on — the one the record's request line
/// carries, since that line names the authority the client addressed on the LISTENER's port.
const TARGET_PORT: i32 = 80;
const LISTENER_PORT: u16 = 80;

/// The paths the rows ask for: one no rule matches (the listener's DEFAULT action answers it),
/// one a rule answers itself, and two the chosen target answers — the warm-up a client makes
/// before it reads anything back, and one the workload fails.
const UNMATCHED_PATH: &str = "/nothing-matches-this";
const GENERATED_OK_PATH: &str = "/generated/ok";
const SERVED_HEALTH_PATH: &str = "/served/health";
const SERVED_BROKEN_PATH: &str = "/served/broken";

/// The pattern the one `forward` rule matches on, and the body the one `fixed-response` rule
/// answers with.
const SERVED_PATTERN: &str = "/served/*";
const GENERATED_BODY: &str = "answered-by-the-load-balancer-itself";

/// How the workload's own server answers: the LAST segment of the path asks for the status, and
/// anything else — the `/` of the load balancer's health check among it — is a success, so the
/// registration is one the load balancer sends requests to.
const BROKEN_SEGMENT: &str = "broken";

/// The entry type an HTTP listener's records carry, which is that listener's protocol
/// lower-cased.
const HTTP_ENTRY: &str = "http";

/// The two terminating actions the rows reach, as the record names the action performed.
const FIXED_RESPONSE_ACTION: &str = "fixed-response";
const FORWARD_ACTION: &str = "forward";

/// The server the workload behind the registered address listens with, published exactly where
/// the service running such a workload publishes one.
#[derive(Debug)]
struct Workload;

impl ServesHttp for Workload {
    fn serve(&self, _method: &str, path: &str) -> Option<AddressAnswer> {
        let status = match path.rsplit('/').next().unwrap_or_default() {
            BROKEN_SEGMENT => 500,
            _ => 200,
        };
        Some(AddressAnswer {
            status,
            content_type: Some("text/plain".to_string()),
            body: format!("served-by-the-workload-with-{status}").into_bytes(),
        })
    }
}

/// Which resource a series is read ABOUT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// The load balancer alone, which is what a count of what IT carried is keyed by.
    LoadBalancer,
    /// The target group the `forward` rule reaches, as the `TargetGroup` + `LoadBalancer` pair.
    Group,
}

/// Every series this suite watches across every row: the request counter under both identities,
/// the two target classes the workload reaches, the two load-balancer classes a generated answer
/// could reach, and the counter of the action that generates one.
///
/// Watching them ALL on EVERY row is the point: a row states which of them its one request adds
/// to, and every other one must not move, so a count attributed to the wrong end, the wrong class
/// or the wrong group fails the row it was attributed on.
const WATCHED: &[(&str, About)] = &[
    ("RequestCount", About::LoadBalancer),
    ("RequestCount", About::Group),
    ("HTTPCode_Target_2XX_Count", About::Group),
    ("HTTPCode_Target_5XX_Count", About::Group),
    ("HTTPCode_ELB_4XX_Count", About::LoadBalancer),
    ("HTTPCode_ELB_5XX_Count", About::LoadBalancer),
    ("HTTP_Fixed_Response_Count", About::LoadBalancer),
];

/// One row: the request a client writes on the published address, the answer it must get, the
/// series that one request must add to, and the record fields that say which end produced it.
struct Row {
    case: &'static str,
    path: &'static str,
    /// The status the client is answered with, which is also the record's `elb_status_code`.
    status: u16,
    /// The record's `target_status_code`: the status a TARGET answered, and the absent marker
    /// for an answer the load balancer generated itself.
    target_status: &'static str,
    /// Whether the record names the target group — which only a request forwarded to one does.
    forwarded: bool,
    /// The record's `actions_executed`.
    actions: &'static str,
    /// The series this one request adds ONE to; every other watched series must not move.
    counted: &'static [(&'static str, About)],
}

/// The rows, in the order they are driven: both ends of the load balancer, two classes each.
const ROWS: &[Row] = &[
    Row {
        case: "a path no rule matches, answered by the listener's own default action",
        path: UNMATCHED_PATH,
        status: 404,
        target_status: ABSENT,
        forwarded: false,
        actions: FIXED_RESPONSE_ACTION,
        counted: &[
            ("HTTPCode_ELB_4XX_Count", About::LoadBalancer),
            ("HTTP_Fixed_Response_Count", About::LoadBalancer),
        ],
    },
    Row {
        case: "a success the load balancer generated itself, from a rule's fixed response",
        path: GENERATED_OK_PATH,
        status: 200,
        target_status: ABSENT,
        forwarded: false,
        actions: FIXED_RESPONSE_ACTION,
        counted: &[("HTTP_Fixed_Response_Count", About::LoadBalancer)],
    },
    Row {
        case: "the warm-up a client makes, forwarded to the chosen target that answers it",
        path: SERVED_HEALTH_PATH,
        status: 200,
        target_status: "200",
        forwarded: true,
        actions: FORWARD_ACTION,
        counted: &[
            ("RequestCount", About::LoadBalancer),
            ("RequestCount", About::Group),
            ("HTTPCode_Target_2XX_Count", About::Group),
        ],
    },
    Row {
        case: "a server error the TARGET returned, which is no status the load balancer generated",
        path: SERVED_BROKEN_PATH,
        status: 500,
        target_status: "500",
        forwarded: true,
        actions: FORWARD_ACTION,
        counted: &[
            ("RequestCount", About::LoadBalancer),
            ("RequestCount", About::Group),
            ("HTTPCode_Target_5XX_Count", About::Group),
        ],
    },
];

/// This service, CloudWatch and Amazon S3 over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them: the metric store the load balancer publishes into is the store CloudWatch's own
/// readers answer from, and the bucket the access log is delivered into is the bucket Amazon S3's
/// own readers serve.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// The `Dimensions` list each identity is read under, resolved once the resources exist.
#[derive(Debug)]
struct Keys {
    load_balancer: Value,
    group: Value,
}

impl Keys {
    /// The dimensions a read about `about` carries.
    fn of(&self, about: About) -> Value {
        match about {
            About::LoadBalancer => self.load_balancer.clone(),
            About::Group => self.group.clone(),
        }
    }
}

/// The `Sum` every watched series holds right now, in [`WATCHED`]'s order, read back through
/// CloudWatch's own `GetMetricStatistics` over a window wide enough that no datapoint of this
/// run can fall outside it.
async fn watched_sums(router: &MultiServiceRouter, keys: &Keys, start: f64) -> Vec<f64> {
    let end = now_secs() + 2.0 * PERIOD;
    let mut sums = Vec::with_capacity(WATCHED.len());
    for (metric, about) in WATCHED {
        let (total, _points) = statistic(router, metric, &keys.of(*about), start, end).await;
        sums.push(total);
    }
    sums
}

/// RULE: see the module docs — the published address is dialled as it stands, the load balancer
/// answers the request written on it, and that one request is observable in BOTH planes, each
/// naming the end that produced the answer.
#[tokio::test]
async fn one_request_on_the_published_address_is_observable_in_both_planes() {
    let (router, engine) = emulator();
    seed_workload_interface(&engine);
    log_bucket(&router, LOG_BUCKET).await;

    // The load balancer, the listener whose DEFAULT action is a fixed response, the `ip` target
    // group the one `forward` rule reaches, and the rule a generated success comes from — every
    // one of them through the control plane's own operations.
    let (lb_arn, published) = create_load_balancer(&router, LOAD_BALANCER).await;
    let listener_arn = create_listener(&router, &lb_arn).await;
    let group = ip_target_group(&router, TARGET_GROUP, WORKLOAD_VPC).await;
    register_address(&router, "the served group", &group, WORKLOAD_ADDRESS).await;

    let mut rule_fields = path_pattern(GENERATED_OK_PATH);
    rule_fields.extend(fixed_response("200", GENERATED_BODY, None));
    add_rule(&router, "the fixed response", &listener_arn, 10, &rule_fields).await;
    let mut rule_fields = path_pattern(SERVED_PATTERN);
    rule_fields.extend(forward_to(&group));
    add_rule(&router, "the forward", &listener_arn, 20, &rule_fields).await;

    // Access logging on, into the bucket and under the prefix the attributes name.
    let mut form = action("ModifyLoadBalancerAttributes");
    form.push(p("LoadBalancerArn", &lb_arn));
    form.push(p("Attributes.member.1.Key", ENABLED_ATTRIBUTE));
    form.push(p("Attributes.member.1.Value", "true"));
    form.push(p("Attributes.member.2.Key", BUCKET_ATTRIBUTE));
    form.push(p("Attributes.member.2.Value", LOG_BUCKET));
    form.push(p("Attributes.member.3.Key", PREFIX_ATTRIBUTE));
    form.push(p("Attributes.member.3.Value", LOG_PREFIX));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup ModifyLoadBalancerAttributes: expected 200, got {} body {}",
        reply.status, reply.body
    );

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    // The ONE value a client is handed: the create's and every later read's agree on it, and it
    // is an address a client can dial as it stands — the whole workflow below is built on it.
    let reported = described_dns_name(&router, "the published value", &lb_arn).await;
    assert_eq!(
        reported, published,
        "the create and a later read must publish one value, got {published:?} then {reported:?}"
    );
    assert!(
        is_reachable_authority(&published),
        "expected an address a client that reads DNSName can dial as it stands, got \
         {published:?}"
    );
    // The host of that address, which is the authority the client dials and so the one the
    // record's request line carries — on the LISTENER's own port, as the documented format
    // writes the URL the client addressed.
    let (node_address, _port) = published_host_and_port(&published);
    let node_address = node_address.to_string();
    let load_balancer_id = lb_arn
        .split_once("loadbalancer/")
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| panic!("setup: {lb_arn} names no load balancer resource"));

    // The workload's own server, listening for the whole run: published before the health checks
    // are waited on, so the registration is one the load balancer chooses a target among.
    let addresses = ServedAddresses::of(&*engine).expect("the shared engine vends the records");
    let _listening = addresses.publish(WORKLOAD_ADDRESS, TARGET_PORT, Arc::new(Workload));
    health_reaching(&router, "the served group", &group, "healthy").await;

    let keys = Keys {
        load_balancer: json!([
            { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
        ]),
        group: json!([
            { "Name": TARGET_GROUP_DIMENSION, "Value": target_group_dimension(&group) },
            { "Name": LOAD_BALANCER_DIMENSION, "Value": load_balancer_dimension(&lb_arn) },
        ]),
    };

    // The window every read below folds, laid before any client traffic: wide enough on either
    // side that no datapoint of this run can fall outside it, however the periods of these
    // series happen to be anchored around it.
    let start = now_secs() - 2.0 * PERIOD;
    let mut before = watched_sums(&router, &keys, start).await;
    for (index, (metric, about)) in WATCHED.iter().enumerate() {
        assert!(
            before[index].abs() < TOLERANCE,
            "before any client traffic: expected {metric} of {APPLICATION_NAMESPACE} about \
             {about:?} to hold nothing, got {}",
            before[index]
        );
    }

    let mut seen: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;

        // The request, written on a real connection to the address the control plane published.
        let answered = exchange(case, &published, row.path).await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected HTTP {} from the published address, got {} in {:?}",
            row.status, answered.status, answered.raw
        );

        // PLANE ONE: the series that one request fed, read back through CloudWatch's own API.
        let after = watched_sums(&router, &keys, start).await;
        for (index, (metric, about)) in WATCHED.iter().enumerate() {
            let expected = f64::from(u8::from(row.counted.contains(&(metric, *about))));
            let moved = after[index] - before[index];
            assert!(
                (moved - expected).abs() < TOLERANCE,
                "case {case:?}: expected {metric} of {APPLICATION_NAMESPACE} about {about:?} to \
                 move by {expected}, got {moved} ({} then {})",
                before[index],
                after[index]
            );
        }
        before = after;

        // PLANE TWO: the record the load balancer delivered for that very request, read back
        // where a client reads it — out of the bucket, through Amazon S3's own API.
        let (key, line) = record_of(&router, LOG_BUCKET, case, &mut seen).await;
        assert!(
            key.starts_with(&format!("{LOG_PREFIX}/AWSLogs/"))
                && key.contains("/elasticloadbalancing/"),
            "case {case:?}: expected the record under the configured prefix in the documented \
             layout, got {key:?}"
        );
        let record = fields(&line);
        let field = |index: usize| record.get(index).cloned().unwrap_or_default();
        assert_eq!(
            field(TYPE_FIELD),
            HTTP_ENTRY,
            "case {case:?}: expected the entry type of the listener's protocol, got {line:?}"
        );
        assert_eq!(
            field(ELB_FIELD),
            load_balancer_id,
            "case {case:?}: expected the load balancer's own resource id, got {line:?}"
        );
        assert_eq!(
            field(REQUEST_FIELD),
            format!(
                "GET http://{node_address}:{LISTENER_PORT}{} HTTP/1.1",
                row.path
            ),
            "case {case:?}: expected the request the client wrote on the published address, got \
             {line:?}"
        );
        assert_eq!(
            field(ELB_STATUS_FIELD),
            row.status.to_string(),
            "case {case:?}: expected elb_status_code {}, got {line:?}",
            row.status
        );
        // The two fields that say which END answered, which is the same thing the series above
        // say: a target's own status and the group it was forwarded to, or the absent marker
        // for an answer the load balancer generated itself.
        assert_eq!(
            field(TARGET_STATUS_FIELD),
            row.target_status,
            "case {case:?}: expected target_status_code {:?}, got {line:?}",
            row.target_status
        );
        let expected_group = match row.forwarded {
            true => group.clone(),
            false => ABSENT.to_string(),
        };
        assert_eq!(
            field(TARGET_GROUP_FIELD),
            expected_group,
            "case {case:?}: expected target_group_arn {expected_group:?}, got {line:?}"
        );
        assert_eq!(
            field(ACTIONS_FIELD),
            row.actions,
            "case {case:?}: expected actions_executed {:?}, got {line:?}",
            row.actions
        );
    }

    // The address outlived the whole run and is still the one value the load balancer publishes:
    // a client that reads it again reaches the same load balancer.
    let reported = described_dns_name(&router, "after the traffic", &lb_arn).await;
    assert_eq!(
        reported, published,
        "after the traffic: expected the same published value, got {reported:?}"
    );
    let answered = exchange("after the traffic", &published, SERVED_HEALTH_PATH).await;
    assert_eq!(
        answered.status, 200,
        "after the traffic: expected the published address to still answer, got {} in {:?}",
        answered.status, answered.raw
    );
}

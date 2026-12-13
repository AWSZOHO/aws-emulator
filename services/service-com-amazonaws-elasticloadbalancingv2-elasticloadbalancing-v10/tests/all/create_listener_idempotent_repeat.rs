// SPDX-License-Identifier: CC0-1.0

//! `CreateListener` is IDEMPOTENT over the listener's settings, driven over the wire exactly
//! as a client drives it.
//!
//! RULE: the operation is documented "idempotent, which means that it completes at most one
//! time. If you attempt to create multiple listeners with the same settings, each call
//! succeeds" (`smithy_query(query="doc",shape="CreateListener")`), so a create on a port one
//! of the load balancer's listeners already holds mints nothing and answers with that stored
//! listener when it asks for the listener the port holds — and only a create asking for a
//! DIFFERENT listener on a taken port is the modelled `DuplicateListenerException` ("A
//! listener with the specified port already exists"). What makes two creates "the same
//! settings" is the configuration a read of the listener reports, each member at the value
//! the request stated or the one the service carries it at, so a repeat that spells a member
//! out at the very value the first create left it at asks for the same listener; tags are no
//! part of it, because `AddTags` and `RemoveTags` own them and no read of the listener
//! answers them.
//!
//! The rows differ along what the rule generalises over: the listener's protocol, the type of
//! its default action (forward, fixed response, redirect), how many target groups a forward
//! distributes among and at which weights, which defaulted member the repeat spells out (a
//! forward's weight and stickiness, a redirect's retained components, a fixed response's
//! content type), the tags the repeat carries, and — on the refusal side — which single
//! member of the listener the repeat changes.

use crate::listener_rules::create_load_balancer;
use crate::provisioning_loop::{
    action, call, create_http_target_group, emulator, first_text, members, p,
};
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code of `DuplicateListenerException`, which `CreateListener` models
/// (`smithy_query(query="operation",operation="CreateListener")`: `awsQueryError` code
/// `DuplicateListener`).
const DUPLICATE_LISTENER: &str = "DuplicateListener";

/// A certificate ARN an HTTPS listener's default certificate resolves to, so a row that moves
/// a listener onto a TLS-terminating protocol reaches the duplicate verdict rather than the
/// certificate refusal pinned in `all/listener_tls_certificates.rs`.
const CERTIFICATE: &str = "arn:aws:acm:us-west-2:000000000000:certificate/create-repeat";

/// The form fields of one awsQuery request.
type Form = Vec<(String, String)>;

/// One row: a listener to create on its own port, the create that then names that port, and
/// whether that second create asks for the listener the port holds.
struct Row {
    case: &'static str,
    port: i32,
    created: Form,
    /// The fields of the second create. Empty means the byte-for-byte same request.
    repeat: Form,
    served: bool,
}

/// A forward to one target group, in the single-group spelling.
fn forward(tg: &str) -> Form {
    vec![
        p("Protocol", "HTTP"),
        p("DefaultActions.member.1.Type", "forward"),
        p("DefaultActions.member.1.TargetGroupArn", tg),
    ]
}

/// A forward distributing among the given target groups at the given weights, in the
/// `ForwardConfig` spelling.
fn weighted(groups: &[(&str, i32)]) -> Form {
    let mut fields = vec![
        p("Protocol", "HTTP"),
        p("DefaultActions.member.1.Type", "forward"),
    ];
    for (at, (tg, weight)) in groups.iter().enumerate() {
        let member = at + 1;
        fields.push(p(
            &format!("DefaultActions.member.1.ForwardConfig.TargetGroups.member.{member}.TargetGroupArn"),
            tg,
        ));
        fields.push(p(
            &format!("DefaultActions.member.1.ForwardConfig.TargetGroups.member.{member}.Weight"),
            &weight.to_string(),
        ));
    }
    fields
}

/// A fixed response answering `status` under `content_type` when one is stated.
fn fixed_response(status: &str, content_type: Option<&str>) -> Form {
    let mut fields = vec![
        p("Protocol", "HTTP"),
        p("DefaultActions.member.1.Type", "fixed-response"),
        p("DefaultActions.member.1.FixedResponseConfig.StatusCode", status),
    ];
    if let Some(content_type) = content_type {
        fields.push(p(
            "DefaultActions.member.1.FixedResponseConfig.ContentType",
            content_type,
        ));
    }
    fields
}

/// A redirect to `host`, with every component `kept` names left for the service to retain.
///
/// The keywords are `RedirectActionConfig`'s own: "You can reuse URI components using the
/// following reserved keywords: #{protocol}, #{host}, #{port}, #{path}, #{query}"
/// (`smithy_query(query="shape",shape="RedirectActionConfig")`).
fn redirect(host: &str, kept: bool) -> Form {
    let mut fields = vec![
        p("Protocol", "HTTP"),
        p("DefaultActions.member.1.Type", "redirect"),
        p("DefaultActions.member.1.RedirectConfig.Host", host),
        p("DefaultActions.member.1.RedirectConfig.StatusCode", "HTTP_301"),
    ];
    if kept {
        for (member, keyword) in [
            ("Protocol", "#{protocol}"),
            ("Port", "#{port}"),
            // The path keeps its leading '/': "The path ... must start with a '/'"
            // (`RedirectActionConfig$Path`), which is how the service retains it too.
            ("Path", "/#{path}"),
            ("Query", "#{query}"),
        ] {
            fields.push(p(
                &format!("DefaultActions.member.1.RedirectConfig.{member}"),
                keyword,
            ));
        }
    }
    fields
}

/// The listener one `CreateListener` or `DescribeListeners` reply reports, as serialized.
fn reported_listener(body: &str) -> Option<String> {
    members(body, "Listeners").into_iter().next()
}

/// Send one create of a listener of `lb` on `port` carrying `fields`.
async fn create(
    router: &MultiServiceRouter,
    lb: &str,
    port: i32,
    fields: &[(String, String)],
) -> crate::provisioning_loop::Reply {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", lb));
    form.push(p("Port", &port.to_string()));
    form.extend(fields.iter().cloned());
    call(router, &form).await
}

#[tokio::test]
async fn a_create_asking_for_the_listener_a_port_holds_answers_with_that_listener() {
    let (router, _engine) = emulator();
    let lb = create_load_balancer(&router, "create-repeat-alb").await;
    // Several target groups, so a forward row can distribute among more than one and a
    // refusal row can name another group than the listener it repeats.
    let one = create_http_target_group(&router, "create-repeat-tg-one").await;
    let two = create_http_target_group(&router, "create-repeat-tg-two").await;

    let https = |certificate: &str| {
        vec![
            p("Protocol", "HTTPS"),
            p("Certificates.member.1.CertificateArn", certificate),
            p("DefaultActions.member.1.Type", "forward"),
            p("DefaultActions.member.1.TargetGroupArn", &one),
        ]
    };

    let rows: Vec<Row> = vec![
        Row {
            case: "the same request again",
            port: 80,
            created: forward(&one),
            repeat: Form::new(),
            served: true,
        },
        Row {
            case: "a repeat spelling out the weight and the stickiness a forward is carried \
                   at",
            port: 81,
            created: forward(&one),
            repeat: [
                weighted(&[(&one, 1)]),
                vec![p(
                    "DefaultActions.member.1.ForwardConfig.TargetGroupStickinessConfig.Enabled",
                    "false",
                )],
            ]
            .concat(),
            served: true,
        },
        Row {
            case: "a repeat carrying tags the first create did not",
            port: 82,
            created: forward(&one),
            repeat: [
                forward(&one),
                vec![p("Tags.member.1.Key", "owner"), p("Tags.member.1.Value", "b")],
            ]
            .concat(),
            served: true,
        },
        Row {
            case: "a repeat spelling out the components a redirect retains",
            port: 83,
            created: redirect("moved.example.com", false),
            repeat: redirect("moved.example.com", true),
            served: true,
        },
        Row {
            case: "a repeat spelling out the content type a fixed response is carried at",
            port: 84,
            created: fixed_response("503", None),
            // `FixedResponseActionConfig$ContentType`'s own documented default: "The
            // content type. The default value is text/plain."
            repeat: fixed_response("503", Some("text/plain")),
            served: true,
        },
        Row {
            case: "the same weighted forward among two target groups",
            port: 85,
            created: weighted(&[(&one, 1), (&two, 2)]),
            repeat: Form::new(),
            served: true,
        },
        Row {
            case: "a create naming another protocol on the port",
            port: 86,
            created: forward(&one),
            repeat: https(CERTIFICATE),
            served: false,
        },
        Row {
            case: "a create naming another action type on the port",
            port: 87,
            created: forward(&one),
            repeat: fixed_response("503", None),
            served: false,
        },
        Row {
            case: "a create naming another target group on the port",
            port: 88,
            created: forward(&one),
            repeat: forward(&two),
            served: false,
        },
        Row {
            case: "a create naming another weight on the port",
            port: 89,
            created: weighted(&[(&one, 1), (&two, 2)]),
            repeat: weighted(&[(&one, 1), (&two, 3)]),
            served: false,
        },
        Row {
            case: "a create naming another fixed-response status on the port",
            port: 90,
            created: fixed_response("503", None),
            repeat: fixed_response("404", None),
            served: false,
        },
        Row {
            case: "a create naming another redirect host on the port",
            port: 91,
            created: redirect("moved.example.com", false),
            repeat: redirect("elsewhere.example.com", false),
            served: false,
        },
    ];

    for row in &rows {
        let created = create(&router, &lb, row.port, &row.created).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the first create must be served, got {} {}",
            row.case, created.status, created.body
        );
        let stored = reported_listener(&created.body)
            .unwrap_or_else(|| panic!("case {:?}: no listener in {}", row.case, created.body));
        let arn = first_text(&stored, "ListenerArn")
            .unwrap_or_else(|| panic!("case {:?}: no ARN in {stored}", row.case));

        let fields = if row.repeat.is_empty() {
            &row.created
        } else {
            &row.repeat
        };
        let repeat = create(&router, &lb, row.port, fields).await;
        if row.served {
            // The stored listener, byte for byte what the create that minted it answered:
            // the repeat reports the listener the port holds rather than minting a second.
            assert_eq!(
                (repeat.status, reported_listener(&repeat.body)),
                (200, Some(stored.clone())),
                "case {:?}: expected the stored listener, got {} {}",
                row.case,
                repeat.status,
                repeat.body
            );
        } else {
            assert_eq!(
                (repeat.status, repeat.error_code().as_str()),
                (400, DUPLICATE_LISTENER),
                "case {:?}: expected 400 {DUPLICATE_LISTENER}, got {} {}",
                row.case,
                repeat.status,
                repeat.body
            );
        }

        // Either way the port holds exactly the one listener the first create minted, with
        // the configuration it was created with.
        let mut form = action("DescribeListeners");
        form.push(p("ListenerArns.member.1", &arn));
        let read = call(&router, &form).await;
        assert_eq!(
            (read.status, members(&read.body, "Listeners").len()),
            (200, 1),
            "case {:?}: the listener the first create minted must still be the one on the \
             port, got {} {}",
            row.case,
            read.status,
            read.body
        );
        assert_eq!(
            first_text(&read.body, "ListenerArn"),
            Some(arn.clone()),
            "case {:?}: the second create must have minted nothing, got {}",
            row.case,
            read.body
        );
    }

    // And the load balancer holds exactly one listener per port the table drove, so no row
    // minted a second listener anywhere.
    let mut form = action("DescribeListeners");
    form.push(p("LoadBalancerArn", &lb));
    let held = call(&router, &form).await;
    assert_eq!(
        members(&held.body, "Listeners").len(),
        rows.len(),
        "expected one listener per port the table drove, got {}",
        held.body
    );
}

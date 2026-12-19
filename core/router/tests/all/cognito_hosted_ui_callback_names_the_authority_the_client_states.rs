// SPDX-License-Identifier: CC0-1.0

//! Where the hosted-UI sign-in an Application Load Balancer starts sends the client BACK to,
//! for a browser that dialled the address the load balancer published while naming the load
//! balancer by a host of its own — on the emulator as it is ASSEMBLED.
//!
//! RULE: **the address a load balancer publishes as its `DNSName` is an address this emulator
//! answers on, dialled as it stands, and the authorization request the listener's
//! `authenticate-cognito` action answers an unauthenticated request with is built from THAT
//! REQUEST: the authorization endpoint of the user pool's own hosted-UI domain, the pool's app
//! client, the authorization-code response type, the configured scope, an opaque state and a
//! `redirect_uri` that is the load balancer's own `/oauth2/idpresponse` endpoint on the
//! AUTHORITY THE CLIENT STATED — so the callback the identity provider is told to return to is
//! the one the pool's app client holds registered, and a request the action does not redirect
//! is answered by the actions behind it instead.**
//!
//! Grounded in the models: `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! — the one address `CreateLoadBalancer` and `DescribeLoadBalancers` publish for a client to
//! resolve and send its traffic to — and `CreateLoadBalancerInput$Scheme` documents that the
//! nodes of an `internet-facing` load balancer "have public IP addresses", so that is the
//! family and scheme a client on this machine addresses directly.
//! `AuthenticateCognitoActionConfig$OnUnauthenticatedRequest` documents the behaviours ("deny -
//! Return an HTTP 401 Unauthorized error", "allow - Allow the request to be forwarded to the
//! target", "authenticate - Redirect the request to the IdP authorization endpoint. This is the
//! default value") and `$Scope` "[t]he set of user claims to be requested from the IdP"; the
//! host a domain PREFIX resolves to is Amazon Cognito's own regional name for it — "a prefix
//! value of myprefix for a user pool in the us-east-1 Region results in a domain of
//! myprefix.auth.us-east-1.amazoncognito.com" (`CreateUserPoolDomain$Domain`) — and
//! `UserPoolClientType$CallbackURLs` is "[a] list of allowed redirect (callback) URLs for the
//! IdPs", which is what the `redirect_uri` of an authorization request has to be among.
//!
//! Why this suite lives on the assembled router rather than in either crate: the pool, its
//! hosted-UI domain and its app client are Amazon Cognito's resources, created through that
//! service's own API, while the socket the published address is served on and the listener that
//! answers there are the load balancer's — the two only exist together when one emulator mounts
//! both. What it adds beside its siblings, which dial the same published address stating the
//! authority they dialled (`cognito_hosted_ui_redirect_on_an_albs_published_address`, which
//! tables each `OnUnauthenticatedRequest` value and each scope, and
//! `cognito_hosted_ui_forged_session_on_an_albs_published_address`, which tables what the client
//! PRESENTS), is the AUTHORITY the client states while dialling it: a browser that reached the
//! load balancer under a name of its own must be sent back to that name, and the callback it
//! produces is compared against the one Amazon Cognito holds registered on the app client.
//!
//! The rows differ along what the rule generalises over: the authority the client states (a name
//! of its own, a second name on the same listener, that name with the port it dialled beside it,
//! and the published authority itself) and the answer the path it asks for is owed (the
//! redirect, the 401 of an action that denies, and the routing action of a rule carrying no
//! authentication action at all). Every request is a REAL TLS connection to the published
//! authority carrying no AWS credential, exactly as a browser sends it, so a published value no
//! client could reach would fail every row before any answer is judged.

use std::net::SocketAddr;
use std::time::Duration;

// The setup every row shares — each value read out of the owning service's own answer — and the
// reading of one authorization URL, from the sibling suite that keeps them.
use crate::cognito_hosted_ui_redirect_on_an_albs_published_address::{
    authenticate_cognito, create_listener, create_rule, fixed_response, hosted_ui_pool,
    issued_certificate, load_balancer, p, parameter, Dialled, AUTHORIZE_PATH, CALLBACK_PATH,
    NONCE_COOKIE, PROTECTED_BODY, REGION,
};
// The assembled emulator, the EC2 network an internet-facing load balancer needs and the
// published-address assertion, from the suite that made them `pub(crate)` for exactly this — a
// client DIALLING the address a load balancer published.
use crate::elbv2_published_address_enforces_its_web_acl::{build_router, dialable_port, network};
// The ONE percent-encoder this test crate keeps, so an expected value is compared against the
// query component as the URL carries it.
use crate::query_wire::form_encode;

/// The name a client states it reached this load balancer under, which is the name the
/// certificate the listener carries is issued for and the name the app client registers its
/// callback on.
const CLIENT_HOST: &str = "hosted-ui-callback.example.com";

/// A SECOND name the same listener answers under, so the callback follows the name the client
/// states rather than one name the load balancer was configured with.
const SECOND_HOST: &str = "checkout.hosted-ui-callback.example.com";

/// The scope every action below states, which is what the authorization request must ask for.
const SCOPE: &str = "openid email";

/// How long one dial of the published address waits for its answer. Generous on purpose:
/// nothing here measures a wait, only what came back — so a loaded host is slow rather than
/// failing.
const DIAL_DEADLINE: Duration = Duration::from_secs(60);

/// The authority one row's client STATES it reached the load balancer under, whatever it
/// dialled.
enum Stated {
    /// The authority the client dialled — the address the load balancer published, which is
    /// what a client handed that value and nothing else states.
    Published,
    /// A name of the client's own, with no port beside it: the port `https` implies.
    Name(&'static str),
    /// A name of the client's own with the port it dialled beside it, which is the authority a
    /// client that resolved that name to this emulator's socket states.
    NameAndPort(&'static str),
}

impl Stated {
    /// The `Host` field this client sends, for a load balancer published at `published` and
    /// served on `port`.
    fn authority(&self, published: &str, port: u16) -> String {
        match self {
            Self::Published => published.to_string(),
            Self::Name(name) => (*name).to_string(),
            Self::NameAndPort(name) => format!("{name}:{port}"),
        }
    }

    /// The name this client asks the TLS handshake for, or `None` for a client that states the
    /// authority it dialled and asks for nothing of its own.
    fn server_name(&self) -> Option<&'static str> {
        match self {
            Self::Published => None,
            Self::Name(name) | Self::NameAndPort(name) => Some(name),
        }
    }
}

/// One row: the authority the client states, the path it asks for, and what the answer on the
/// published address must be.
struct Row {
    case: &'static str,
    stated: Stated,
    /// The path the client asks for, which is also what the rule behind it matches.
    path: &'static str,
    status: u16,
    /// Whether the answer must be the authorization redirect, which is the only answer that
    /// hands out a nonce and the only one that names a callback.
    redirected: bool,
}

/// RULE: a load balancer publishes an address this emulator answers on, and the
/// `authenticate-cognito` action of the listener reached there sends an unauthenticated client
/// to the user pool's own hosted UI with a callback on the authority THAT CLIENT STATED — the
/// callback the pool's app client holds registered — while a path the action does not redirect
/// is answered by the actions behind it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_hosted_ui_callback_names_the_authority_the_client_states() {
    let router = build_router();
    let certificate = issued_certificate(&router, CLIENT_HOST).await;
    let (subnets, security_group) = network(&router).await;
    let (lb_arn, published) =
        load_balancer(&router, "hosted-ui-callback-alb", &subnets, &security_group).await;
    // The published address is asserted to be one of this emulator's own BEFORE anything is
    // dialled: a name in Elastic Load Balancing's own zone would resolve to nothing here, so no
    // client of this load balancer could reach it at all.
    let port = dialable_port("the address the create published", &published);
    // The callback the app client registers: the load balancer's own authentication endpoint on
    // the name a client of it reaches it under. A sign-in that came back to any other URL would
    // be one this pool's app client does not admit.
    let registered = format!("https://{CLIENT_HOST}{CALLBACK_PATH}");

    let pools = hosted_ui_pool(
        &router,
        REGION,
        "the pool the listener's action names",
        "hosted-ui-callback-pool",
        "callback-sign-in",
        &registered,
        &["storefront"],
    )
    .await;
    let pool = &pools[0];

    // One listener: its default action redirects an unauthenticated request, a rule denies one
    // and a rule carries no authentication action at all — the three answers a client reaching
    // the published address can be owed.
    let mut default_actions = authenticate_cognito(pool, Some(SCOPE), Some("authenticate"));
    default_actions.extend(fixed_response());
    let listener = create_listener(&router, &lb_arn, &certificate, &default_actions).await;
    let mut denied = authenticate_cognito(pool, Some(SCOPE), Some("deny"));
    denied.extend(fixed_response());
    create_rule(&router, &listener, 10, "/deny", &denied).await;
    // The same routing action, as the ONLY action of its rule: nothing guards it, so it is
    // performed first.
    let open = vec![
        p("Actions.member.1.Type", "fixed-response"),
        p("Actions.member.1.Order", "1"),
        p("Actions.member.1.FixedResponseConfig.StatusCode", "200"),
        p("Actions.member.1.FixedResponseConfig.ContentType", "text/plain"),
        p("Actions.member.1.FixedResponseConfig.MessageBody", PROTECTED_BODY),
    ];
    create_rule(&router, &listener, 20, "/open", &open).await;

    let rows: &[Row] = &[
        Row {
            case: "a name of the client's own, stated with no port",
            stated: Stated::Name(CLIENT_HOST),
            path: "/",
            status: 302,
            redirected: true,
        },
        Row {
            case: "a second name the same listener answers",
            stated: Stated::Name(SECOND_HOST),
            path: "/",
            status: 302,
            redirected: true,
        },
        Row {
            case: "that name with the port the client dialled beside it",
            stated: Stated::NameAndPort(CLIENT_HOST),
            path: "/",
            status: 302,
            redirected: true,
        },
        Row {
            case: "the published authority itself",
            stated: Stated::Published,
            path: "/",
            status: 302,
            redirected: true,
        },
        Row {
            case: "a path whose rule denies an unauthenticated request",
            stated: Stated::Name(CLIENT_HOST),
            path: "/deny",
            status: 401,
            redirected: false,
        },
        Row {
            case: "a path whose rule carries no authentication action",
            stated: Stated::Name(CLIENT_HOST),
            path: "/open",
            status: 200,
            redirected: false,
        },
    ];

    let mut callbacks: Vec<String> = Vec::new();
    for row in rows {
        let authority = row.stated.authority(&published, port);
        let answered = dialled(row.case, &published, row, &authority).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {} on {published} stating {authority:?}, got {} with {:?} \
             and body {:?}",
            row.case, row.status, answered.status, answered.location, answered.body
        );
        if !row.redirected {
            // Neither an action that answered the request itself nor one that let it through is
            // one leg of a sign-in, so neither hands out a nonce.
            assert!(
                !answered.set_cookie.contains(NONCE_COOKIE),
                "case {:?}: expected no {NONCE_COOKIE} cookie, got {:?}",
                row.case,
                answered.set_cookie
            );
            // Only the rule carrying no authentication action serves the routing action behind
            // the gate; the one that denies answers instead of it.
            let served = answered.body.contains(PROTECTED_BODY);
            assert_eq!(
                served,
                row.status == 200,
                "case {:?}: expected the routing action's own body {PROTECTED_BODY:?} to be \
                 served {}, got body {:?}",
                row.case,
                row.status == 200,
                answered.body
            );
            continue;
        }
        // The redirect is to the hosted UI of the pool's OWN domain, under the regional host
        // Amazon Cognito gives that prefix in the Region the pool's ARN names.
        let endpoint = format!(
            "https://{host}{AUTHORIZE_PATH}?",
            host = pool.hosted_ui_host()
        );
        assert!(
            answered.location.starts_with(&endpoint),
            "case {:?} ({}): expected a redirect to {endpoint:?}, got {:?}",
            row.case,
            pool.case,
            answered.location
        );
        // Every parameter is compared against a value this emulator produced elsewhere: the app
        // client id Amazon Cognito minted, and the callback on the authority THIS CLIENT stated.
        let callback = format!("https://{authority}{CALLBACK_PATH}");
        for (name, expected) in [
            ("client_id", pool.client_id.clone()),
            ("redirect_uri", callback.clone()),
            ("response_type", "code".to_string()),
            ("scope", SCOPE.to_string()),
        ] {
            assert_eq!(
                parameter(&answered.location, name).as_deref(),
                Some(form_encode(&expected).as_str()),
                "case {:?}: expected {name}={expected:?} in {:?}",
                row.case,
                answered.location
            );
        }
        assert!(
            parameter(&answered.location, "state").is_some_and(|state| !state.is_empty()),
            "case {:?}: the authorization request must carry a state value tying the answer to \
             it, got {:?}",
            row.case,
            answered.location
        );
        assert!(
            answered.set_cookie.contains(NONCE_COOKIE),
            "case {:?}: the redirect must hand out the {NONCE_COOKIE} cookie, got {:?}",
            row.case,
            answered.set_cookie
        );
        assert!(
            !answered.body.contains(PROTECTED_BODY),
            "case {:?}: a redirected request must not be served the guarded body, got {:?}",
            row.case,
            answered.body
        );
        callbacks.push(callback);
    }

    // The cross-service agreement: the callback the load balancer told the identity provider to
    // return to is one the app client Amazon Cognito holds admits, for the client that reached
    // the load balancer under the name that app client registered.
    assert!(
        callbacks.contains(&registered),
        "case \"the registered callback\": the redirects named {callbacks:?}, none of them the \
         callback {registered:?} Amazon Cognito holds for the app client"
    );
}

/// Dial the address the load balancer published, ask the handshake for the name this row's
/// client uses, and send one request for its path stating `authority` as the host it reached
/// the load balancer at — no AWS credential, no redirect followed, the answer as it arrived.
///
/// This is the one dial of a published address that states an authority of the CLIENT's own:
/// the name it asks the handshake for is resolved to the socket the load balancer is served on,
/// so the connection goes to the published address as it stands while the request carries the
/// client's own host. The sibling suites' shared dial states the authority it dialled, which is
/// the question they ask. The client does not verify the certificate the listener presents,
/// which is what a client of a local emulator does; what is under test here is what the listener
/// ANSWERS.
async fn dialled(case: &str, published: &str, row: &Row, authority: &str) -> Dialled {
    let port = dialable_port(case, published);
    let address = socket_address(case, published).await;
    let url = match row.stated.server_name() {
        Some(name) => format!("https://{name}:{port}{path}", path = row.path),
        None => format!("https://{published}{path}", path = row.path),
    };
    let server_name = row.stated.server_name().map(str::to_string);
    let stated = authority.to_string();
    let named = case.to_string();
    let dialled = url.clone();
    tokio::task::spawn_blocking(move || {
        let mut builder = ::reqwest::blocking::Client::builder()
            .danger_accept_invalid_certs(true)
            .redirect(::reqwest::redirect::Policy::none())
            .timeout(DIAL_DEADLINE);
        if let Some(name) = &server_name {
            // The name this client resolves to the socket the load balancer is served on, which
            // is what a resolver answering for that name would do.
            builder = builder.resolve(name, address);
        }
        let client = builder.build().expect("a TLS client");
        let answered = client
            .get(&dialled)
            .header("host", &stated)
            .send()
            .unwrap_or_else(|error| {
                panic!("case {named:?}: the published address {dialled} answered nothing: {error}")
            });
        let status = answered.status().as_u16();
        let header = |name: &str| {
            answered
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let location = header("location");
        let set_cookie = answered
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect::<Vec<&str>>()
            .join("; ");
        let body = answered.text().unwrap_or_default();
        Dialled {
            status,
            location,
            set_cookie,
            body,
        }
    })
    .await
    .unwrap_or_else(|error| panic!("case {case:?}: the dial of {url} did not finish: {error}"))
}

/// The socket address the published authority names, which is where every row's connection goes
/// whatever host its request states.
async fn socket_address(case: &str, published: &str) -> SocketAddr {
    ::tokio::net::lookup_host(published)
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published address {published:?} resolves to nothing: {error}")
        })
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the published address {published:?} names no socket at all")
        })
}

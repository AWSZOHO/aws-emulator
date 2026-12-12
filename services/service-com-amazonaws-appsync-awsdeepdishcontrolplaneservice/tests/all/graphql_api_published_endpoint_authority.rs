// SPDX-License-Identifier: CC0-1.0

//! WHICH AUTHORITY a GraphQL API's two published endpoints name, and whether this emulator
//! accepts requests there.
//!
//! The rule these cases assert, one level above any single create:
//!
//! > A GraphQL API publishes its endpoints under exactly two keys, `GRAPHQL` and `REALTIME`,
//! > in both of the members that address them: `dns.<KEY>` is the bare HOST of the socket
//! > that endpoint is SERVED on — no scheme, no port, no path, which is all a DNS record can
//! > hold — and `uris.<KEY>` is that endpoint's URL over the SAME socket's `host:port` at the
//! > API's `/graphql` path, `https` for the GraphQL endpoint and `wss` for the real-time one.
//! > Every authority so published is one THIS emulator accepts connections on, no two APIs
//! > share one, and every later read of the API — `GetGraphqlApi` and `ListGraphqlApis` —
//! > reports exactly what the create published.
//!
//! The host and the port are the ENVIRONMENT's: Amazon Web Services publishes each endpoint
//! of an API under a hostname of its own, served on its scheme's default port, and no client
//! on this machine resolves such a name, so this emulator publishes the address the endpoint
//! is answered at instead (`state::graphql_endpoints`). So no case here pins a literal host
//! or port: what each asserts is that the two members agree about one address, that the
//! address is one this emulator answers on, and that it stays the API's own across reads.
//!
//! The rows span what the rule generalises over: the authentication type the API is
//! configured with (including one configured through a member of its own), its visibility,
//! and several APIs of one account at once.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{appsync, dial, emulator, loopback_port};
use crate::graphql_api_published_uri::split_uri;

/// The path both endpoints of a GraphQL API serve; the service's own copy is
/// `state::graphql_endpoints::GRAPHQL_PATH`.
const GRAPHQL_PATH: &str = "/graphql";

/// The two keys AppSync publishes a GraphQL API's endpoints under, with the scheme each is
/// addressed over. Source: `GraphqlApi$dns` ("The DNS records for the API") and
/// `GraphqlApi$uris` ("The URIs."), as the service's `state::GRAPHQL_ENDPOINT` /
/// `state::REALTIME_ENDPOINT` name them.
const PUBLISHED: [(&str, &str); 2] = [("GRAPHQL", "https"), ("REALTIME", "wss")];

/// One API this suite creates: the case it stands for and the create request's own members.
struct Row<'a> {
    case: &'a str,
    name: &'a str,
    authentication_type: &'a str,
    visibility: &'a str,
    open_id_connect_config: Option<Value>,
}

#[tokio::test]
async fn every_published_endpoint_names_an_authority_this_emulator_answers_on() {
    let router = emulator();
    let rows: &[Row] = &[
        Row {
            case: "an api authorizing with its own key",
            name: "authority-api-key",
            authentication_type: "API_KEY",
            visibility: "GLOBAL",
            open_id_connect_config: None,
        },
        Row {
            case: "another api of the same account",
            name: "authority-api-key-second",
            authentication_type: "API_KEY",
            visibility: "GLOBAL",
            open_id_connect_config: None,
        },
        Row {
            case: "an api authorizing with IAM, not publicly visible",
            name: "authority-iam-private",
            authentication_type: "AWS_IAM",
            visibility: "PRIVATE",
            open_id_connect_config: None,
        },
        Row {
            case: "an api authorizing through a provider of its own",
            name: "authority-oidc",
            authentication_type: "OPENID_CONNECT",
            visibility: "GLOBAL",
            open_id_connect_config: Some(json!({"issuer": "https://issuer.example.test/"})),
        },
    ];

    // Every authority published by any api of this account, so no two apis are reported at
    // one address.
    let mut published_authorities: Vec<(String, String)> = Vec::new();

    for row in rows {
        let case = row.case;
        let mut request = json!({
            "name": row.name,
            "authenticationType": row.authentication_type,
            "visibility": row.visibility,
        });
        if let Some(config) = row.open_id_connect_config.clone() {
            request["openIDConnectConfig"] = config;
        }
        let (status, created) = appsync(&router, "POST", "/v1/apis", Some(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateGraphqlApi must answer 200, got {status} and {created}"
        );
        let api = created["graphqlApi"].clone();
        let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
        assert!(
            !api_id.is_empty(),
            "case {case:?}: the create must mint an apiId, got {api}"
        );

        // Exactly the two keys AppSync publishes, in both members.
        for member in ["uris", "dns"] {
            let keys = published_keys(&api[member]);
            assert_eq!(
                keys,
                vec!["GRAPHQL".to_string(), "REALTIME".to_string()],
                "case {case:?}: {member} must carry exactly the GRAPHQL and REALTIME keys, got \
                 {api}"
            );
        }

        for (key, scheme) in PUBLISHED {
            let label = format!("{case} ({key})");
            let published = api["uris"][key].as_str().unwrap_or_else(|| {
                panic!("case {label:?}: the api must publish this endpoint, got {api}")
            });
            let (announced, authority, path) = split_uri(&label, published);
            assert_eq!(
                (announced.as_str(), path.as_str()),
                (scheme, GRAPHQL_PATH),
                "case {label:?}: expected the scheme and path this endpoint is addressed \
                 over, got {published:?}"
            );

            // The dns record of the same endpoint is the bare host of that URL: the host
            // carries no port and no path, and nothing else is announced there.
            let announced_host = api["dns"][key].as_str().unwrap_or_default();
            assert_eq!(
                announced_host,
                ::service_common::data_plane_addressing::host_only(&authority),
                "case {label:?}: dns.{key} must be the bare host of its own uri, got {api}"
            );
            assert!(
                !announced_host.contains(':') && !announced_host.contains('/'),
                "case {label:?}: dns.{key} must carry no port and no path, got \
                 {announced_host:?}"
            );
            // And neither member names a host of another server: an address this emulator
            // publishes is one it answers on itself.
            assert!(
                !published.contains("amazonaws.com"),
                "case {label:?}: a published address is this emulator's own, never a host of \
                 another server, got {published:?}"
            );

            // The authority is a socket of this emulator's, and it ACCEPTS a connection: the
            // whole purpose of either member is that a client dials it.
            assert!(
                loopback_port(&label, &authority) > 0,
                "case {label:?}: expected the port the endpoint is served on, got \
                 {published:?}"
            );
            assert!(
                dial(&label, &authority).await.is_ok(),
                "case {label:?}: the published authority {authority:?} must be one this \
                 emulator accepts connections on"
            );
            published_authorities.push((label, authority));
        }

        // Every later read of the api reports what the create published — the read of the one
        // api and the listing it appears in alike.
        let (status, fetched) = appsync(&router, "GET", &format!("/v1/apis/{api_id}"), None).await;
        assert_eq!(
            (status, &fetched["graphqlApi"]["uris"], &fetched["graphqlApi"]["dns"]),
            (200, &api["uris"], &api["dns"]),
            "case {case:?}: GetGraphqlApi must report the published endpoints, got {status} \
             and {fetched}"
        );
        let listed = listed_api(&router, &api_id).await;
        assert_eq!(
            (&listed["uris"], &listed["dns"]),
            (&api["uris"], &api["dns"]),
            "case {case:?}: ListGraphqlApis must report the published endpoints, got {listed}"
        );
    }

    // No two of the authorities this account published are the same one: each endpoint of
    // each api is answered at its own address.
    for (index, (label, authority)) in published_authorities.iter().enumerate() {
        for (other_label, other) in published_authorities.iter().skip(index + 1) {
            assert_ne!(
                authority, other,
                "case {label:?} and {other_label:?}: two published endpoints must not share \
                 one authority, both got {authority:?}"
            );
        }
    }
}

/// The keys one published member carries, in order, as a test row states them.
fn published_keys(member: &Value) -> Vec<String> {
    let mut keys: Vec<String> = member
        .as_object()
        .map(|entries| entries.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// The api `api_id` as `ListGraphqlApis` reports it, or `Value::Null` when the listing holds
/// no such api.
async fn listed_api(router: &MultiServiceRouter, api_id: &str) -> Value {
    let (status, listed) = appsync(router, "GET", "/v1/apis", None).await;
    assert_eq!(
        status, 200,
        "ListGraphqlApis must answer 200, got {status} and {listed}"
    );
    listed["graphqlApis"]
        .as_array()
        .and_then(|apis| {
            apis.iter()
                .find(|api| api["apiId"].as_str() == Some(api_id))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

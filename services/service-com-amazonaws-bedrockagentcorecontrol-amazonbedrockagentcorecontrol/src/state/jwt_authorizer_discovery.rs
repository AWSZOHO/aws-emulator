// SPDX-License-Identifier: CC0-1.0

//! The identity provider an inbound JWT authorizer names, RESOLVED while the
//! configuration is written.
//!
//! `CustomJWTAuthorizerConfiguration$discoveryUrl` is the URL that "is used to
//! fetch OpenID Connect configuration or authorization server metadata for
//! validating incoming tokens" (`smithy_query
//! shape=CustomJWTAuthorizerConfiguration`), so the document is fetched while the
//! request that stores the configuration is handled: a URL whose provider
//! publishes no document there names nothing that could validate an inbound
//! token, and the request is refused with the operation's modelled
//! `ValidationException` with nothing persisted — rather than settling a resource
//! whose authorizer can never authorize a caller.
//!
//! NOTHING HERE REACHES THE NETWORK. The document is asked for over the
//! emulator's own IN-PROCESS transport
//! ([`smithy_server_runtime::OperationContext::callback`]), the transport every
//! other cross-service question of this crate is asked over: the framework's own
//! dispatcher carries the request back into THIS process, so no socket is opened,
//! no name is resolved, no connection is made and nothing leaves the process,
//! whatever host the URL names. Three further bounds hold the ask itself:
//!
//! * it is made only at an address this emulator itself ANSWERS — an endpoint
//!   host of AWS's, or an address of this emulator's own listeners — so a value
//!   naming anywhere else (a host on the developer's network, a private or
//!   link-local address) is not asked for at all;
//! * it is bounded by the span one in-process call is given, so a request is not
//!   held open for an answer that is not coming, and the framework stamps the
//!   call's re-entrancy depth, so a chain of them is bounded by the router rather
//!   than by the value a caller sent; one write makes at most one such ask;
//! * the answer's body is read only far enough to tell the front door's own
//!   refusal from a service's response
//!   ([`service_common::in_process_refusal`], which reads at most a few KiB), and
//!   no redirect is followed: the ask is one call, and what it answered is the
//!   answer.
//!
//! What the answer says:
//!
//! * a 2xx is the document the provider publishes, so the URL resolves;
//! * any other answer is the provider's OWN, and it is not a discovery document —
//!   a user pool that has been deleted no longer publishes one under its issuer —
//!   so the configuration is refused;
//! * a call that reached nothing — an address this emulator does not answer, a
//!   host no service of this emulator claims
//!   ([`service_common::in_process_refusal`]), or a transport that could not carry
//!   it — is evidence of NOTHING: the URL names a provider outside this emulator,
//!   which this emulator makes no outbound connection to, so nothing is refused
//!   for it and nothing about the provider is invented. That is the same reading
//!   [`super::ec2_vpc_placement`] takes of silence from the owner of subnets, and
//!   an attempt that answered nothing is reported at `warn`.
//!
//! Nothing here writes: the question is asked of another service and the answer
//! decides whether the CALLER's write goes ahead.
//!
//! PENDING MIGRATION. The build-and-ask half of this — a GET at an authority over
//! the in-process transport, and the reading of the front door's own envelope that
//! comes back — is the same step
//! `service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/jwt_issuer.rs`
//! (`unfetchable_discovery_document`) takes of an API's JWT authorizer issuer; the
//! two differ in the destination reading, which that copy does not have, and in
//! the document path, which it appends and this one takes as the caller wrote it.
//! That shared half belongs in `services/common` beside
//! [`service_common::in_process_refusal`] and
//! `service_common::data_plane_addressing`, with each service keeping its own
//! refusal; both copies are to be MIGRATED onto it in the change that owns that
//! service's issues, the position `services/common/src/data_plane_addressing.rs`
//! records for its own pending migrations. Nothing new writes the step a third
//! time.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for
//! these exactly as it does for the record they are about. Call it with no state
//! guard held: it awaits.

use super::VALIDATION_REASON_FIELD_VALIDATION_FAILED;
use crate::ops::types::{AuthorizerConfiguration, ValidationException, ValidationExceptionField};

/// The request member a caller carries an inbound authorizer configuration in, on
/// every operation of this service that writes one — the member a refusal about
/// that configuration names, whether the value could not be resolved or the
/// operation's own prose rule required one and the request carried none.
pub const AUTHORIZER_CONFIGURATION_MEMBER: &str = "authorizerConfiguration";

/// The same member on an operation that takes the PATCH wrapper
/// (`UpdatedAuthorizerConfiguration$optionalValue`, "the updated authorizer
/// configuration value"), so a refusal names the member the request really
/// carried the value in.
pub const UPDATED_AUTHORIZER_CONFIGURATION_MEMBER: &str = "authorizerConfiguration.optionalValue";

/// The path from an authorizer configuration member down to the URL that is
/// fetched: the `AuthorizerConfiguration` union's one variant and that
/// structure's required `discoveryUrl`.
const DISCOVERY_URL_MEMBER: &str = "customJWTAuthorizer.discoveryUrl";

/// The AgentCore Identity component that performs the fetch for a workload's
/// inbound authorizer, as the refusal the caller is answered with names it.
const DISCOVERY_FETCH_SERVICE: &str = "AgentCredentialProvider";

/// The status that component reports for a discovery document it could not
/// fetch: the request named a provider it cannot read metadata from, which is a
/// complaint about the request.
const DISCOVERY_FETCH_STATUS: u16 = 400;

/// How many attempts the fetch is made in. A `400` is a complaint about the
/// request rather than a transient failure, so it is not retried: the attempt
/// that answered is the only one.
const DISCOVERY_FETCH_ATTEMPTS: u32 = 1;

/// Why a configuration whose discovery document could not be fetched is refused,
/// in the `fieldList` entry the refusal carries for the URL's own member.
const DISCOVERY_DOCUMENT_UNFETCHABLE: &str =
    "names a provider that publishes no OpenID Connect configuration or authorization server \
     metadata at that URL";

/// The modelled validation error for an inbound JWT authorizer whose discovery
/// document could not be fetched.
///
/// The sentence is the identity component's own answer, relayed as the service
/// relays it: the fixed text, the component that answered, the status it
/// answered with, the id of the attempt that answered (`request_id`) and how many
/// attempts were made. Nothing of the caller's value appears in it — the URL is
/// the caller's own and the remedy does not depend on it — and the member that
/// failed is reported in the `fieldList` the shape declares for exactly that,
/// with `reason` saying a field failed validation.
pub fn discovery_document_unfetchable(
    member: &str,
    request_id: &str,
    attempts: u32,
) -> ValidationException {
    ValidationException {
        message: format!(
            "Failed to fetch discovery document (Service: {DISCOVERY_FETCH_SERVICE}, Status \
             Code: {DISCOVERY_FETCH_STATUS}, Request ID: {request_id}) (SDK Attempt Count: \
             {attempts})"
        ),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: format!("{member}.{DISCOVERY_URL_MEMBER}"),
            message: DISCOVERY_DOCUMENT_UNFETCHABLE.to_string(),
        }]),
    }
}

/// How long one fetch is given to answer, the span this crate gives every other
/// in-process dial it makes for a request
/// ([`super::gateway_target_tool_discovery`]): the call travels this process, so
/// an answer that has not come by then is one that is not coming, and the request
/// is not held open for it.
const FETCH_TIMEOUT: ::std::time::Duration = ::std::time::Duration::from_secs(5);

/// The refusal the inbound authorizer `configuration` earns, or `None` when the
/// provider answered with the document it publishes — and also when the request
/// carries no authorizer configuration at all, or nothing answered about the
/// provider.
///
/// `member` is the path through the request to the configuration itself
/// ([`AUTHORIZER_CONFIGURATION_MEMBER`], or
/// [`UPDATED_AUTHORIZER_CONFIGURATION_MEMBER`] for an operation that takes the
/// PATCH wrapper), so the `fieldList` names the member the caller supplied the
/// value in.
pub async fn unfetchable_in_process_discovery_document(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    member: &str,
    configuration: Option<&AuthorizerConfiguration>,
) -> Option<ValidationException> {
    let AuthorizerConfiguration::customJWTAuthorizer(jwt) = configuration?;
    if !publishes_no_discovery_document(ctx, &jwt.discovery_url).await {
        return None;
    }
    Some(discovery_document_unfetchable(
        member,
        &fetch_request_id(&jwt.discovery_url),
        DISCOVERY_FETCH_ATTEMPTS,
    ))
}

/// Whether the provider `discovery_url` names ANSWERED that it publishes no
/// document there.
///
/// `false` is every case that is not that answer: the document was served, the
/// URL carries no host to ask at all, or nothing answered.
async fn publishes_no_discovery_document(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    discovery_url: &str,
) -> bool {
    use ::aws_smithy_runtime_api::client::http::HttpConnector as _;

    // The request is made the way a client on this emulator's own network makes
    // one: the HOST the URL names, and the document's own path under it. The
    // member admits an OpenID Connect configuration path and an OAuth2
    // authorization-server metadata path alike, so the path is the caller's as
    // written rather than one appended here.
    let Some((authority, document)) = fetch_target(discovery_url) else {
        return false;
    };
    let Ok(request) = ::http::Request::get(document.as_str())
        .header(::http::header::HOST, authority.as_str())
        .body(::aws_smithy_types::body::SdkBody::empty())
    else {
        // A URI or a host the transport cannot even be handed is one nothing was
        // asked about.
        return false;
    };
    let Ok(request) = ::aws_smithy_runtime_api::http::Request::try_from(request) else {
        return false;
    };
    let dialled = ::tokio::time::timeout(
        FETCH_TIMEOUT,
        ctx.callback().http_connector().call(request),
    )
    .await;
    let answer = match dialled {
        Ok(Ok(answer)) => answer,
        // A call nothing answered, and one not answered within the span a fetch is
        // given, both say the same thing: nothing is known about the provider.
        Ok(Err(_)) | Err(_) => {
            ::tracing::warn!(
                %authority,
                "the discovery document an inbound JWT authorizer names could not be fetched in \
                 process, so the request was not refused for it",
            );
            return false;
        }
    };
    if answer.status().is_success() {
        return false;
    }
    // The front door's own refusal of a call that reached no service is not the
    // provider's answer, so it says nothing about the URL.
    let reached_nothing = answer
        .body()
        .bytes()
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal);
    if reached_nothing {
        ::tracing::warn!(
            %authority,
            "no service of this emulator serves the discovery document an inbound JWT \
             authorizer names, so the request was not refused for it",
        );
    }
    !reached_nothing
}

/// The authority to ask and the path to ask for, or `None` when NOTHING is asked
/// at all.
///
/// The ask is made only at an address this emulator itself ANSWERS, which is the
/// same pair of readings this crate applies to every other address it is handed
/// ([`super::gateway_target_tool_discovery`]):
///
/// * a host AWS itself publishes an endpoint at
///   ([`::service_common::data_plane_addressing::addresses_an_aws_endpoint`]) — an
///   identity provider of this emulator publishes its issuer under the host of the
///   service that holds it, which is the form a client computes a discovery URL
///   in;
/// * an address on a SOCKET OF THIS PROCESS
///   ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`]),
///   which is what this emulator publishes for a client to dial, and so the other
///   form an issuer of this emulator is written in.
///
/// Every other value names somewhere this emulator is not — a host on the
/// developer's network, a private or link-local address — so nothing is asked for
/// it, and nothing is refused for it either. The scheme is read for the same
/// reason: a locator in no web scheme addresses no document this emulator serves.
///
/// The address that reaches the transport is rebuilt from the parsed parts rather
/// than taken as written, so what is asked is what this reading resolved.
fn fetch_target(discovery_url: &str) -> Option<(String, String)> {
    let uri = discovery_url.parse::<::http::Uri>().ok()?;
    if !matches!(uri.scheme_str(), Some("https" | "http")) {
        return None;
    }
    let authority = uri.authority()?.as_str();
    let answered_here =
        ::service_common::data_plane_addressing::addresses_an_aws_endpoint(authority)
            || ::service_common::data_plane_addressing::authority_names_a_bound_socket(authority);
    if !answered_here {
        return None;
    }
    let document = uri
        .path_and_query()
        .map_or_else(|| uri.path().to_string(), ToString::to_string);
    Some((authority.to_string(), document))
}

/// The id of the attempt that answered, which the refusal reports.
///
/// It identifies ONE attempt, so it is minted per attempt rather than derived
/// from the request alone: the same hyphenated version-4 form every other
/// UUID-shaped identifier of this service takes ([`super::uuid_shaped`]), over
/// the instant of the attempt and the destination it was made against.
fn fetch_request_id(discovery_url: &str) -> String {
    super::uuid_shaped(
        discovery_url,
        u64::from(DISCOVERY_FETCH_ATTEMPTS),
        ::std::time::SystemTime::now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal relays the identity component's answer — the fixed text,
    /// the component, the status, the attempt's own id and the attempt count —
    /// and names the member the URL was carried in.
    #[test]
    fn the_refusal_relays_the_components_answer() {
        // The rows differ along the member the configuration was carried in,
        // which is what the sentence does NOT vary with.
        for member in [
            AUTHORIZER_CONFIGURATION_MEMBER,
            UPDATED_AUTHORIZER_CONFIGURATION_MEMBER,
        ] {
            let request_id = "0e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";
            let refused = discovery_document_unfetchable(member, request_id, 2);
            assert_eq!(
                refused.message,
                format!(
                    "Failed to fetch discovery document (Service: AgentCredentialProvider, \
                     Status Code: 400, Request ID: {request_id}) (SDK Attempt Count: 2)"
                ),
                "case {member:?}: unexpected sentence {:?}",
                refused.message
            );
            assert_eq!(
                refused.reason, "FieldValidationFailed",
                "case {member:?}: a member of the request failed validation, got {:?}",
                refused.reason
            );
            let named = refused
                .field_list
                .as_ref()
                .and_then(|entries| entries.first())
                .map(|entry| entry.name.clone());
            assert_eq!(
                named,
                Some(format!("{member}.customJWTAuthorizer.discoveryUrl")),
                "case {member:?}: the refusal must name the member that failed, got {named:?}"
            );
        }
    }

    /// RULE: the attempt's id is a fresh hyphenated UUID, so two attempts are not
    /// one attempt.
    #[test]
    fn each_attempt_reports_its_own_id() {
        let url = "https://provider.example/.well-known/openid-configuration";
        let first = fetch_request_id(url);
        let second = fetch_request_id(url);
        for (case, id) in [("the first attempt", &first), ("the second", &second)] {
            let groups: Vec<usize> = id.split('-').map(str::len).collect();
            assert_eq!(
                groups,
                vec![8, 4, 4, 4, 12],
                "case {case:?}: expected the hyphenated UUID form, got {id:?}"
            );
            assert!(
                id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()),
                "case {case:?}: expected lower-case hex and hyphens, got {id:?}"
            );
        }
        assert_ne!(
            first, second,
            "two attempts must not report one id, got {first:?} twice"
        );
    }

    /// RULE: a fetch is made ONLY at an address this emulator itself answers, and
    /// there it asks for the path the URL carries, whatever well-known document
    /// that path is.
    #[test]
    fn only_an_address_this_emulator_answers_is_asked() {
        // The rows span what the rule generalises over: the two document paths the
        // member's own pattern admits, the two address forms an issuer of this
        // emulator is written in (an endpoint host of AWS's, a socket of this
        // process) with and without a path of their own and with a query, and the
        // values that name somewhere this emulator is not — another host, a
        // private address of the developer's network, a locator in no web scheme,
        // and one with no host at all.
        let rows: &[(&str, Option<(&str, &str)>)] = &[
            (
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_abc123def/.well-known/\
                 openid-configuration",
                Some((
                    "cognito-idp.us-west-2.amazonaws.com",
                    "/us-west-2_abc123def/.well-known/openid-configuration",
                )),
            ),
            (
                "https://oidc.eu-central-1.amazonaws.com/.well-known/oauth-authorization-server",
                Some((
                    "oidc.eu-central-1.amazonaws.com",
                    "/.well-known/oauth-authorization-server",
                )),
            ),
            (
                "https://cognito-idp.us-west-2.amazonaws.com/pool/.well-known/\
                 openid-configuration?v=1",
                Some((
                    "cognito-idp.us-west-2.amazonaws.com",
                    "/pool/.well-known/openid-configuration?v=1",
                )),
            ),
            (
                "https://127.0.0.1:9297/us-west-2_abc123def/.well-known/openid-configuration",
                Some((
                    "127.0.0.1:9297",
                    "/us-west-2_abc123def/.well-known/openid-configuration",
                )),
            ),
            (
                "http://localhost:9297/us-west-2_abc123def/.well-known/openid-configuration",
                Some((
                    "localhost:9297",
                    "/us-west-2_abc123def/.well-known/openid-configuration",
                )),
            ),
            ("https://idp.example.test/.well-known/openid-configuration", None),
            ("https://10.0.0.7/.well-known/openid-configuration", None),
            ("http://192.168.1.4:8080/.well-known/openid-configuration", None),
            ("ftp://cognito-idp.us-west-2.amazonaws.com/.well-known/openid-configuration", None),
            ("cognito-idp.us-west-2.amazonaws.com/.well-known/openid-configuration", None),
            ("/.well-known/openid-configuration", None),
        ];
        for (url, expected) in rows {
            let actual = fetch_target(url);
            let expected = expected.map(|(authority, document)| {
                (authority.to_string(), document.to_string())
            });
            assert_eq!(
                actual, expected,
                "case {url:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

// SPDX-License-Identifier: CC0-1.0

//! The account's CAPTCHA application integration: the URL every operation that reports one
//! publishes, and the integration this emulator SERVES at that URL.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` is "the CAPTCHA application integration
//! URL, for use in your JavaScript implementation" and `GetWebACLResponse$ApplicationIntegrationURL`
//! "the URL to use in SDK integrations" — an address a client LOADS the integration FROM: a
//! script element in a page, a build step that fetches the integration, a host allow-list
//! entry something then loads from. AWS publishes it as
//! `https://<id>.<region>.captcha-sdk.awswaf.com/<id>/`.
//!
//! That is two halves, and both are this module's:
//!
//! * WHAT the URL is. A published address is one a client FETCHES, so the URL leads back
//!   to THIS emulator ([`application_integration_url`]) — and it leads back to it under a
//!   NAME of the form WAF publishes, because the authority is what tells a client WHICH
//!   integration it is loading: the account's own integration id
//!   ([`captcha_integration_id`]) as the leftmost label, the Region the call was answered
//!   in, the [`CAPTCHA_SDK_LABEL`] label, and then the zone this emulator may announce a
//!   name of its own in (`service_common::data_plane_addressing::announced_zone_of_authority`)
//!   where AWS's own [`CAPTCHA_SDK_ZONE`] stands, carrying the port this emulator answers
//!   on. The PATH is WAF's own — the same integration id as the single path segment, with
//!   the trailing `/` a client appends an entry point to ([`integration_path`]). So a
//!   client that splits the integration id or the Region off the authority it was handed,
//!   pins a host allow-list or a script element on it, or appends an entry point to the
//!   path, reads what it reads on AWS, and what it resolves and dials is this process: the
//!   zone AWS serves (`awswaf.com`) is the one part that cannot be published here, because
//!   a name in it resolves nowhere near this process and nothing here answers on it.
//! * WHERE it is answered. The route that serves the integration claims the PATH this
//!   module composes ([`addressed_integration`], [`crate::service::captcha_integration`])
//!   at whatever authority a request reached this process at — so following the published
//!   URL loads the integration, and so does fetching the same path at any other address
//!   this emulator answers on, an operator's front end included.
//! * WHAT is served there. An address that answers nothing publishes no integration, so the
//!   documents the plane answers with are here ([`integration_asset`], served by
//!   [`crate::service::captcha_integration`]): the integration URL itself, which IS the
//!   address a page loads the integration from, the two entry points WAF's client application
//!   integration documents a page loading it by — `jsapi.js` for the CAPTCHA API and
//!   `challenge.js` for the challenge API — and an index naming them for a reader that opens
//!   the address in a browser.
//!
//! What the served script carries is what this emulator can BACK: the WAF token the document
//! already holds — the `aws-waf-token` cookie WAF's own scripts keep it in, which is the
//! cookie this service's data plane inspects ([`crate::service::edge`]) — the fetch that
//! carries that cookie, and the reading of the action header that plane stamps on a request it
//! intercepted. It acquires no token of its own: nothing in this emulator solves a CAPTCHA
//! puzzle or runs a challenge, which is the limit the data plane's own token inspection
//! already states, so the script reports a document that holds no token as holding none
//! rather than handing a client a value WAF never issued.

use super::*;

/// The label WAF serves the CAPTCHA and challenge JavaScript integration under, ahead of the
/// zone its names live in: the middle of every integration host AWS publishes
/// (`https://<id>.<region>.captcha-sdk.awswaf.com/<id>/`).
///
/// The one part of the published authority that is neither the integration's own id nor the
/// Region nor the zone the name sits in, so it is the fixed text
/// [`application_integration_url`] writes between them.
pub const CAPTCHA_SDK_LABEL: &str = "captcha-sdk";

/// The DNS zone AWS publishes those names IN: the one part of the published authority this
/// emulator CANNOT write, because nothing here resolves or answers on a name under it, so a
/// client handed one would fail to load the integration the answer says is there.
///
/// What stands in its place is the zone this emulator may announce a name of its own in
/// (`service_common::data_plane_addressing::announced_zone_of_authority`) — exactly as the
/// published name of a load balancer of this emulator carries that zone where Elastic Load
/// Balancing's own `amazonaws.com` stands.
pub const CAPTCHA_SDK_ZONE: &str = "awswaf.com";

/// The domain AWS serves the CAPTCHA and challenge JavaScript integration under
/// (`captcha-sdk.awswaf.com`), composed from the two parts above so the label the published
/// authority carries and the name the integration is known BY cannot drift apart.
///
/// Not an address this emulator publishes whole — see [`CAPTCHA_SDK_ZONE`]. What it IS is the
/// NAME of the integration, and so the name the account's own integration id is derived from
/// ([`captcha_integration_id`]), which is what keeps that id a property of the account rather
/// than of any one request.
fn captcha_sdk_domain() -> String {
    format!("{CAPTCHA_SDK_LABEL}.{CAPTCHA_SDK_ZONE}")
}

/// How many lowercase hex characters the integration id in
/// [`application_integration_url`] carries.
///
/// The id WAF publishes the CAPTCHA integration under is a SIX-byte id rendered as
/// hex, so the path segment is twelve characters wide. A client that splits the id
/// out of the URL — to build a script tag, a host allow-list entry or a CSP entry —
/// or that recovers the integration id from it, reads an id of that width, so that is
/// the width the URL is composed from.
pub const CAPTCHA_INTEGRATION_ID_LENGTH: usize = 12;

/// How many bytes of the account digest the id is rendered from: two lowercase hex
/// characters per byte.
const CAPTCHA_INTEGRATION_ID_BYTES: usize = CAPTCHA_INTEGRATION_ID_LENGTH / 2;

/// How many bytes the digest the id is drawn from carries, read off the digest type
/// itself rather than written out, so the bound below stays true of whichever digest
/// [`captcha_integration_id`] renders.
const CAPTCHA_DIGEST_BYTES: usize =
    <<::sha2::Sha256 as ::sha2::digest::OutputSizeUser>::OutputSize as ::sha2::digest::typenum::Unsigned>::USIZE;

/// The id is a whole number of bytes of a digest that HAS that many bytes, so the
/// slice [`captcha_integration_id`] renders is always there and always renders the
/// full width above.
const _: () = assert!(
    CAPTCHA_INTEGRATION_ID_BYTES <= CAPTCHA_DIGEST_BYTES
        && CAPTCHA_INTEGRATION_ID_LENGTH.is_multiple_of(2)
);

/// The id of this account's CAPTCHA integration: the path segment of
/// [`application_integration_url`], and the segment the plane that serves the integration
/// recognises a request for it by ([`addressed_integration`]).
///
/// An account's integration is not a resource a caller creates — nothing in this
/// model mints or names one — so the id is a PROPERTY of the account: the same
/// value on every call, derived from the account the emulator serves (the `sha2`
/// digest this crate renders every other derived value with), never from the
/// request that happens to ask for the URL.
pub fn captcha_integration_id() -> String {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(captcha_sdk_domain().as_bytes());
    hasher.update(::engine::emulator_account_id().as_bytes());
    let digest = hasher.finalize();
    ::hex::encode(&digest[..CAPTCHA_INTEGRATION_ID_BYTES])
}

/// The `ApplicationIntegrationURL` this account's clients load the JavaScript integration
/// from, for a call answered in `region` on the request `parts` of a process served at
/// `served_base` ([`::smithy_server_runtime::OperationContext::endpoint`]).
///
/// WAF hosts the integration per ACCOUNT and answers its URL whatever keys the account holds
/// — a client reads the URL from a listing BEFORE it mints its first key — so the integration
/// the URL names is the account's own on every call, and what the call moves is only WHERE
/// that integration is reached.
///
/// The published form is WAF's, label for label — `<id>.<region>.<captcha-sdk>.<zone>` with
/// `/<id>/` as the path — because the authority is what identifies the integration to the
/// client that reads it: a script element, a host allow-list entry or a CSP entry is keyed on
/// that name, and a client recovers the integration id and the Region from it. What varies is
/// the ZONE the name sits in and the port it carries, and only those: a URL an operation hands
/// a caller to FETCH LATER has to lead back to this emulator, so the name is announced in the
/// zone this emulator may announce a name of its own in and on the port this process answers
/// on — the emulator's own endpoint the request addressed, else the address this process is
/// served at, over the scheme that address is dialled over
/// (`service_common::data_plane_addressing`, the tree's one reading of the address this
/// emulator announces of its own, which is also what keeps a request that reached this process
/// through a front end published on the address that front end states the client dialled).
/// AWS's own [`CAPTCHA_SDK_ZONE`] is never published here: nothing in this emulator resolves
/// or answers on a name under it, and a client that followed one would fail to load the
/// integration the answer says is there.
///
/// Every part of the authority a call supplies is written as ONE DNS label
/// (`service_common::data_plane_addressing::dns_label`), so no value a request carries can
/// move the port or the path of the address this service publishes.
///
/// The PATH is AWS's own and the one this service SERVES the integration at
/// ([`integration_path`], [`addressed_integration`], [`integration_asset`],
/// [`crate::service::captcha_integration`]): the account's integration id as the single path
/// segment with its trailing `/`, claimed at whatever authority a fetch arrives at. So a
/// client that resolves the published name, that splits the id or the Region off it, that
/// appends one of the documented entry points, or that fetches the same path at this
/// emulator's own endpoint, reads and loads what it would on AWS.
pub fn application_integration_url(
    parts: &::http::request::Parts,
    served_base: &str,
    region: &str,
) -> String {
    use ::service_common::data_plane_addressing as addressing;

    let base = addressing::announced_emulator_base(parts, served_base);
    let announced = addressing::url_authority(&base);
    let scheme = base
        .split_once("://")
        .map_or(addressing::ANNOUNCED_SCHEME, |(scheme, _authority)| scheme);
    let host = integration_host(
        &captcha_integration_id(),
        region,
        &addressing::announced_zone_of_authority(announced),
    );
    // The port this emulator answers on, where the address it announces names one: the
    // integration is served at this process's front door, so a client dials the published
    // name on the port that door is open at. An address naming no port is dialled at the
    // scheme's own, so none is written.
    let authority = match addressing::addressed_port(Some(announced)) {
        Some(port) => format!("{host}:{port}"),
        None => host,
    };
    format!("{scheme}://{authority}{}", integration_path())
}

/// The HOST an integration of `integration_id` answered in `region` is published under, in
/// the zone this emulator announces its own names in (`zone`): the id as the leftmost label,
/// the Region, [`CAPTCHA_SDK_LABEL`], and the zone — the form AWS publishes with its own
/// [`CAPTCHA_SDK_ZONE`] standing where `zone` does.
///
/// The id and the Region are written as DNS labels, so what a call supplies cannot make the
/// published name address an authority the caller chose.
fn integration_host(integration_id: &str, region: &str, zone: &str) -> String {
    use ::service_common::data_plane_addressing::dns_label;

    format!(
        "{}.{}.{CAPTCHA_SDK_LABEL}.{zone}",
        dns_label(integration_id),
        dns_label(region)
    )
}

/// The request path this account's CAPTCHA integration is served at: the account's
/// integration id as the path segment and the trailing `/` a client appends an entry point
/// to.
///
/// Shared by the URL every operation publishes ([`application_integration_url`]) and by the
/// route that answers there ([`addressed_integration`]), so the address this service
/// publishes is the address it serves.
pub fn integration_path() -> String {
    format!("/{}/", captcha_integration_id())
}

/// The entry point a request `uri` asks this account's integration for — the path BELOW
/// [`integration_path`], empty for the integration URL itself — or `None` when the request
/// addresses no integration of this account.
///
/// The inverse of the composition above, read through the shared addressing module, so a URL
/// this service published resolves back to the integration it names. The id segment is the
/// account's own, so a path under any other first segment is not this plane's.
pub fn addressed_integration(uri: &str) -> Option<&str> {
    let path = ::service_common::request_path(uri);
    let (segment, within) = ::service_common::data_plane_addressing::first_segment(path)?;
    (segment == captcha_integration_id()).then(|| within.trim_start_matches('/'))
}

/// One document the integration serves: what it is, and the bytes a client loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationAsset {
    /// The media type the document is served as, read off the document's own name through
    /// the tree's one reading of that question
    /// (`service_common::web_media_type::media_type_of_path`) — a script served as anything
    /// else is not executed by a browser that loaded it.
    pub media_type: &'static str,
    /// The document itself.
    pub content: &'static str,
}

/// The entry point WAF's client application integration documents for the CAPTCHA
/// JavaScript API: the page loads `<integration URL>jsapi.js`.
const CAPTCHA_API_ENTRY_POINT: &str = "jsapi.js";

/// The entry point it documents for the challenge JavaScript API:
/// `<integration URL>challenge.js`.
const CHALLENGE_API_ENTRY_POINT: &str = "challenge.js";

/// The name the integration's own index is served under, which is where its media type is
/// read from; the index answers the integration URL itself, which carries no document name.
const INTEGRATION_INDEX_NAME: &str = "index.html";

/// Every document this integration serves: the entry point it is asked for, the name its
/// media type is read from, and the document.
///
/// The integration URL ITSELF (`""`, the URL with nothing appended) answers the client
/// script, because that URL is the integration: "the CAPTCHA application integration URL,
/// for use in your JavaScript implementation" is what a page loads, and a page that appends
/// either of the two entry points WAF documents loads the same integration. The index names
/// those entry points for a reader that opens the address in a browser. Everything else under
/// the integration is a document it does not publish.
const INTEGRATION_ASSETS: &[(&str, &str, &str)] = &[
    ("", CAPTCHA_API_ENTRY_POINT, INTEGRATION_CLIENT_SCRIPT),
    (
        CAPTCHA_API_ENTRY_POINT,
        CAPTCHA_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        CHALLENGE_API_ENTRY_POINT,
        CHALLENGE_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX,
    ),
];

/// The document the integration serves for the entry point `within`
/// ([`addressed_integration`]), or `None` for one it publishes nothing at.
pub fn integration_asset(within: &str) -> Option<IntegrationAsset> {
    INTEGRATION_ASSETS
        .iter()
        .find(|(entry_point, _, _)| *entry_point == within)
        .map(|(_, name, content)| IntegrationAsset {
            media_type: ::service_common::web_media_type::media_type_of_path(name),
            content,
        })
}

/// The integration's own index: the document the integration URL itself answers, naming the
/// entry points a page loads the integration by.
const INTEGRATION_INDEX: &str = "<!DOCTYPE html>\n\
    <html lang=\"en\">\n\
    <head><meta charset=\"utf-8\"><title>WAF client application integration</title></head>\n\
    <body>\n\
    <p>This address serves this account's WAF client application integration.</p>\n\
    <ul>\n\
    <li><a href=\"jsapi.js\">jsapi.js</a>: the CAPTCHA JavaScript API.</li>\n\
    <li><a href=\"challenge.js\">challenge.js</a>: the challenge JavaScript API.</li>\n\
    </ul>\n\
    </body>\n\
    </html>\n";

/// The client script the integration URL itself and both documented entry points serve.
///
/// A real script, loadable and runnable by the page that reads the integration URL out of an
/// API answer: it exposes the token this document holds, the fetch that carries it, and the
/// reading of the header the data plane stamps on a request it intercepted. It acquires no
/// token, for the reason the module docs give.
const INTEGRATION_CLIENT_SCRIPT: &str = r#"// The WAF client application integration served
// for this account. It carries the WAF token a document holds and reads what the web ACL in
// front of a protected resource answered; it issues no token of its own.
(function (scope) {
  "use strict";

  // The cookie WAF's own CAPTCHA and challenge scripts keep an acquired token in, and the
  // cookie a web ACL's token inspection reads a request's token out of.
  var TOKEN_COOKIE = "aws-waf-token";
  // The header WAF stamps on a response it served itself for a request a CAPTCHA or a
  // challenge action intercepted.
  var ACTION_HEADER = "x-amzn-waf-action";

  // The token this document holds, or null when it holds none.
  function storedToken() {
    var jar = (scope.document && scope.document.cookie) || "";
    var entries = jar.split(";");
    for (var index = 0; index < entries.length; index++) {
      var entry = entries[index];
      var split = entry.indexOf("=");
      if (split < 0) {
        continue;
      }
      if (entry.slice(0, split).trim() !== TOKEN_COOKIE) {
        continue;
      }
      var value = entry.slice(split + 1).trim();
      if (value.length > 0) {
        return decodeURIComponent(value);
      }
    }
    return null;
  }

  var integration = {
    // Whether this document holds a WAF token at all.
    hasToken: function () {
      return storedToken() !== null;
    },
    // The token this document holds. A document holding none is told so: this integration
    // mints no token, so it hands back no value WAF did not issue.
    getToken: function () {
      var token = storedToken();
      if (token === null) {
        return Promise.reject(new Error("this document holds no " + TOKEN_COOKIE));
      }
      return Promise.resolve(token);
    },
    // A fetch that carries this document's cookies, so the token travels with the request
    // and the web ACL in front of the resource inspects it.
    fetch: function (input, init) {
      var options = {};
      if (init) {
        for (var key in init) {
          if (Object.prototype.hasOwnProperty.call(init, key)) {
            options[key] = init[key];
          }
        }
      }
      options.credentials = "include";
      return scope.fetch(input, options);
    },
    // The action a web ACL took on a response this document already has, or null for a
    // response WAF did not serve itself.
    actionTaken: function (response) {
      var headers = response && response.headers;
      if (!headers || typeof headers.get !== "function") {
        return null;
      }
      return headers.get(ACTION_HEADER);
    }
  };

  scope.AwsWafIntegration = integration;
})(typeof globalThis === "object" ? globalThis : this);
"#;

/// Whether `web_acl` uses the client-application JavaScript integration, which is what
/// decides whether a read of it reports [`application_integration_url`].
///
/// `GetWebACLResponse$ApplicationIntegrationURL` is "the URL to use in SDK integrations
/// with Amazon Web Services managed rule groups … This is only populated if you are
/// using a rule group in your web ACL that integrates with your applications in this
/// way" — so the URL is reported for a web ACL that integrates with the application it
/// protects, and left out for one that does not. Two things make a web ACL one of those:
///
/// * it asks WAF to INJECT the JavaScript SDK into the responses of a protected resource
///   type (`AssociationConfig$ChallengeJavascriptSdkInjection`), which is the integration
///   carried out for the application rather than by it; or
/// * one of its rules runs a managed rule group that integrates with the application —
///   the intelligent-threat-mitigation groups, which acquire their tokens through that
///   SDK ([`ManagedRuleGroupDescriptor::is_advanced_managed_rule_set`]), the group kind
///   the member's own doc names (`AWSManagedRulesATPRuleSet`,
///   `AWSManagedRulesACFPRuleSet`).
///
/// The rule list is walked whole, nestings included ([`nested_statements`]), because a
/// managed rule group reference may sit inside one.
pub fn uses_application_integration(web_acl: &WebACL) -> bool {
    let injects_the_sdk = web_acl.association_config.as_ref().is_some_and(|config| {
        config
            .challenge_javascript_sdk_injection
            .as_ref()
            .is_some_and(|injection| !injection.is_empty())
    });
    if injects_the_sdk {
        return true;
    }
    // A rule group a Firewall Manager policy put in front of or behind this web ACL's
    // own rules runs here too, so a group of that kind integrates with the application
    // just as one of the account's own rules does.
    let managed_for_the_account = web_acl
        .pre_process_firewall_manager_rule_groups
        .iter()
        .chain(web_acl.post_process_firewall_manager_rule_groups.iter())
        .flatten()
        .filter_map(|group| {
            group
                .firewall_manager_statement
                .managed_rule_group_statement
                .as_ref()
        })
        .any(|managed| integrates_with_the_application(&managed.vendor_name, &managed.name));
    if managed_for_the_account {
        return true;
    }
    let mut pending: Vec<&Statement> = web_acl
        .rules
        .iter()
        .flatten()
        .map(|rule| &rule.statement)
        .collect();
    while let Some(statement) = pending.pop() {
        if statement
            .managed_rule_group_statement
            .as_deref()
            .is_some_and(|managed| {
                integrates_with_the_application(&managed.vendor_name, &managed.name)
            })
        {
            return true;
        }
        pending.extend(nested_statements(statement));
    }
    false
}

/// Whether the managed rule group a `(VendorName, Name)` pair names is one that
/// integrates with the protected application: a catalogued group that provides "an
/// advanced set of protections, such as the … rule groups that are used for WAF
/// intelligent threat mitigation"
/// ([`ManagedRuleGroupDescriptor::is_advanced_managed_rule_set`]), which are the groups
/// that acquire their tokens through the client application's SDK. A pair the catalogue
/// holds no group for names nothing that could integrate.
fn integrates_with_the_application(vendor_name: &str, name: &str) -> bool {
    managed_rule_group(vendor_name, name).is_some_and(|group| group.is_advanced_managed_rule_set)
}

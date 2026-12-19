// SPDX-License-Identifier: CC0-1.0

//! `CreateDnsSetupUrl`, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and what a record set's outcome reports is read back against the identity
//! record it was decided from.
//!
//! The rule these cases pin: the setup a request asks for is decided from the identity's
//! OWN record — one entry per record set the request supplied and none for a set it did not,
//! each `INCLUDED` while that set has something left to publish and `SKIPPED` with the reason
//! it has not — the URL is present only while at least one set is included and leads back to
//! this emulator, and a request the service cannot answer is refused with the modelled error
//! for its reason: a request asking for no set at all or naming an identity that is no domain
//! with `BadRequestException`, an identity the account does not hold with
//! `NotFoundException`, and a domain whose DNS provider offers no automatic setup with
//! `DnsSetupNotSupportedException`.
//!
//! The tables below span what the rule generalises over: each record-set block on its own and
//! several together, both mechanisms this service keeps records for before and after their
//! searches settle, an identity signing with a key of its own, both identity kinds, a domain
//! no DNS zone can cover, and every refusal leg.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, DNS_SETUP_INCLUDED, DNS_SETUP_SKIPPED, DNS_SETUP_SKIP_EXISTING_RECORD,
    DNS_SETUP_SKIP_EXTERNAL_KEY, DNS_SETUP_SKIP_NOT_CONFIGURED,
};

use crate::configuration_sets::{Reply, Ses};

/// The domain identity the cases ask for a setup for.
const DOMAIN: &str = "alpha.example.com";

/// A block asking for the open-and-click tracking record, which requires the subdomain the
/// record is published at.
fn tracking_block() -> Value {
    json!({"SubdomainPrefix": "track"})
}

/// A block asking for the BIMI record, which requires the logo the record points at.
fn bimi_block() -> Value {
    json!({"LogoUrl": "https://alpha.example.com/logo.svg"})
}

/// The emulator with `identity` created, and every transition the clock owes it held out of
/// reach so a case reading the state a mechanism starts in cannot race the span it falls due
/// in.
async fn with_identity(identity: &str, body: Option<Value>) -> Ses {
    let ses = Ses::new();
    let mut request = json!({"EmailIdentity": identity});
    if let Some(body) = body {
        for (name, value) in body.as_object().cloned().unwrap_or_default() {
            request[name] = value;
        }
    }
    let created = ses
        .call("POST", "/v2/email/identities", Some(request))
        .await;
    assert_eq!(
        created.status,
        200,
        "expected the identity {identity:?} to be created, got {} {:?}",
        created.status,
        created.message()
    );
    ses.with_store(|store| {
        let held = SystemTime::now() + Duration::from_secs(3600);
        if let Some(record) = store.identities.get_mut(&identity_key(identity)) {
            record.verification_due_at = held;
            if let Some(mail_from) = record.mail_from.as_mut() {
                mail_from.mx_lookup_due_at = held;
            }
        }
    });
    ses
}

async fn create_setup_url(ses: &Ses, identity: &str, body: Value) -> Reply {
    ses.call(
        "POST",
        &format!("/v2/email/identities/{identity}/dns-setup-url"),
        Some(body),
    )
    .await
}

/// The outcome and reason the reply reports for the record set `set`, as a pair — `("", "")`
/// where the reply reports no entry for it at all.
fn outcome(reply: &Reply, set: &str) -> (String, String) {
    let result = reply
        .pointer(&format!("/SetupRecords/{set}"))
        .unwrap_or(Value::Null);
    (
        result
            .get("Outcome")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        result
            .get("Reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

#[tokio::test]
async fn the_setup_reports_one_entry_for_each_record_set_the_request_supplied() {
    // `(case, the blocks the request supplies, the sets the reply must report)`.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("the DKIM records alone", json!({"Dkim": {}}), vec!["Dkim"]),
        (
            "the MAIL FROM records alone",
            json!({"MailFrom": {}}),
            vec!["MailFrom"],
        ),
        ("the DMARC record alone", json!({"Dmarc": {}}), vec!["Dmarc"]),
        (
            "the tracking record alone",
            json!({"Tracking": tracking_block()}),
            vec!["Tracking"],
        ),
        (
            "the BIMI record alone",
            json!({"Bimi": bimi_block()}),
            vec!["Bimi"],
        ),
        (
            "every record set at once",
            json!({
                "Dkim": {},
                "MailFrom": {},
                "Dmarc": {},
                "Tracking": tracking_block(),
                "Bimi": bimi_block(),
            }),
            vec!["Dkim", "MailFrom", "Dmarc", "Tracking", "Bimi"],
        ),
    ];
    for (case, body, expected) in cases {
        let ses = with_identity(DOMAIN, None).await;
        // Every requested set needs something left to publish for the case to be about
        // which sets the setup carries rather than about which ones the identity has
        // nothing for: the MAIL FROM records are the ones of a custom MAIL FROM domain, so
        // the identity is given one, with the search for its MX record still outstanding.
        ses.call(
            "PUT",
            &format!("/v2/email/identities/{DOMAIN}/mail-from"),
            Some(json!({"MailFromDomain": format!("mail.{DOMAIN}")})),
        )
        .await;
        ses.with_store(|store| {
            let held = SystemTime::now() + Duration::from_secs(3600);
            if let Some(mail_from) = store
                .identities
                .get_mut(&identity_key(DOMAIN))
                .and_then(|record| record.mail_from.as_mut())
            {
                mail_from.mx_lookup_due_at = held;
            }
        });
        let created = create_setup_url(&ses, DOMAIN, body).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {:?}",
            created.status,
            created.message()
        );
        let reported: Vec<String> = created
            .member("SetupRecords")
            .as_object()
            .map(|sets| sets.keys().cloned().collect())
            .unwrap_or_default();
        let mut reported_sorted = reported.clone();
        reported_sorted.sort();
        let mut expected_sorted: Vec<String> =
            expected.iter().map(|set| (*set).to_string()).collect();
        expected_sorted.sort();
        assert_eq!(
            reported_sorted, expected_sorted,
            "case {case:?}: expected one entry per supplied block, got {reported:?}"
        );
        // Nothing this identity holds says any of these records is already there, so every
        // requested set is in the setup and the URL is handed out.
        for set in &expected {
            assert_eq!(
                outcome(&created, set),
                (DNS_SETUP_INCLUDED.to_string(), String::new()),
                "case {case:?}: expected {set} in the setup, got {:?}",
                outcome(&created, set)
            );
        }
        let url = created
            .member("SetupUrl")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            url.contains(&format!("/v2/email/identities/{DOMAIN}/dns-setup"))
                && url.contains("X-Amz-Signature"),
            "case {case:?}: expected a signed address of this emulator, got {url:?}"
        );
    }
}

#[tokio::test]
async fn a_record_set_the_identity_has_nothing_to_publish_for_is_skipped() {
    let ses = with_identity(DOMAIN, None).await;

    // The MAIL FROM records are the ones of the identity's custom MAIL FROM domain, so an
    // identity that has none configured has nothing to publish for the set — and nothing is
    // included, so no URL is handed out.
    let unconfigured = create_setup_url(&ses, DOMAIN, json!({"MailFrom": {}})).await;
    assert_eq!(
        outcome(&unconfigured, "MailFrom"),
        (
            DNS_SETUP_SKIPPED.to_string(),
            DNS_SETUP_SKIP_NOT_CONFIGURED.to_string()
        ),
        "case no custom MAIL FROM domain: expected the set skipped, got {:?}",
        unconfigured.member("SetupRecords")
    );
    assert_eq!(
        unconfigured.member("SetupUrl"),
        Value::Null,
        "case no custom MAIL FROM domain: expected no URL when no set is included, got {:?}",
        unconfigured.member("SetupUrl")
    );

    // Configured and still waiting on its MX record, there is something to publish.
    ses.call(
        "PUT",
        &format!("/v2/email/identities/{DOMAIN}/mail-from"),
        Some(json!({"MailFromDomain": format!("mail.{DOMAIN}")})),
    )
    .await;
    ses.with_store(|store| {
        let held = SystemTime::now() + Duration::from_secs(3600);
        if let Some(mail_from) = store
            .identities
            .get_mut(&identity_key(DOMAIN))
            .and_then(|record| record.mail_from.as_mut())
        {
            mail_from.mx_lookup_due_at = held;
        }
    });
    let pending = create_setup_url(&ses, DOMAIN, json!({"MailFrom": {}})).await;
    assert_eq!(
        outcome(&pending, "MailFrom"),
        (DNS_SETUP_INCLUDED.to_string(), String::new()),
        "case a configured MAIL FROM domain: expected the set in the setup, got {:?}",
        pending.member("SetupRecords")
    );

    // Once Amazon SES has found the record, it already exists and Amazon SES keeps it.
    ses.with_store(|store| {
        let due = SystemTime::now() - Duration::from_secs(1);
        if let Some(mail_from) = store
            .identities
            .get_mut(&identity_key(DOMAIN))
            .and_then(|record| record.mail_from.as_mut())
        {
            mail_from.mx_lookup_due_at = due;
        }
    });
    let found = create_setup_url(&ses, DOMAIN, json!({"MailFrom": {}})).await;
    assert_eq!(
        outcome(&found, "MailFrom"),
        (
            DNS_SETUP_SKIPPED.to_string(),
            DNS_SETUP_SKIP_EXISTING_RECORD.to_string()
        ),
        "case the MX record found: expected the set skipped, got {:?}",
        found.member("SetupRecords")
    );
}

#[tokio::test]
async fn the_dkim_record_set_follows_the_identitys_own_dkim_setup() {
    // Easy DKIM's records are the ones Amazon SES published, so they are in the setup while
    // the search for them has not succeeded.
    let ses = with_identity(DOMAIN, None).await;
    let outstanding = create_setup_url(&ses, DOMAIN, json!({"Dkim": {}})).await;
    assert_eq!(
        outcome(&outstanding, "Dkim"),
        (DNS_SETUP_INCLUDED.to_string(), String::new()),
        "case the records not found: expected the set in the setup, got {:?}",
        outstanding.member("SetupRecords")
    );

    ses.with_store(|store| {
        let due = SystemTime::now() - Duration::from_secs(1);
        if let Some(record) = store.identities.get_mut(&identity_key(DOMAIN)) {
            record.verification_due_at = due;
        }
    });
    let found = create_setup_url(&ses, DOMAIN, json!({"Dkim": {}})).await;
    assert_eq!(
        outcome(&found, "Dkim"),
        (
            DNS_SETUP_SKIPPED.to_string(),
            DNS_SETUP_SKIP_EXISTING_RECORD.to_string()
        ),
        "case the records found: expected the set skipped, got {:?}",
        found.member("SetupRecords")
    );

    // An identity signing with a key of its own publishes no Amazon SES records at all.
    let byo = with_identity(
        "beta.example.com",
        Some(json!({
            "DkimSigningAttributes": {
                "DomainSigningSelector": "selector",
                "DomainSigningPrivateKey": "cHJpdmF0ZUtleQ==",
            }
        })),
    )
    .await;
    let external = create_setup_url(&byo, "beta.example.com", json!({"Dkim": {}})).await;
    assert_eq!(
        outcome(&external, "Dkim"),
        (
            DNS_SETUP_SKIPPED.to_string(),
            DNS_SETUP_SKIP_EXTERNAL_KEY.to_string()
        ),
        "case a key of the account's own: expected the set skipped, got {:?}",
        external.member("SetupRecords")
    );
}

#[tokio::test]
async fn the_setup_url_opens_the_records_amazon_ses_recommends() {
    let ses = with_identity(DOMAIN, None).await;
    ses.call(
        "PUT",
        &format!("/v2/email/identities/{DOMAIN}/mail-from"),
        Some(json!({"MailFromDomain": format!("mail.{DOMAIN}")})),
    )
    .await;
    ses.with_store(|store| {
        let held = SystemTime::now() + Duration::from_secs(3600);
        if let Some(mail_from) = store
            .identities
            .get_mut(&identity_key(DOMAIN))
            .and_then(|record| record.mail_from.as_mut())
        {
            mail_from.mx_lookup_due_at = held;
        }
    });
    let created = create_setup_url(
        &ses,
        DOMAIN,
        json!({
            "Dkim": {},
            "MailFrom": {},
            "Dmarc": {},
            "Tracking": tracking_block(),
            "Bimi": bimi_block(),
        }),
    )
    .await;
    let url = created
        .member("SetupUrl")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !url.is_empty(),
        "expected a setup URL, got {:?}",
        created.member("SetupRecords")
    );

    // The URL leads back to THIS emulator, so following it serves the records the setup
    // asks for: the identity's own DKIM tokens, its custom MAIL FROM domain's records, and
    // the records the request supplied the values for.
    let path = url
        .split_once("//")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, path)| format!("/{path}"))
        .unwrap_or_default();
    let opened = ses.call("GET", &path, None).await;
    assert_eq!(
        opened.status,
        200,
        "expected the setup URL to be served, got {} for {path:?}",
        opened.status
    );
    let page = opened.text_body().to_string();
    for expected in [
        "_domainkey",
        "dkim.amazonses.com",
        &format!("mail.{DOMAIN}"),
        "feedback-smtp.us-east-1.amazonses.com",
        "v=spf1 include:amazonses.com ~all",
        &format!("_dmarc.{DOMAIN}"),
        "v=DMARC1",
        &format!("track.{DOMAIN}"),
        &format!("default._bimi.{DOMAIN}"),
        "v=BIMI1",
    ] {
        assert!(
            page.contains(expected),
            "expected the page to carry {expected:?}, got {page:?}"
        );
    }

    // And the records a caller is handed are the ones for ITS Region: the same setup, created
    // and opened through calls signed for another Region, names that Region's own hosts.
    let elsewhere = Ses::new();
    elsewhere
        .call_in(
            "eu-west-1",
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": DOMAIN})),
        )
        .await;
    elsewhere
        .call_in(
            "eu-west-1",
            "PUT",
            &format!("/v2/email/identities/{DOMAIN}/mail-from"),
            Some(json!({"MailFromDomain": format!("mail.{DOMAIN}")})),
        )
        .await;
    let created_elsewhere = elsewhere
        .call_in(
            "eu-west-1",
            "POST",
            &format!("/v2/email/identities/{DOMAIN}/dns-setup-url"),
            Some(json!({"MailFrom": {}, "Tracking": tracking_block()})),
        )
        .await;
    let other_path = created_elsewhere
        .member("SetupUrl")
        .as_str()
        .unwrap_or_default()
        .split_once("//")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, path)| format!("/{path}"))
        .unwrap_or_default();
    let other_page = elsewhere
        .call_in("eu-west-1", "GET", &other_path, None)
        .await
        .text_body()
        .to_string();
    for (case, expected) in [
        ("the tracking redirect host", "r.eu-west-1.awstrack.me"),
        (
            "the MAIL FROM MX host",
            "feedback-smtp.eu-west-1.amazonses.com",
        ),
    ] {
        assert!(
            other_page.contains(expected),
            "case {case:?}: expected the record of the call's own Region, {expected:?}, got {other_page:?}"
        );
    }

    // And an identity no setup has been created for has nothing at that address.
    let other = with_identity("beta.example.com", None).await;
    let empty = other
        .call(
            "GET",
            &path.replace(DOMAIN, "beta.example.com"),
            None,
        )
        .await;
    assert_eq!(
        empty.status,
        404,
        "expected no page where no setup was created, got {}",
        empty.status
    );
}

#[tokio::test]
async fn a_request_this_operation_cannot_answer_is_refused() {
    let ses = with_identity(DOMAIN, None).await;
    ses.call(
        "POST",
        "/v2/email/identities",
        Some(json!({"EmailIdentity": "sender@alpha.example.com"})),
    )
    .await;
    ses.call(
        "POST",
        "/v2/email/identities",
        Some(json!({"EmailIdentity": "nowhere.invalid"})),
    )
    .await;

    // `(case, the identity addressed, the request body, the status and error shape)`.
    let cases: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "a request asking for no record set at all",
            DOMAIN,
            json!({}),
            400,
            "BadRequestException",
        ),
        (
            "an email address identity",
            "sender@alpha.example.com",
            json!({"Dkim": {}}),
            400,
            "BadRequestException",
        ),
        (
            "an identity this account does not hold",
            "gamma.example.com",
            json!({"Dkim": {}}),
            404,
            "NotFoundException",
        ),
        (
            "a domain no DNS zone can cover",
            "nowhere.invalid",
            json!({"Dkim": {}}),
            400,
            "DnsSetupNotSupportedException",
        ),
    ];
    for (case, identity, body, status, error) in cases {
        let refused = create_setup_url(&ses, identity, body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (status, error),
            "case {case:?}: expected HTTP {status} {error}, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert!(
            !refused.message().is_empty(),
            "case {case:?}: expected a refusal that says why, got {:?}",
            refused.message()
        );
    }
}

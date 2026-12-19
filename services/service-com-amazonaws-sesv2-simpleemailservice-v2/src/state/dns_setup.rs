// SPDX-License-Identifier: CC0-1.0

//! The DNS SETUP a domain identity can be handed to its DNS provider for approval: which of
//! the record sets a request asked for Amazon SES puts in the setup, which it leaves out and
//! why, and where the setup is opened.
//!
//! `CreateDnsSetupUrl` states what the outcome of each requested set depends on: "Amazon SES
//! skips a record set for one of the following reasons: the records already exist, and
//! Amazon SES keeps them. The records would conflict with records that Amazon SES manages, or
//! Amazon SES can't resolve the DNS name. The identity has nothing to publish for the set.
//! The identity doesn't use Easy DKIM for signing." Every one of those is a fact about the
//! identity's own record, so the outcomes are decided here, from that record, rather than in
//! the handler.
//!
//! Split out of the state module root so this one concern lives in its own file; every item
//! is re-exported from [`crate::state`], so a caller still reaches it as `crate::state::…`.

use super::*;

/// `DnsSetupRecordsOutcome$INCLUDED`: the record set is in the setup the URL opens.
pub const DNS_SETUP_INCLUDED: &str = "INCLUDED";

/// `DnsSetupRecordsOutcome$SKIPPED`: the record set is not, and the result says why.
pub const DNS_SETUP_SKIPPED: &str = "SKIPPED";

/// `DnsSetupSkipReason$EXISTING_RECORD`: "the records already exist, and Amazon SES keeps
/// them".
pub const DNS_SETUP_SKIP_EXISTING_RECORD: &str = "EXISTING_RECORD";

/// `DnsSetupSkipReason$NOT_CONFIGURED`: "the identity has nothing to publish for the set".
pub const DNS_SETUP_SKIP_NOT_CONFIGURED: &str = "NOT_CONFIGURED";

/// `DnsSetupSkipReason$EXTERNAL_KEY`: "the identity doesn't use Easy DKIM for signing".
pub const DNS_SETUP_SKIP_EXTERNAL_KEY: &str = "EXTERNAL_KEY";

/// How long the URL a caller opens at its DNS provider stays openable.
///
/// Amazon SES documents no validity for the setup URL, so the span is CHOSEN: it is what the
/// signature on the URL stops verifying after, long enough for a caller to open the page it
/// addresses and short enough that an address handed out once is not an address forever. It
/// is the span this service hands every address out for, so one service does not hand out
/// URLs on two clocks.
pub const DNS_SETUP_URL_EXPIRY: Duration = Duration::from_secs(5 * 60);

/// Where the setup of the identity `identity` names is opened, within this emulator.
///
/// The URL a caller opens later has to lead back to THIS emulator, so the setup is addressed
/// by a path of this service's own, naming the identity whose records the setup carries.
pub fn dns_setup_path(identity: &str) -> String {
    format!("/v2/email/identities/{identity}/{DNS_SETUP_PATH_LEAF}")
}

/// The last segment of [`dns_setup_path`], which is what tells a request for the setup from
/// a request for the operation that creates one (`…/dns-setup-url`).
pub const DNS_SETUP_PATH_LEAF: &str = "dns-setup";

/// The identity a request for a DNS setup page addresses, read from the decoded path
/// segments of its URL — or `None` when the request addresses no such page.
///
/// The counterpart of [`dns_setup_path`]: the route that serves the page resolves the
/// identity through this, so the address a setup is opened at and the address it was signed
/// for cannot come apart.
pub fn dns_setup_path_identity(segments: &[String]) -> Option<&str> {
    match segments {
        [api, resource, kind, identity, leaf]
            if api == "v2"
                && resource == "email"
                && kind == "identities"
                && leaf == DNS_SETUP_PATH_LEAF =>
        {
            Some(identity.as_str())
        }
        _ => None,
    }
}

/// What `CreateDnsSetupUrl` stored for the setup it created: which record sets the request
/// asked for, and the values the request supplied for the ones that carry any.
///
/// The operation CREATES a setup — the records a caller then reviews and approves at its DNS
/// provider — so what the request asked for is persisted on the identity the setup is for,
/// and the page the setup URL opens is rendered from it. A second call replaces it: the URL
/// addresses the identity's setup, and the latest request is what that setup asks for.
#[derive(Debug, Clone)]
pub struct DnsSetupRecord {
    /// Whether the request asked for the Easy DKIM records.
    pub dkim: bool,
    /// Whether the request asked for the custom MAIL FROM domain's records.
    pub mail_from: bool,
    /// Whether the request asked for the DMARC record.
    pub dmarc: bool,
    /// `DnsSetupTracking$SubdomainPrefix`, when the request asked for the open-and-click
    /// tracking record: "the subdomain that you specify".
    pub tracking_subdomain: Option<String>,
    /// `DnsSetupBimi$LogoUrl`, when the request asked for the BIMI record.
    pub bimi_logo_url: Option<String>,
    /// `DnsSetupBimi$CertificateUrl`, where the request supplied one.
    pub bimi_certificate_url: Option<String>,
    /// When the setup was created.
    pub created_at: SystemTime,
}

/// The MX record Amazon SES documents for a custom MAIL FROM domain: "a single MX record
/// with the value `10 feedback-smtp.<region>.amazonses.com`", where `<region>` is the Region
/// the identity is held in.
pub fn mail_from_mx_value(region: &str) -> String {
    format!("10 feedback-smtp.{region}.amazonses.com")
}

/// The SPF record Amazon SES documents for a custom MAIL FROM domain: "a TXT record with the
/// value `v=spf1 include:amazonses.com ~all`".
pub const MAIL_FROM_SPF_VALUE: &str = "v=spf1 include:amazonses.com ~all";

/// The DMARC record Amazon SES documents a domain publish at `_dmarc.<domain>`, in the
/// policy Amazon SES recommends starting from: "`v=DMARC1; p=none;`".
pub const DMARC_RECORD_VALUE: &str = "v=DMARC1; p=none;";

/// The name a DMARC record is published at, below the domain it is the policy of.
pub const DMARC_RECORD_LABEL: &str = "_dmarc";

/// The name a BIMI record is published at, below the domain it is the logo of.
pub const BIMI_RECORD_LABEL: &str = "default._bimi";

/// The host an open-and-click tracking CNAME points at for a call executing in `region`,
/// which is where Amazon SES serves the redirects of the subdomain the caller names.
///
/// Derived from the Region the call executes in, exactly as [`mail_from_mx_value`] is: the
/// record a caller is handed to publish is the one for ITS Region, and no Region is written
/// into it here.
pub fn tracking_redirect_host(region: &str) -> String {
    format!("r.{region}.awstrack.me")
}

/// The DNS record type a CNAME record carries, which is what every record Amazon SES asks a
/// domain to point at a host of its own is published as.
pub const CNAME_RECORD_TYPE: &str = "CNAME";

/// One DNS record of a setup: the name it is published at, its type, and its value.
pub type DnsSetupResourceRecord = (String, &'static str, String);

/// Every DNS record the setup `setup` asks for, for the identity `identity` held in
/// `region`.
///
/// Each record is the one Amazon SES documents for the mechanism its set covers, filled from
/// the identity's own record and from what the request supplied: the Easy DKIM CNAMEs from
/// the identity's own tokens, the MAIL FROM MX and SPF records from the domain the identity
/// is configured with, and the tracking CNAME from the subdomain the request named. A set
/// the identity has nothing to publish for contributes no record, which is the same reading
/// the outcomes above are decided by.
pub fn dns_setup_records(
    identity: &EmailIdentityRecord,
    setup: &DnsSetupRecord,
    region: &str,
) -> Vec<DnsSetupResourceRecord> {
    let domain = identity_domain(&identity.name);
    let mut records = Vec::new();
    // A set the response reported as SKIPPED contributes no record: what the page carries and
    // what `CreateDnsSetupUrl` answered are decided by the SAME reading of the identity's own
    // record, so the two cannot disagree about whether a set has anything left to publish.
    if setup.dkim && dkim_setup_outcome(identity).outcome == DNS_SETUP_INCLUDED {
        for token in &identity.dkim.tokens {
            records.push((
                format!("{token}.{DKIM_KEY_LABEL}.{domain}"),
                CNAME_RECORD_TYPE,
                format!("{token}.{DKIM_PUBLICATION_HOST}"),
            ));
        }
    }
    if setup.mail_from && mail_from_setup_outcome(identity).outcome == DNS_SETUP_INCLUDED {
        if let Some(mail_from) = identity.mail_from.as_ref() {
            records.push((
                mail_from.domain.clone(),
                MX_RECORD_TYPE,
                mail_from_mx_value(region),
            ));
            records.push((
                mail_from.domain.clone(),
                TXT_RECORD_TYPE,
                MAIL_FROM_SPF_VALUE.to_string(),
            ));
        }
    }
    if setup.dmarc {
        records.push((
            format!("{DMARC_RECORD_LABEL}.{domain}"),
            TXT_RECORD_TYPE,
            DMARC_RECORD_VALUE.to_string(),
        ));
    }
    if let Some(prefix) = setup.tracking_subdomain.as_deref() {
        records.push((
            format!("{prefix}.{domain}"),
            CNAME_RECORD_TYPE,
            tracking_redirect_host(region),
        ));
    }
    if let Some(logo_url) = setup.bimi_logo_url.as_deref() {
        let mut value = format!("v=BIMI1; l={logo_url};");
        if let Some(certificate_url) = setup.bimi_certificate_url.as_deref() {
            value = format!("v=BIMI1; l={logo_url}; a={certificate_url};");
        }
        records.push((
            format!("{BIMI_RECORD_LABEL}.{domain}"),
            TXT_RECORD_TYPE,
            value,
        ));
    }
    records
}

/// The DNS record type an MX record carries.
pub const MX_RECORD_TYPE: &str = "MX";

/// The DNS record type a TXT record carries.
pub const TXT_RECORD_TYPE: &str = "TXT";


/// How this service words `BadRequestException` for a request that asked for no record set
/// at all: "you must supply at least one of these blocks. If you don't, the request returns a
/// `BadRequestException`."
pub fn no_dns_setup_records_requested() -> String {
    "At least one record set must be specified.".to_string()
}

/// How this service words `BadRequestException` for an `EmailIdentity` that is not a domain:
/// "the `EmailIdentity` that you specify must be a domain identity in your account. If you
/// specify an email address identity, the request returns a `BadRequestException`."
pub fn dns_setup_requires_a_domain_identity(identity: &str) -> String {
    format!("{identity} is not a domain identity.")
}

/// How this service words `DnsSetupNotSupportedException` for a domain whose DNS provider
/// offers no automatic setup: "Amazon SES couldn't identify a provider that offers automatic
/// setup for the domain".
pub fn dns_setup_not_supported(domain: &str) -> String {
    format!("Amazon SES couldn't identify a DNS provider that supports automatic setup for {domain}.")
}

/// The outcome of the `Dkim` record set for the identity `identity`.
///
/// Easy DKIM's records are the ones Amazon SES published for the identity, so there is
/// something to put in the setup only while they are not already in place: an identity whose
/// DKIM search has succeeded has them, and Amazon SES "keeps them". An identity signing with
/// a key of its own publishes no Amazon SES records at all, which is the reason the enum
/// names for it.
pub fn dkim_setup_outcome(identity: &EmailIdentityRecord) -> crate::ops::types::DnsSetupRecordsResult {
    if identity.dkim.origin == DkimOrigin::External {
        return skipped(DNS_SETUP_SKIP_EXTERNAL_KEY);
    }
    if identity.dkim.status == SesStatus::Success {
        return skipped(DNS_SETUP_SKIP_EXISTING_RECORD);
    }
    included()
}

/// The outcome of the `MailFrom` record set for the identity `identity`.
///
/// The records of this set are the MX and SPF records of the identity's custom MAIL FROM
/// domain, so an identity that has no custom MAIL FROM domain configured "has nothing to
/// publish for the set", and one whose MX record Amazon SES has already found has them.
pub fn mail_from_setup_outcome(
    identity: &EmailIdentityRecord,
) -> crate::ops::types::DnsSetupRecordsResult {
    match identity.mail_from.as_ref() {
        None => skipped(DNS_SETUP_SKIP_NOT_CONFIGURED),
        Some(mail_from) if mail_from.status == SesStatus::Success => {
            skipped(DNS_SETUP_SKIP_EXISTING_RECORD)
        }
        Some(_) => included(),
    }
}

/// A requested record set that is in the setup.
pub fn included() -> crate::ops::types::DnsSetupRecordsResult {
    crate::ops::types::DnsSetupRecordsResult {
        outcome: DNS_SETUP_INCLUDED.to_string(),
        // "When a set is skipped, the field also reports the reason": a set that was not
        // skipped was skipped for no reason, so the member is absent.
        reason: None,
    }
}

/// A requested record set that is not in the setup, with the reason it was left out.
pub fn skipped(reason: &str) -> crate::ops::types::DnsSetupRecordsResult {
    crate::ops::types::DnsSetupRecordsResult {
        outcome: DNS_SETUP_SKIPPED.to_string(),
        reason: Some(reason.to_string()),
    }
}

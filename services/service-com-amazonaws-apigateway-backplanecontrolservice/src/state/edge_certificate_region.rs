// SPDX-License-Identifier: CC0-1.0

//! WHERE the certificate an EDGE-OPTIMIZED custom domain name presents has to live.
//!
//! An edge-optimized custom domain name is served by the CloudFront distribution API Gateway
//! puts in front of it — `DomainName$distributionDomainName` is "the domain name of the Amazon
//! CloudFront distribution associated with this custom domain name for an edge-optimized
//! endpoint" — and a distribution reads the certificate it presents from ONE Region
//! ([`CERTIFICATE_REGION`]). A certificate held anywhere else could never be attached to that
//! distribution, so a record configured to present one could never complete a handshake: the
//! request is refused as the bad request it is, before anything is minted, opened or stored.
//!
//! It is a fact about the ENDPOINT, not about one call, so the create and the patch read it
//! here, from the pair that decides it — the endpoint type the record resolved to and the ARN
//! of the certificate THAT endpoint presents (`certificateArn`, "the reference to an Amazon Web
//! Services-managed certificate that will be used by edge-optimized endpoint or private
//! endpoint for this domain name").
//!
//! The other endpoint types are not held to it, and for the reason this one is: a `REGIONAL`
//! record is served by the Region's own API Gateway endpoint and a `PRIVATE` one through the
//! VPC endpoints its configuration names, so neither reads its certificate through a
//! distribution and neither is bound to that Region.
//!
//! Nothing here reaches Certificate Manager: whether the certificate has been ISSUED is that
//! service's answer ([`super::acm_certificate_state`]), and WHERE the ARN says it lives is
//! readable from the ARN itself.

/// The one Region an edge-optimized custom domain name's certificate is read from.
///
/// A CloudFront distribution reads the certificate it presents from this Region alone, and an
/// edge-optimized domain name is served by one (see this module's documentation).
pub const CERTIFICATE_REGION: &str = "us-east-1";

/// Why the certificate `certificate_arn` cannot be presented by an edge-optimized endpoint, as
/// the text a `BadRequestException` (HTTP 400) states it with.
///
/// The ARN is the request's own value and the sentence around it is fixed, so a caller is told
/// which value was refused and which Region it has to name.
fn certificate_region_refusal(certificate_arn: &str) -> String {
    format!(
        "Invalid certificate ARN: {certificate_arn}. Certificate must be in \
         '{CERTIFICATE_REGION}'."
    )
}

/// Hold a record served by `endpoint_type` and presenting the certificate `certificate_arn`
/// names to the Region that endpoint reads certificates from.
///
/// `Ok(())` for every record no distribution serves — a `REGIONAL` or `PRIVATE` one — and for
/// an edge-optimized record whose certificate is held in [`CERTIFICATE_REGION`]. A certificate
/// ARN naming NO Region at all (the Region field of a partition-global ARN is empty) is
/// reachable from every Region and is not refused on this ground, and a value that is no
/// readable ARN is left to the form check that owns that refusal
/// ([`super::require_certificate_arn`]), which every caller makes first.
///
/// `Err` carries the sentence for the operation's `BadRequestException`.
pub fn require_edge_certificate_region(
    endpoint_type: &str,
    certificate_arn: Option<&str>,
) -> Result<(), String> {
    if endpoint_type != super::EDGE_ENDPOINT_TYPE {
        return Ok(());
    }
    let Some(certificate_arn) = certificate_arn.map(str::trim).filter(|arn| !arn.is_empty()) else {
        return Ok(());
    };
    let Some(region) = ::service_common::arn::parse_of(certificate_arn, "acm")
        .map(|arn| arn.region)
        .filter(|region| !region.is_empty())
    else {
        return Ok(());
    };
    if region == CERTIFICATE_REGION {
        return Ok(());
    }
    Err(certificate_region_refusal(certificate_arn))
}

#[cfg(test)]
mod tests {
    use super::{require_edge_certificate_region, CERTIFICATE_REGION};
    use crate::state::{EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE, REGIONAL_ENDPOINT_TYPE};

    /// The ARN of a Certificate Manager certificate in `region`, in the form the member's own
    /// pattern states (`arn:aws:acm:<region>:<account>:certificate/<id>`).
    fn certificate(region: &str) -> String {
        format!("arn:aws:acm:{region}:000000000000:certificate/11111111-2222-3333-4444-555555555555")
    }

    /// Only an edge-optimized record is held to the distribution's Region, and only the
    /// certificate THAT endpoint presents decides it.
    #[test]
    fn only_an_edge_record_is_held_to_the_distribution_region() {
        // (case, endpoint type, the `certificateArn` the record would carry, refused?)
        let rows: Vec<(&str, &str, Option<String>, bool)> = vec![
            (
                "an edge record with a certificate of another Region",
                EDGE_ENDPOINT_TYPE,
                Some(certificate("us-west-2")),
                true,
            ),
            (
                "an edge record with a certificate of a third Region",
                EDGE_ENDPOINT_TYPE,
                Some(certificate("eu-west-3")),
                true,
            ),
            (
                "an edge record with a certificate of the distribution's Region",
                EDGE_ENDPOINT_TYPE,
                Some(certificate(CERTIFICATE_REGION)),
                false,
            ),
            (
                "an edge record naming no certificate at all",
                EDGE_ENDPOINT_TYPE,
                None,
                false,
            ),
            (
                "an edge record whose member is blank",
                EDGE_ENDPOINT_TYPE,
                Some("   ".to_string()),
                false,
            ),
            (
                "an edge record naming a partition-global certificate",
                EDGE_ENDPOINT_TYPE,
                Some("arn:aws:acm::000000000000:certificate/abc".to_string()),
                false,
            ),
            (
                "an edge record naming a value that is no ARN",
                EDGE_ENDPOINT_TYPE,
                Some("not-an-arn".to_string()),
                false,
            ),
            (
                "a regional record with a certificate of another Region",
                REGIONAL_ENDPOINT_TYPE,
                Some(certificate("us-west-2")),
                false,
            ),
            (
                "a private record with a certificate of another Region",
                PRIVATE_ENDPOINT_TYPE,
                Some(certificate("ap-southeast-2")),
                false,
            ),
        ];
        for (case, endpoint_type, certificate_arn, refused) in rows {
            let read =
                require_edge_certificate_region(endpoint_type, certificate_arn.as_deref());
            assert_eq!(
                read.is_err(),
                refused,
                "case {case:?}: expected refused={refused}, got {read:?}"
            );
        }
    }

    /// The sentence a refusal carries: the fixed text around the ARN the request named, and
    /// the Region a distribution reads certificates from.
    #[test]
    fn the_refusal_names_the_requested_arn_and_the_region() {
        for region in ["us-west-2", "eu-central-1", "ap-northeast-1"] {
            let arn = certificate(region);
            let read = require_edge_certificate_region(EDGE_ENDPOINT_TYPE, Some(arn.as_str()));
            let expected = format!(
                "Invalid certificate ARN: {arn}. Certificate must be in '{CERTIFICATE_REGION}'."
            );
            assert_eq!(
                read.as_ref().err().map(String::as_str),
                Some(expected.as_str()),
                "case {region:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}

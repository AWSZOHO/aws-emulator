// SPDX-License-Identifier: CC0-1.0

//! Whether the certificate a request NAMES is one the ACCOUNT holds — which is not this
//! service's to say.
//!
//! `AssociateCertificateRequest$certificateIdentifier` is "the Amazon Resource Name (ARN) of
//! the ACM certificate", and the certificate it names is another service's resource:
//! `acm:RequestCertificate` and `acm:ImportCertificate` create one and
//! `acm:DescribeCertificate` reports it. So this service keeps no list of which certificates
//! exist — it ASKS the service that owns them, through the one reading of that question this
//! endpoint already has, the Elastic Load Balancing v2 resolver
//! (`…elasticloadbalancingv2…::state::certificate_resolution`), which its siblings resolve a
//! listener's certificate through too. Nothing about a certificate is held or derived here.
//!
//! The transport is the emulator's own in-process callback, so no socket is opened, no name
//! is resolved and nothing leaves the process. Nothing is cached: two reads of one ARN ask
//! twice, so a certificate imported between them is seen.
//!
//! A service that did not ANSWER establishes nothing, so its silence reads as "held" rather
//! than refusing a call for want of another service — the same reading this endpoint gives
//! the silence of the service that owns subnets ([`super::network_placement`]).

use ::smithy_server_runtime::OperationContext;

use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::ops::types::Certificate;
use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

/// Whether the service that owns certificates reports that it holds NONE under
/// `certificate_identifier`.
///
/// `true` only on that service's own answer that there is no such certificate — the value
/// names nothing it could hold a certificate under, or it holds none under it. A
/// certificate it reports in any state at all, and a question it did not answer, are both
/// `false`: neither establishes that the account does not hold the certificate.
pub async fn certificate_is_absent(
    ctx: &OperationContext<'_>,
    certificate_identifier: &str,
) -> bool {
    let named = [Certificate {
        certificate_arn: Some(certificate_identifier.to_string()),
        ..Default::default()
    }];
    matches!(
        elb::unusable_certificate(ctx, &named).await,
        Some((_, elb::CertificateDefect::Absent))
    )
}

// SPDX-License-Identifier: CC0-1.0

//! A DECLARATION that leaves out a wrapper structure the owning API nests: the in-transit
//! encryption settings of an `AWS::EMRContainers::SecurityConfiguration`, stated where Amazon EMR
//! on EKS holds the wrapper rather than inside it.
//!
//! RULE: a resource type's property names are the owning API's members with an upper-cased
//! initial, and a type's schema may FLATTEN a wrapper structure that API nests — stating the member
//! the wrapper holds directly — so each declared member is carried onto the API member of that name
//! AT THE PLACE that API nests it, and the resource a client reads back carries it there. A member
//! carried where the declaration happened to state it would reach the create as a member the
//! structure does not have and be carried nowhere at all, leaving a configuration the stack
//! reported created without the settings its template declared.
//!
//! The rows differ along WHICH wrapper the declaration leaves out — the encryption configuration,
//! the in-transit configuration inside it — and the end-to-end read is that service's own
//! `DescribeSecurityConfiguration`, so what is asserted is what a client that deploys the template
//! and then calls EMR on EKS observes.
//!
//! `emr_containers_estate_provisioning.rs` owns the fully-nested spelling and everything else about
//! these two types; what this adds is the flattened one.

use serde_json::{json, Value};

use crate::emr_containers_virtual_cluster_provisioning::{emr_containers, emulator};
use crate::harness::{create_stack, settled_stack, stack_event_reasons, xml_text, REGION};
use crate::stack_lifecycle::output_value;

/// The type under test and the logical id each template declares it under.
const SECURITY_CONFIGURATION: &str = "AWS::EMRContainers::SecurityConfiguration";
const LOGICAL_ID: &str = "Config";

/// The `StackStatus` a completed create reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The in-transit certificate settings every row declares, wherever it declares them, and the
/// Lake Formation session tag beside them.
const CERTIFICATE_PROVIDER_TYPE: &str = "PEM";
const SESSION_TAG_VALUE: &str = "flattened-session";

/// The certificate structure every row states, which the owning API holds under
/// `authorizationConfiguration.encryptionConfiguration.inTransitEncryptionConfiguration`.
fn certificate_configuration() -> Value {
    json!({ "CertificateProviderType": CERTIFICATE_PROVIDER_TYPE })
}

/// The Lake Formation half every row states, so each row carries a member that is in its nested
/// place beside the one that is not.
fn lake_formation_configuration() -> Value {
    json!({ "AuthorizedSessionTagValue": SESSION_TAG_VALUE })
}

/// The security configuration data each row declares: the same settings, with `wrappers` of the
/// API's nesting left out.
fn rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the encryption wrapper stated beside the authorization configuration",
            json!({
                "AuthorizationConfiguration": {
                    "LakeFormationConfiguration": lake_formation_configuration()
                },
                "EncryptionConfiguration": {
                    "InTransitEncryptionConfiguration": {
                        "TlsCertificateConfiguration": certificate_configuration()
                    }
                }
            }),
        ),
        (
            "the encryption wrapper left out altogether",
            json!({
                "AuthorizationConfiguration": {
                    "LakeFormationConfiguration": lake_formation_configuration(),
                    "InTransitEncryptionConfiguration": {
                        "TlsCertificateConfiguration": certificate_configuration()
                    }
                }
            }),
        ),
        (
            "the certificate structure stated at the top of the document",
            json!({
                "LakeFormationConfiguration": lake_formation_configuration(),
                "TlsCertificateConfiguration": certificate_configuration()
            }),
        ),
    ]
}

#[tokio::test]
async fn a_flattened_declaration_is_carried_to_the_place_that_api_nests_it() {
    for (index, (case, data)) in rows().into_iter().enumerate() {
        let router = emulator();
        let stack = format!("emr-containers-flattened-{index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                LOGICAL_ID: {
                    "Type": SECURITY_CONFIGURATION,
                    "Properties": {
                        "Name": format!("flattened-config-{index}"),
                        "SecurityConfigurationData": data
                    }
                }
            },
            "Outputs": { "Id": { "Value": { "Fn::GetAtt": [LOGICAL_ID, "Id"] } } }
        })
        .to_string();

        let (status, created) = create_stack(&router, &stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let body = settled_stack(case, &router, REGION, &stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {body} with failure reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let id = output_value(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: no Id output in {body}"));

        let (code, answered) =
            emr_containers(&router, "GET", &format!("/securityconfigurations/{id}"), None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected EMR on EKS to resolve {id:?}, got {code} with {answered}"
        );
        let data = &answered["securityConfiguration"]["securityConfigurationData"];
        assert_eq!(
            (
                data.pointer(
                    "/authorizationConfiguration/encryptionConfiguration\
                     /inTransitEncryptionConfiguration/tlsCertificateConfiguration\
                     /certificateProviderType"
                )
                .and_then(Value::as_str),
                data.pointer(
                    "/authorizationConfiguration/lakeFormationConfiguration\
                     /authorizedSessionTagValue"
                )
                .and_then(Value::as_str),
            ),
            (Some(CERTIFICATE_PROVIDER_TYPE), Some(SESSION_TAG_VALUE)),
            "case {case:?}: expected both members at the place that API nests them, got {answered}"
        );
    }
}

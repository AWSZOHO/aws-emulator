// SPDX-License-Identifier: CC0-1.0

//! The SIGNING BEHAVIOUR an origin access control may carry on a Lambda WEB FUNCTION origin,
//! end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rule under test is the one the model states on
//! `OriginAccessControlConfig$SigningBehavior`: `always-amz-auth` — "CloudFront signs all origin
//! requests with Amazon authentication headers … this value is only valid with Lambda-Web
//! origins" — so the KIND of origin a control fronts decides which signing behaviours it may
//! carry, and a control on a Lambda web function endpoint's origin carries that one and no
//! other. A call that would store any other behaviour on such an origin is refused
//! `IllegalOriginAccessConfiguration` (HTTP 400) with the Lambda-Web sentence and stores
//! nothing; the same configuration carrying `always-amz-auth` is accepted and reads back with
//! that `DomainName` and `OriginAccessControlId`.
//!
//! The rows differ along what the rule generalises over: every `SigningBehavior` the model
//! admits (`ORIGIN_ACCESS_CONTROL_SIGNING_BEHAVIORS_VALUES`), crossed with every spelling of an
//! origin address whose kind this emulator can place — a web function endpoint at the address
//! this emulator publishes its data plane at, at the reserved local addressing an announced
//! plane carries, and at the host form its own label gives; a Lambda FUNCTION URL, the other
//! kind of `lambda` origin, at each of those same three spellings; and another service's origin
//! entirely. The call that submits the configuration is varied too (`CreateDistribution`,
//! `CreateDistributionWithTags`, `UpdateDistribution`), since each stores a configuration its
//! caller submitted.
//!
//! The expected sentences are LITERALS here rather than the crate's own constants, so a constant
//! edited to some other wording fails this suite. The harness (the router and the request
//! helpers) is the distribution and origin access control suites', reused rather than copied;
//! the engine is kept because the record of WHAT answers at an address a service of this
//! emulator published lives on the SAME engine as this service's own records, and this suite
//! writes the records a Lambda Web Function's endpoints write there when they open their
//! listeners.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::ORIGIN_ACCESS_CONTROL_SIGNING_BEHAVIORS_VALUES;
use service_common::published_data_planes::{PublishedPlanes, LAMBDA_WEB_ENDPOINT_PLANE};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    call, create_distribution, emulator_with_engine, get_distribution, list_distributions,
    update_distribution, Answer, API_VERSION,
};
use crate::origin_access_control_lifecycle::create_control;

/// The AWS-managed cache policy `Managed-CachingOptimized`, which the default cache behaviour
/// of every configuration below names.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The one `SigningBehavior` a Lambda-Web origin's control carries.
const AMAZON_AUTHENTICATION: &str = "always-amz-auth";

/// The sentence `IllegalOriginAccessConfiguration` carries for a control on a Lambda-Web origin
/// signing it any other way.
const LAMBDA_WEB_SENTENCE: &str =
    "Illegal configuration: Lambda-Web origins require always-amz-auth signing behavior.";

/// The signing name every `lambda` origin of this emulator is published under, whichever kind
/// of plane it is: `LambdaWeb`'s `sigv4Name` and the Lambda control plane's are the one name.
const LAMBDA: &str = "lambda";

/// The address this emulator publishes one web function endpoint's own data plane at, and the
/// address it publishes one function URL at: a `host:port` of this machine, which is the class
/// of address nothing can read a service — let alone which kind of that service's planes — off
/// of, and so the class the engine-wide register exists for.
const PUBLISHED_WEB_ENDPOINT: &str = "127.0.0.1:38771";
const PUBLISHED_FUNCTION_URL: &str = "127.0.0.1:38772";

/// One origin address under test: how it is spelled, the `OriginAccessControlOriginType` whose
/// service answers there, and whether it is a Lambda WEB FUNCTION origin — the kind whose
/// control takes one signing behaviour alone.
struct Origin {
    case: &'static str,
    domain_name: &'static str,
    origin_type: &'static str,
    lambda_web: bool,
}

/// Every address spelling the rule is asserted over.
///
/// The three spellings of each `lambda` kind are the three this emulator can place an address
/// by: the `host:port` it published the resource's own plane at (resolved through the register
/// this suite writes), the reserved local addressing a plane announced at this emulator's shared
/// endpoint carries, and the host form the service's own label gives — `lambda-web` for a web
/// function endpoint, `lambda-url` for a function URL, both under the one `lambda` service. The
/// last row is another service's origin, which no reading of a Lambda kind may touch.
const ORIGINS: [Origin; 7] = [
    Origin {
        case: "a web function endpoint at the address this emulator publishes it at",
        domain_name: PUBLISHED_WEB_ENDPOINT,
        origin_type: LAMBDA,
        lambda_web: true,
    },
    Origin {
        case: "a web function endpoint at the local addressing an announced plane carries",
        domain_name: "127.0.0.1:9297/_aws/lambda-web/edge",
        origin_type: LAMBDA,
        lambda_web: true,
    },
    Origin {
        case: "a web function endpoint at the host form its own label gives",
        domain_name: "edge.lambda-web.us-east-1.on.aws",
        origin_type: LAMBDA,
        lambda_web: true,
    },
    Origin {
        case: "a function URL at the address this emulator publishes it at",
        domain_name: PUBLISHED_FUNCTION_URL,
        origin_type: LAMBDA,
        lambda_web: false,
    },
    Origin {
        case: "a function URL at the local addressing an announced plane carries",
        domain_name: "127.0.0.1:9297/_aws/lambda-url/0123456789abcdef0123456789abcdef",
        origin_type: LAMBDA,
        lambda_web: false,
    },
    Origin {
        case: "a function URL at the host AWS publishes",
        domain_name: "0123456789abcdef0123456789abcdef.lambda-url.us-east-1.on.aws",
        origin_type: LAMBDA,
        lambda_web: false,
    },
    Origin {
        case: "an Elemental MediaStore container endpoint",
        domain_name: "a1b2c3.data.mediastore.us-east-1.amazonaws.com",
        origin_type: "mediastore",
        lambda_web: false,
    },
];

/// One emulator whose register already holds the addresses a Lambda Web Function endpoint and a
/// Lambda function URL publish their own data planes at.
///
/// The two records are exactly what those services write when they open a listener: the web
/// function endpoint's names the KIND of plane beside the signing name
/// ([`LAMBDA_WEB_ENDPOINT_PLANE`]), the function URL's names the signing name alone — so the two
/// addresses differ in nothing a reader can see but that record.
fn emulator_with_published_lambda_planes() -> MultiServiceRouter {
    let (router, shared) = emulator_with_engine();
    let published = PublishedPlanes::of(&*shared).expect("the engine vends the register");
    published.publish_plane_kind(PUBLISHED_WEB_ENDPOINT, LAMBDA, LAMBDA_WEB_ENDPOINT_PLANE);
    published.publish(PUBLISHED_FUNCTION_URL, LAMBDA);
    router
}

/// One origin access control of `origin_type` signing with `signing_behavior`, created through
/// the API; answers `(Id, ETag)`.
async fn control(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    origin_type: &str,
    signing_behavior: &str,
) -> (String, String) {
    let body = format!(
        "<OriginAccessControlConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{name}</Name><Description>the Lambda-Web signing behaviour suite</Description>\
         <SigningProtocol>sigv4</SigningProtocol>\
         <SigningBehavior>{signing_behavior}</SigningBehavior>\
         <OriginAccessControlOriginType>{origin_type}</OriginAccessControlOriginType>\
         </OriginAccessControlConfig>"
    );
    let created = create_control(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected HTTP 201 from CreateOriginAccessControl, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {case}: the created control reports no Id"))
        .to_string();
    (id, created.header("etag").to_string())
}

/// The `DistributionConfig` XML for one custom origin at `domain_name` naming `control`.
/// Members follow the model's declaration order for `Origin`.
fn config_xml(reference: &str, comment: &str, domain_name: &str, control: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>primary</Id><DomainName>{domain_name}</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy>\
         <OriginSslProtocols><Quantity>1</Quantity><Items><SslProtocol>TLSv1.2</SslProtocol>\
         </Items></OriginSslProtocols></CustomOriginConfig>\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId></DefaultCacheBehavior>\
         <Comment>{comment}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>false</Enabled></DistributionConfig>"
    )
}

/// `POST /2020-05-31/distribution?WithTags`, whose payload wraps a `DistributionConfig` in a
/// `DistributionConfigWithTags`.
async fn create_distribution_with_tags(router: &MultiServiceRouter, config: &str) -> Answer {
    let body = format!(
        "<DistributionConfigWithTags \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{config}<Tags/>\
         </DistributionConfigWithTags>"
    );
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution?WithTags"),
        Some(&body),
        None,
    )
    .await
}

/// `DELETE /2020-05-31/origin-access-control/{Id}`.
async fn delete_control(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/origin-access-control/{id}"),
        None,
        Some(if_match),
    )
    .await
}

/// Assert `answer` is the refusal the rule states: HTTP 400, `IllegalOriginAccessConfiguration`
/// and the Lambda-Web sentence, which names nothing out of the request.
///
/// `named` is what the request CHOSE and the sentence may therefore carry nowhere: the control's
/// id and the origin's domain name. The signing behaviour is not among them, because the
/// sentence states the one behaviour such an origin takes as part of its own FIXED text — a case
/// submitting `always` is refused with a sentence that spells `always-amz-auth`.
fn assert_refused(answer: &Answer, case: &str, operation: &str, named: &[&str]) {
    assert_eq!(
        answer.status, 400,
        "case {case} ({operation}): expected HTTP 400 for a Lambda-Web origin signed another \
         way, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "IllegalOriginAccessConfiguration",
        "case {case} ({operation}): expected IllegalOriginAccessConfiguration, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let stated = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        stated, LAMBDA_WEB_SENTENCE,
        "case {case} ({operation}): expected the sentence {LAMBDA_WEB_SENTENCE:?}, got {stated:?}"
    );
    for value in named {
        assert!(
            !stated.contains(value),
            "case {case} ({operation}): expected nothing of the request in the sentence, got \
             {stated:?}"
        );
    }
}

/// The `(DomainName, OriginAccessControlId)` the stored configuration reports for its one
/// origin.
fn stored_origin(answer: &Answer, case: &str) -> (String, String) {
    let origin = answer
        .root()
        .at("DistributionConfig/Origins/Items")
        .and_then(|items| items.children_named("Origin").first().copied())
        .unwrap_or_else(|| panic!("case {case}: no origin in {}", answer.raw));
    (
        origin.text_at("DomainName").unwrap_or_default().to_string(),
        origin
            .text_at("OriginAccessControlId")
            .unwrap_or_default()
            .to_string(),
    )
}

/// RULE: a create admits a control on a Lambda WEB FUNCTION origin only while it signs with
/// Amazon authentication headers, refuses every other signing behaviour there with the Lambda-Web
/// sentence, and is untouched by the rule on every other kind of origin — over the whole cross
/// product of the model's signing behaviours and the address spellings an origin takes.
#[tokio::test]
async fn a_create_admits_only_amazon_authentication_signing_on_a_lambda_web_origin() {
    for signing_behavior in ORIGIN_ACCESS_CONTROL_SIGNING_BEHAVIORS_VALUES {
        for origin in &ORIGINS {
            // The model states where `always-amz-auth` may be used, not how CloudFront words a
            // refusal of it on another kind of origin, so this suite pins no outcome for that
            // pairing: it asserts the Lambda-Web rule, over which it is the accepted half.
            if *signing_behavior == AMAZON_AUTHENTICATION && !origin.lambda_web {
                continue;
            }
            let case = format!("a {signing_behavior} control on {}", origin.case);
            let router = emulator_with_published_lambda_planes();
            let (control_id, _etag) = control(
                &router,
                &case,
                "lambda-web-behavior",
                origin.origin_type,
                signing_behavior,
            )
            .await;
            let reference = format!("lambda-web-{signing_behavior}-{}", origin.origin_type);
            let comment = format!("the configuration of {case}");
            let config = config_xml(&reference, &comment, origin.domain_name, &control_id);

            let answered = create_distribution(&router, &config).await;
            if !origin.lambda_web || *signing_behavior == AMAZON_AUTHENTICATION {
                assert_eq!(
                    answered.status, 201,
                    "case {case}: expected HTTP 201 for a signing behaviour this kind of origin \
                     takes, got {} with {}",
                    answered.status, answered.raw
                );
                // The accepted configuration is STORED: the origin reads back with that address
                // and that control on it.
                let id = answered.root().text_at("Id").unwrap_or_default().to_string();
                let fetched = get_distribution(&router, &id).await;
                assert_eq!(
                    stored_origin(&fetched, &case),
                    (origin.domain_name.to_string(), control_id.clone()),
                    "case {case}: expected the stored origin to carry its address and control, \
                     got {}",
                    fetched.raw
                );
                continue;
            }

            let named = [control_id.as_str(), origin.domain_name];
            assert_refused(&answered, &case, "CreateDistribution", &named);
            // The tagging create runs the same create path, so it answers the same refusal.
            let with_tags = create_distribution_with_tags(&router, &config).await;
            assert_refused(&with_tags, &case, "CreateDistributionWithTags", &named);
            // And nothing was stored by either.
            let listed = list_distributions(&router, "").await;
            assert_eq!(
                listed.root().text_at("Quantity"),
                Some("0"),
                "case {case}: expected the refusals to create nothing, got {}",
                listed.raw
            );
        }
    }
}

/// RULE: an update is held to the same reading — an update that would leave a Lambda-Web origin
/// signed any other way is refused and changes nothing, and the update that signs it with Amazon
/// authentication headers lands.
///
/// Driven over each address spelling a web function endpoint's origin is reached at, and with
/// each of the behaviours such an origin does not take.
#[tokio::test]
async fn an_update_cannot_leave_a_lambda_web_origin_signed_another_way() {
    for origin in ORIGINS.iter().filter(|origin| origin.lambda_web) {
        for signing_behavior in ORIGIN_ACCESS_CONTROL_SIGNING_BEHAVIORS_VALUES
            .iter()
            .filter(|behavior| **behavior != AMAZON_AUTHENTICATION)
        {
            let case = format!("an update to {signing_behavior} over {}", origin.case);
            let router = emulator_with_published_lambda_planes();
            let (admitted, _admitted_etag) = control(
                &router,
                &case,
                "lambda-web-update-admitted",
                origin.origin_type,
                AMAZON_AUTHENTICATION,
            )
            .await;
            let (refused_control, _refused_etag) = control(
                &router,
                &case,
                "lambda-web-update-refused",
                origin.origin_type,
                signing_behavior,
            )
            .await;

            let reference = "lambda-web-update";
            let comment = "the configuration of an updated web function origin";
            let stored = config_xml(reference, comment, origin.domain_name, &admitted);
            let created = create_distribution(&router, &stored).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected HTTP 201 from CreateDistribution, got {} with {}",
                created.status, created.raw
            );
            let id = created.root().text_at("Id").unwrap_or_default().to_string();
            let etag = created.header("etag").to_string();

            let refused = update_distribution(
                &router,
                &id,
                &config_xml(reference, comment, origin.domain_name, &refused_control),
                Some(&etag),
            )
            .await;
            assert_refused(
                &refused,
                &case,
                "UpdateDistribution",
                &[refused_control.as_str(), origin.domain_name],
            );

            // The refused update changed nothing: the stored configuration still names the
            // control it was created with, at the version the create minted.
            let fetched = get_distribution(&router, &id).await;
            assert_eq!(
                fetched.header("etag"),
                etag,
                "case {case}: expected the refused update to leave the version at {etag}, got {:?}",
                fetched.header("etag")
            );
            assert_eq!(
                stored_origin(&fetched, &case),
                (origin.domain_name.to_string(), admitted.clone()),
                "case {case}: expected the stored origin to keep its own control, got {}",
                fetched.raw
            );

            // The same update, signing the origin the one way it takes, lands.
            let updated = update_distribution(&router, &id, &stored, Some(&etag)).await;
            assert_eq!(
                updated.status, 200,
                "case {case}: expected HTTP 200 from an update this origin's kind admits, got {} \
                 with {}",
                updated.status, updated.raw
            );
        }
    }
}

/// RULE: the accepted half is a stored association like any other — the control the web function
/// origin names is IN USE, so deleting it is refused `OriginAccessControlInUse` (409) while the
/// control nothing attached deletes.
///
/// The reads that follow the accept, which an emulator refusing the configuration outright never
/// reaches at all.
#[tokio::test]
async fn an_attached_lambda_web_control_is_in_use_and_an_unattached_one_deletes() {
    let case = "a web function origin fronted by an always-amz-auth control";
    let router = emulator_with_published_lambda_planes();
    let (attached, attached_etag) = control(
        &router,
        case,
        "lambda-web-attached",
        LAMBDA,
        AMAZON_AUTHENTICATION,
    )
    .await;
    let (unattached, unattached_etag) =
        control(&router, case, "lambda-web-unattached", LAMBDA, "always").await;

    let created = create_distribution(
        &router,
        &config_xml(
            "lambda-web-in-use",
            "the configuration of an attached web function origin",
            PUBLISHED_WEB_ENDPOINT,
            &attached,
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateDistribution, got {} with {}",
        created.status, created.raw
    );

    let refused = delete_control(&router, &attached, &attached_etag).await;
    assert_eq!(
        refused.status, 409,
        "case {case:?}: expected HTTP 409 for the attached control, got {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_code(),
        "OriginAccessControlInUse",
        "case {case:?}: expected OriginAccessControlInUse, got {:?} with {}",
        refused.error_code(),
        refused.raw
    );

    let removed = delete_control(&router, &unattached, &unattached_etag).await;
    assert_eq!(
        removed.status, 204,
        "case {case:?}: expected HTTP 204 for the control nothing attached, got {} with {}",
        removed.status, removed.raw
    );
}

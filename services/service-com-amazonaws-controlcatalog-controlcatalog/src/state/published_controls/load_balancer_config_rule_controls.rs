// SPDX-License-Identifier: CC0-1.0

//! The controls the catalog publishes over the AWS Config managed rules that govern a
//! workload's LOAD BALANCERS: which network a load balancer answers on, the TLS policy it
//! terminates a connection with, how it treats an ambiguous request before passing it
//! to the application behind it, and whether the load balancer and the listeners it
//! answers on are inventoried.
//!
//! One concern, one file: these rows are the load-balancer part of the catalog's AWS
//! Config surface, in the same [`super::ControlSeed`] form as every other table of rows
//! and read through the same [`super::published_controls`] iterator, so the published
//! table grows by concern rather than by growing one file without bound. Nothing here is
//! a special case — the handler and the seeder treat these rows exactly like the rows
//! beside them.
//!
//! A control exists in the catalog whether or not a recording happens to have shown it:
//! the catalog publishes one record per control it governs a surface with, so the rows the
//! catalog publishes over the load-balancing Config rules belong in this table whichever
//! page a client happens to walk. The rows this file adds are the members of that family
//! the table did not hold, recorded beside the ones it already did
//! (`ALB_WAF_ENABLED`, `ELBV2_ACM_CERTIFICATE_REQUIRED`,
//! `ALB_HTTP_DROP_INVALID_HEADER_ENABLED`, `ALB_HTTP_TO_HTTPS_REDIRECTION_CHECK`,
//! `ELB_LOGGING_ENABLED` and `ELB_TLS_HTTPS_LISTENERS_ONLY`).
//!
//! Where the values come from, as the parent module's header states for every row:
//!
//! * `implementation_identifier` is the AWS Config managed rule identifier that
//!   implements the control, which is also the value an `Implementations.Identifiers`
//!   filter selects the control by.
//! * `name` and `description` are the control's PUBLISHED text: the implementing managed
//!   rule's own published title and description, whose first sentence is the control's
//!   published name, reproduced and never re-worded.
//! * `designators` is empty on a row whose published `CONFIG.…` designator this crate does
//!   not record, because a designator is catalog content and a lookup key a client joins
//!   on, so one the catalog publishes but this crate does not record is left ABSENT rather
//!   than invented.
//! * `parameters` is empty on every row, because the parameters of a control an AWS Config
//!   managed rule implements are the RULE's input parameters, read through
//!   [`super::CONFIG_RULE_PARAMETERS`] — which is what makes a control over a rule whose
//!   input the caller must supply summarise its requirement as `REQUIRED`.
//! * `severity` is the severity the catalog publishes for the control. Where this crate
//!   holds no recorded severity of its own for a row, it carries the severity the catalog
//!   publishes for the recorded control over the SAME check on the other load balancer
//!   generation, noted on the row.
//! * `implements` names the common control in `super::super::published_ontology` the
//!   control implements, which is the COMMON_CONTROL mapping the catalog publishes for it
//!   and the objective whose framework cross-walk it inherits
//!   (`super::OBJECTIVE_FRAMEWORKS`).
//!
//! A control whose published catalog record — the opaque identifier its ARN carries and
//! the instant the catalog publishes as its release time — this crate records is listed in
//! [`PUBLISHED_LOAD_BALANCER_CATALOG_RECORDS`], read beside the parent table's records;
//! one it does not is served under an identifier minted from its slug and dated from that
//! same slug.

use super::*;

/// The controls the catalog publishes over the load-balancing AWS Config managed rules
/// named here.
pub(super) const PUBLISHED_LOAD_BALANCER_CONTROLS: &[ControlSeed] = &[
    // --- which network the load balancer answers on --------------------------
    ControlSeed {
        slug: "alb-internal-scheme-check",
        name: "Checks if an Application Load Balancer scheme is internal",
        description: "Checks if an Application Load Balancer scheme is internal. The rule \
                      is NON_COMPLIANT if configuration.scheme is not set to internal.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_INTERNAL_SCHEME_CHECK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the sixth of its detective controls over
        // Elastic Load Balancing, between `CONFIG.ELASTICLOADBALANCING.DT.5` over the
        // headers a load balancer drops and `CONFIG.ELASTICLOADBALANCING.DT.8` over its
        // HTTP listeners.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.6"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        // An internal scheme is what keeps the load balancer off the internet, which is
        // the common control every other control over public reachability implements.
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- the TLS a load balancer terminates a connection with ----------------
    ControlSeed {
        slug: "elb-acm-certificate-required",
        name: "This rule checks whether the Elastic Load Balancer(s) uses SSL \
               certificates provided by AWS Certificate Manager",
        description: "This rule checks whether the Elastic Load Balancer(s) uses SSL \
                      certificates provided by AWS Certificate Manager. You must use an \
                      SSL or HTTPS listener with your Elastic Load Balancer to use this \
                      rule.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ELB_ACM_CERTIFICATE_REQUIRED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the tenth of its detective controls over
        // Elastic Load Balancing.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.10"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "elb-predefined-security-policy-ssl-check",
        name: "Checks if your Classic Load Balancer SSL listeners use a predefined policy",
        description: "Checks if your Classic Load Balancer SSL listeners use a predefined \
                      policy. The rule is NON_COMPLIANT if the Classic Load Balancer \
                      HTTPS/SSL listener's policy does not equal the value of the \
                      predefinedPolicyName parameter.",
        behavior: DETECTIVE,
        // The severity the catalog publishes for the recorded control over the listeners
        // of the same load balancer generation (`elb-tls-https-listeners-only`).
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ELB_PREDEFINED_SECURITY_POLICY_SSL_CHECK"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "elb-custom-security-policy-ssl-check",
        name: "Checks if your Classic Load Balancer SSL listeners use a custom policy",
        description: "Checks if your Classic Load Balancer SSL listeners use a custom \
                      policy. The rule is only applicable if there are SSL listeners for \
                      the Classic Load Balancer.",
        behavior: DETECTIVE,
        // As on the predefined-policy control above: the severity the catalog publishes
        // for the recorded control over this generation's listeners.
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ELB_CUSTOM_SECURITY_POLICY_SSL_CHECK"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- how a load balancer treats an ambiguous request ---------------------
    ControlSeed {
        slug: "alb-desync-mode-check",
        name: "Checks if an Application Load Balancer (ALB) is configured with a user \
               defined desync mitigation mode",
        description: "Checks if an Application Load Balancer (ALB) is configured with a \
                      user defined desync mitigation mode. The rule is NON_COMPLIANT if \
                      ALB desync mitigation mode does not match with the user defined \
                      desync mitigation mode.",
        behavior: DETECTIVE,
        // The severity the catalog publishes for the recorded control over how the same
        // load balancer generation handles the requests reaching it
        // (`alb-http-drop-invalid-header-enabled`).
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_DESYNC_MODE_CHECK"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        // Settling an ambiguous request at the load balancer stops a request the
        // application behind it would otherwise have to interpret, which is the objective
        // the catalog's other controls over how a load balancer handles the requests
        // reaching it implement as well.
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "clb-desync-mode-check",
        name: "Checks if Classic Load Balancer (CLB) is configured with a user defined \
               Desync mitigation mode",
        description: "Checks if Classic Load Balancer (CLB) is configured with a user \
                      defined Desync mitigation mode. The rule is NON_COMPLIANT if CLB \
                      desync mitigation mode does not match with user defined desync \
                      mitigation mode.",
        behavior: DETECTIVE,
        // As on the Application Load Balancer control above: one check over the other
        // load balancer generation, published at that control's severity.
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLB_DESYNC_MODE_CHECK"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        governed_providers: AWS,
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- whether a load balancer and its listeners are inventoried -----------
    // The catalog publishes one control per surface a managed rule governs, so the rule
    // over the tags on a load balancer and the rule over the tags on its listeners are two
    // published controls, each under its own designator, identity and governed resource
    // type.
    ControlSeed {
        slug: "alb-tagged",
        name: "Checks if Application Load Balancers have tags",
        description: "Checks if Application Load Balancers have tags. Optionally, you can \
                      specify tag keys. The rule is NON_COMPLIANT if there are no tags or \
                      if the specified tag keys are not present. The rule does not check \
                      for tags starting with 'aws:'.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_TAGGED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the seventh of its detective controls over
        // Elastic Load Balancing, between `CONFIG.ELASTICLOADBALANCING.DT.6` over the
        // network an Application Load Balancer answers on and
        // `CONFIG.ELASTICLOADBALANCING.DT.8` over its HTTP listeners.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.7"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        // Parameterised by the implementing rule; see `super::CONFIG_RULE_PARAMETERS`.
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        // Tagging a load balancer is what makes it findable in an account's inventory,
        // which is the common control every other control over resource tagging implements.
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "alb-listener-tagged",
        name: "Checks if Application Load Balancer listeners have tags",
        description: "Checks if Application Load Balancer listeners have tags. \
                      Optionally, you can specify tag keys. The rule is NON_COMPLIANT if \
                      there are no tags or if the specified tag keys are not present. The \
                      rule does not check for tags starting with 'aws:'.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_LISTENER_TAGGED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fourth of its detective controls over
        // Elastic Load Balancing.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.4"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        // Parameterised by the implementing rule; see `super::CONFIG_RULE_PARAMETERS`.
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::Listener"],
        governed_providers: AWS,
        // Tagging a listener is what makes it findable in an account's inventory, which is
        // the common control every other control over resource tagging implements.
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
];

/// The published catalog record of every control in this file that this catalog records
/// one for, read together with [`super::PUBLISHED_CATALOG_RECORDS`].
///
/// Source and rule are the parent table's: the opaque identifier the control's published
/// ARN carries and the instant the catalog publishes as its release time are the catalog's
/// own published facts, derivable from neither the request nor the row, and one identifier
/// names the control for every caller, in every partition and on every run. A row this
/// table does not name is served under an identifier minted from its slug.
pub(super) const PUBLISHED_LOAD_BALANCER_CATALOG_RECORDS: &[PublishedCatalogRecord] = &[
    PublishedCatalogRecord {
        slug: "alb-internal-scheme-check",
        identifier: "5b7z25mxeg9slqbc518xu5sv0",
        release_time: Some(1_731_283_200),
    },
    PublishedCatalogRecord {
        slug: "elb-acm-certificate-required",
        identifier: "1e98pqwnhavm1drjqn1sc8mnr",
        release_time: Some(1_515_110_400),
    },
    PublishedCatalogRecord {
        slug: "alb-listener-tagged",
        identifier: "7w3d6udxnacn9hdgrhxu770i",
        release_time: Some(1_741_132_800),
    },
    PublishedCatalogRecord {
        slug: "alb-tagged",
        identifier: "a47tzg7i4roo5rk94ibqzs34i",
        release_time: Some(1_745_884_800),
    },
];

//! Non-secret settings, kept in code.
//!
//! zpay reads secrets from the environment (Stripe keys and webhook
//! secrets, `DATABASE_URL`, internal tokens; see
//! [`crate::config`]), plus the operator list `OPERATOR_IDENTITY_IDS`.
//! Everything else is a constant here, reviewed and
//! deployed like any other code change.
//!
//! - [`PRODUCTION`] is what <https://zpay.zero.tech> runs. Every build uses it
//!   unless it is compiled with the `local-dev` Cargo feature.
//! - [`LOCAL`] is for running the service on a developer machine:
//!   `cargo run -p zpay-service --features local-dev`.
//! - Tests build a [`crate::ServiceConfig`] directly with the values they need.
//!
//! Each field names the setting it replaces (the former environment variable);
//! logs and error messages still use those names. A value marked
//! `PLACEHOLDER` is unknown: it keeps its feature off until someone with the
//! real value fills it in.
//!
//! One exception, chosen by the user: the operators are the environment
//! variable `OPERATOR_IDENTITY_IDS`, not a constant here
//! ([`crate::operator_access`]).
//!
//! No Stripe id is kept here: [`STRIPE_PLANS`] names each plan, and the
//! service finds the plan's product and price in Stripe itself
//! ([`crate::stripe::plans`]).

use zpay_core::Plan;

use crate::service_access::ServiceCaller;
use crate::sign_in_redirect::RawRedirectSignIn;

// Deploy builds are release builds; developer settings never reach them.
#[cfg(all(feature = "local-dev", not(debug_assertions)))]
compile_error!("the `local-dev` feature is for debug builds on a developer machine only");

/// The non-secret settings of one deployment.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// `LISTEN_ADDR`: address the standalone binary listens on. The Vercel
    /// function binds the port Vercel gives it instead.
    pub listen_addr: &'static str,
    /// `MAX_BODY_BYTES`: largest accepted request body.
    pub max_body_bytes: usize,
    /// `REQUEST_TIMEOUT_SECONDS`: per-request timeout.
    pub request_timeout_seconds: u64,
    /// `AUTH_BASE_URL`: zero sign in (zauth), serving `/.well-known/jwks.json`
    /// and `/v1/auth/introspect`; also the legacy RS256 JWKS.
    pub auth_base_url: &'static str,
    /// `AUTH_ISSUER`: expected `iss` of zero sign in tokens; `None` means
    /// `auth_base_url`.
    pub auth_issuer: Option<&'static str>,
    /// `AUTH_AUDIENCE`: expected `aud` of zero sign in tokens.
    pub auth_audience: &'static str,
    /// The services allowed to call the service endpoints (`/v1/usage/*`,
    /// `/v1/credits/*-grant`) with a zauth token for `auth_audience`. Empty
    /// means no service. Replaces the `ZPAY_API_KEY` shared secret.
    pub service_callers: &'static [ServiceCaller],
    /// `ZERO_SIGN_IN_*`: the cross-site redirect sign-in. All `None` keeps it
    /// off; the console then offers its token sign-in only.
    pub zero_sign_in_redirect: RawRedirectSignIn<'static>,
    /// `FRONTEND_URL`: base Stripe Checkout and the Customer Portal return to.
    /// `None` makes checkout and portal routes answer 503.
    pub frontend_url: Option<&'static str>,
    /// `CORS_ORIGINS`: exact origins allowed cross-origin access. Empty allows
    /// none.
    pub cors_origins: &'static [&'static str],
    /// The subscription plans and how their Stripe products are found, in
    /// the live account and in the separate test account alike.
    pub stripe_plans: &'static [StripePlan],
    /// `BILLING_CHECK_ENABLED` + `BILLING_CHECK_ORIGIN`: the canonical HTTPS
    /// origin of the Stripe test-mode page `/operator/billing-check`. `None`
    /// keeps the page unmounted.
    pub billing_check_origin: Option<&'static str>,
    /// `ZOS_API_URL`: zOS API that receives Pro status changes. Used only when
    /// the secret `ZOS_API_INTERNAL_TOKEN` is set.
    pub zos_api_url: Option<&'static str>,
    /// The PostgreSQL schema that holds zpay's tables; every connection of the
    /// service and the Vercel function works in it
    /// ([`zpay_store::database`]).
    pub database_schema: &'static str,
}

/// The schema of zpay's tables in production's `neondb`, created by PR #82's
/// release (docs/configuration.md, Decisions).
pub const DATABASE_SCHEMA: &str = "zpay";

/// One subscription plan and how zpay finds its product in Stripe.
///
/// The product is the active one whose metadata `zpay_plan` is exactly
/// [`key`](Self::key) (after trimming spaces). When no product carries that
/// metadata, it is the untagged active product named [`name`](Self::name),
/// ignoring case. Its price is the product's default price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripePlan {
    /// Value of the product metadata `zpay_plan`; also the plan name callers
    /// send to `POST /v1/subscriptions/checkout`.
    pub key: &'static str,
    /// Product name matched (ignoring case) when no product is tagged.
    pub name: &'static str,
    /// The zpay plan a subscription to this product grants.
    pub plan: Plan,
    /// Whether checkout offers it. `false` only maps existing subscriptions.
    pub checkout: bool,
}

/// The metadata key on a Stripe product that names its zpay plan.
pub const PLAN_METADATA_KEY: &str = "zpay_plan";

/// The plans zpay sells, agreed with the user (docs/configuration.md, "Stripe
/// plans"). The live products are tagged `pro` (USD 20 a month), `crusader`
/// (USD 60) and `sage` (USD 200). `og_pro` is untagged and optional: it
/// only maps subscriptions on an earlier Pro product, if one exists, to Pro.
pub const STRIPE_PLANS: &[StripePlan] = &[
    StripePlan { key: "pro", name: "Pro", plan: Plan::Pro, checkout: true },
    StripePlan { key: "crusader", name: "Crusader", plan: Plan::Crusader, checkout: true },
    StripePlan { key: "sage", name: "Z Sage", plan: Plan::Sage, checkout: true },
    StripePlan { key: "og_pro", name: "OG Pro", plan: Plan::Pro, checkout: false },
];

/// Nothing set: the redirect sign-in is off.
const REDIRECT_SIGN_IN_OFF: RawRedirectSignIn<'static> = RawRedirectSignIn {
    authorize_url: None,
    client_id: None,
    redirect_uri: None,
    token_url: None,
};

/// The redirect sign-in values agreed with zauth
/// (docs/operator-sign-in.md#contract-shared-with-the-zauth-implementation).
/// Not used yet: put it in `PRODUCTION.zero_sign_in_redirect` once
/// zauth.zero.tech serves `/oauth/authorize` for the `zpay-operator` client.
pub const ZAUTH_REDIRECT_SIGN_IN: RawRedirectSignIn<'static> = RawRedirectSignIn {
    authorize_url: Some("https://zauth.zero.tech/oauth/authorize"),
    client_id: Some("zpay-operator"),
    redirect_uri: Some("https://zpay.zero.tech/operator/api/sign-in/callback"),
    token_url: None,
};

/// aura-gateway, the only service that calls zpay (docs/configuration.md,
/// "aura-gateway: calling zpay"). It authenticates with a zauth token whose
/// `sub` is this identity.
pub const AURA_GATEWAY: ServiceCaller = ServiceCaller {
    name: "aura-gateway",
    // aura-gateway's zauth service identity, registered in zauth's
    // `SERVICE_CLIENTS` for the `zpay` audience (posted by the user).
    identity_id: Some(AURA_GATEWAY_IDENTITY),
};

/// aura-gateway's zauth identity UUID: the `sub` of its `zpay` tokens.
pub const AURA_GATEWAY_IDENTITY: &str = "c6f4fde9-84f5-43c0-8080-d3ea50806d9c";

/// What <https://zpay.zero.tech> runs.
pub const PRODUCTION: Settings = Settings {
    listen_addr: "0.0.0.0:8080",
    max_body_bytes: 1024 * 1024,
    request_timeout_seconds: 30,
    // zauth serves its API and JWKS on the same origin as its sign-in page.
    auth_base_url: "https://zauth.zero.tech",
    // Written out though it equals `auth_base_url`. zauth's `JWT_ISSUER`
    // must be exactly this; its code default is `https://zid.zero.tech`.
    auth_issuer: Some("https://zauth.zero.tech"),
    auth_audience: "zpay",
    // The operators are not a setting: the user keeps them in the
    // `OPERATOR_IDENTITY_IDS` environment variable (`crate::operator_access`).
    service_callers: &[AURA_GATEWAY],
    zero_sign_in_redirect: REDIRECT_SIGN_IN_OFF,
    // zpay itself serves /checkout/success, /checkout/cancelled and the
    // Customer Portal's /portal/returned.
    frontend_url: Some("https://zpay.zero.tech"),
    // The operator console is same-origin; no browser app on another origin
    // is allowed.
    cors_origins: &[],
    // Products and prices are looked up in Stripe; see `STRIPE_PLANS`.
    stripe_plans: STRIPE_PLANS,
    // The test-mode billing check is not offered in production.
    billing_check_origin: None,
    zos_api_url: Some("https://zosapi.zero.tech"),
    database_schema: DATABASE_SCHEMA,
};

/// A developer machine: production's values, except that checkout returns
/// to the locally running service and it listens on loopback only.
pub const LOCAL: Settings = Settings {
    listen_addr: "127.0.0.1:8080",
    frontend_url: Some("http://localhost:8080"),
    zos_api_url: None,
    ..PRODUCTION
};

/// The settings this build runs with.
#[must_use]
pub const fn active() -> &'static Settings {
    if cfg!(feature = "local-dev") {
        &LOCAL
    } else {
        &PRODUCTION
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Settings, AURA_GATEWAY, AURA_GATEWAY_IDENTITY, LOCAL, PRODUCTION, STRIPE_PLANS,
        ZAUTH_REDIRECT_SIGN_IN,
    };
    use zpay_core::Plan;
    use crate::config::{is_exact_origin, ServiceConfig};
    use crate::operator_access::OperatorGrants;
    use crate::service_access::ServiceCallers;
    use crate::sign_in_redirect::RedirectSignInConfig;

    /// Operators come only from the environment: no settings constant can
    /// grant anyone the operator console.
    #[test]
    fn settings_grant_no_operator() {
        for settings in [&PRODUCTION, &LOCAL] {
            assert_eq!(
                ServiceConfig::from_settings(settings, false).operator_grants,
                OperatorGrants::default()
            );
        }
    }

    /// Every value in a settings constant passes the checks the service
    /// applies at startup, so a typo fails here instead of switching a
    /// feature off in production.
    fn assert_valid(settings: &Settings, name: &str) {
        assert!(
            ServiceCallers::parse(settings.service_callers).is_ok(),
            "{name}: service_callers"
        );
        for origin in settings.cors_origins {
            assert!(is_exact_origin(origin), "{name}: cors origin {origin}");
        }
        if let Some(origin) = settings.billing_check_origin {
            assert!(
                origin.starts_with("https://") && is_exact_origin(origin),
                "{name}: billing check origin"
            );
        }
        assert!(
            RedirectSignInConfig::from_values(
                &settings.zero_sign_in_redirect,
                settings.auth_base_url
            )
            .is_ok(),
            "{name}: zero_sign_in_redirect"
        );
        let config = ServiceConfig::from_settings(settings, false);
        assert_eq!(
            config.frontend_url.as_deref(),
            settings.frontend_url,
            "{name}: frontend_url"
        );
        assert_eq!(
            config.cors_origins.len(),
            settings.cors_origins.len(),
            "{name}: cors_origins"
        );
        // Sent unquoted in the connection's startup options.
        let schema = settings.database_schema;
        assert!(
            schema.starts_with(|c: char| c.is_ascii_lowercase())
                && schema.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "{name}: database_schema"
        );
        assert_eq!(config.database_schema, schema, "{name}: database_schema");
    }

    /// The metadata values the user set on the live products. Changing one
    /// silently unmaps a plan, so it is pinned here.
    #[test]
    fn stripe_plans_match_the_agreed_metadata() {
        let plans: Vec<_> = STRIPE_PLANS
            .iter()
            .map(|p| (p.key, p.name, p.plan.clone(), p.checkout))
            .collect();
        assert_eq!(
            plans,
            [
                ("pro", "Pro", Plan::Pro, true),
                ("crusader", "Crusader", Plan::Crusader, true),
                ("sage", "Z Sage", Plan::Sage, true),
                ("og_pro", "OG Pro", Plan::Pro, false),
            ]
        );
        assert_eq!(PRODUCTION.stripe_plans, STRIPE_PLANS);
    }

    #[test]
    fn settings_constants_are_valid() {
        assert_valid(&PRODUCTION, "PRODUCTION");
        assert_valid(&LOCAL, "LOCAL");
    }

    #[test]
    fn production_points_at_zpay_and_zero_sign_in() {
        assert_eq!(PRODUCTION.auth_base_url, "https://zauth.zero.tech");
        assert_eq!(PRODUCTION.auth_issuer, Some("https://zauth.zero.tech"));
        assert_eq!(PRODUCTION.auth_audience, "zpay");
        assert_eq!(PRODUCTION.frontend_url, Some("https://zpay.zero.tech"));
        assert_eq!(PRODUCTION.cors_origins.len(), 0);
        assert!(PRODUCTION.billing_check_origin.is_none());
        assert_eq!(PRODUCTION.database_schema, "zpay");
    }

    #[test]
    fn production_lets_in_only_aura_gateway() {
        assert_eq!(PRODUCTION.service_callers, &[AURA_GATEWAY]);
        assert_eq!(AURA_GATEWAY.name, "aura-gateway");
        // The identity the user posted for aura-gateway; changing it locks
        // aura-gateway out of billing, so it is pinned here.
        assert_eq!(
            AURA_GATEWAY.identity_id,
            Some("c6f4fde9-84f5-43c0-8080-d3ea50806d9c")
        );
        let gateway = uuid::Uuid::parse_str(AURA_GATEWAY_IDENTITY).unwrap();
        for settings in [&PRODUCTION, &LOCAL] {
            let config = ServiceConfig::from_settings(settings, false);
            assert_eq!(config.service_callers.name_of(gateway), Some("aura-gateway"));
            assert_eq!(config.service_callers.name_of(uuid::Uuid::nil()), None);
        }
    }

    #[test]
    fn production_frontend_url_survives_a_live_stripe_key() {
        let config = ServiceConfig::from_settings(&PRODUCTION, true);
        assert_eq!(
            config.frontend_url.as_deref(),
            Some("https://zpay.zero.tech")
        );
    }

    #[test]
    fn prepared_redirect_sign_in_is_valid() {
        let config =
            RedirectSignInConfig::from_values(&ZAUTH_REDIRECT_SIGN_IN, PRODUCTION.auth_base_url)
                .unwrap()
                .unwrap();
        assert_eq!(
            config.token_url().as_str(),
            "https://zauth.zero.tech/v1/oauth/token"
        );
    }
}

//! The operators come from the `OPERATOR_IDENTITY_IDS` environment variable.
//!
//! This file holds a single test on purpose: it changes the process
//! environment, and a test binary of its own keeps that away from other tests.

use uuid::Uuid;
use z_billing_service::config::ServiceConfig;
use z_billing_service::operator_access::{
    InvalidOperatorIds, OperatorGrants, OPERATOR_IDENTITY_IDS,
};

const A: &str = "33333333-3333-4333-8333-333333333333";
const B: &str = "44444444-4444-4444-8444-444444444444";

fn grants_for(value: Option<&str>) -> OperatorGrants {
    match value {
        Some(value) => std::env::set_var(OPERATOR_IDENTITY_IDS, value),
        None => std::env::remove_var(OPERATOR_IDENTITY_IDS),
    }
    ServiceConfig::from_env().operator_grants
}

#[test]
fn operators_come_from_the_environment_and_fail_closed() {
    let a: Uuid = A.parse().unwrap();
    let b: Uuid = B.parse().unwrap();

    let grants = grants_for(Some(&format!("{A}, {B}")));
    assert!(grants.allows(a) && grants.allows(b));
    assert_eq!(grants.invalid(), None);

    for unset_or_empty in [None, Some(""), Some("  ")] {
        let grants = grants_for(unset_or_empty);
        assert!(!grants.allows(a), "{unset_or_empty:?}");
        assert_eq!(grants.invalid(), None, "{unset_or_empty:?}");
    }

    let grants = grants_for(Some(&format!("{A},{B}x")));
    assert!(!grants.allows(a) && !grants.allows(b), "a typo grants nobody");
    assert_eq!(
        grants.invalid(),
        Some(&InvalidOperatorIds::NotAUuid(format!("{B}x")))
    );
}

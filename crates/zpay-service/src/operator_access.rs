//! Operator permission: who may use the operator console.
//!
//! An operator is a caller with a verified, active zero sign in session whose
//! identity is listed in the `OPERATOR_IDENTITY_IDS` environment variable of
//! the deployment. The grant lives only on the server: token claims (`scope`,
//! `capabilities`), account plan and anything the browser sends never grant
//! it.

use std::collections::HashSet;
use std::env::VarError;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use axum::extract::FromRequestParts;
use axum::http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use uuid::Uuid;

use crate::state::AppState;
use crate::zero_sign_in::VerifyError;

/// The environment variable that lists the operators.
pub const OPERATOR_IDENTITY_IDS: &str = "OPERATOR_IDENTITY_IDS";

/// The zero sign in identities granted operator access in this environment.
///
/// Empty means nobody is an operator. Grants built from an invalid value are
/// empty too and remember why ([`Self::invalid`]), so the failure stays
/// visible after startup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperatorGrants {
    identities: HashSet<Uuid>,
    invalid: Option<InvalidOperatorIds>,
}

/// Why an `OPERATOR_IDENTITY_IDS` value was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidOperatorIds {
    /// An entry is not a UUID.
    #[error("operator identity {0:?} is not a UUID")]
    NotAUuid(String),
    /// The variable is set but is not valid Unicode.
    #[error("the value is not valid Unicode")]
    NotUnicode,
}

impl OperatorGrants {
    /// Parse a comma-separated list of identity UUIDs. Blank entries are
    /// skipped, so an empty value grants nobody. Any entry that is not a UUID
    /// refuses the whole list.
    pub fn parse(raw: &str) -> Result<Self, InvalidOperatorIds> {
        let identities = raw
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                Uuid::parse_str(entry).map_err(|_| InvalidOperatorIds::NotAUuid(entry.to_owned()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            identities,
            invalid: None,
        })
    }

    /// Grants from the `OPERATOR_IDENTITY_IDS` environment variable.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_env_var(std::env::var(OPERATOR_IDENTITY_IDS))
    }

    /// Grants from a read of `OPERATOR_IDENTITY_IDS`. Unset or empty grants
    /// nobody. An invalid value grants nobody, is logged as an error and is
    /// kept in [`Self::invalid`], so a typo never widens access.
    #[must_use]
    pub fn from_env_var(value: Result<String, VarError>) -> Self {
        let parsed = match value {
            Ok(raw) => Self::parse(&raw),
            Err(VarError::NotPresent) => Ok(Self::default()),
            Err(VarError::NotUnicode(_)) => Err(InvalidOperatorIds::NotUnicode),
        };
        match parsed {
            Ok(grants) => {
                if grants.identities.is_empty() {
                    tracing::warn!("{OPERATOR_IDENTITY_IDS} is not set; nobody may use the operator console");
                }
                grants
            }
            Err(error) => {
                tracing::error!(%error, "{OPERATOR_IDENTITY_IDS} is invalid; nobody may use the operator console");
                Self {
                    identities: HashSet::new(),
                    invalid: Some(error),
                }
            }
        }
    }

    /// Grants from an `OPERATOR_IDENTITY_IDS` value, as [`Self::from_env_var`]
    /// reads it: `None` is unset.
    #[must_use]
    pub fn from_env_value(raw: Option<&str>) -> Self {
        Self::from_env_var(raw.map(str::to_owned).ok_or(VarError::NotPresent))
    }

    /// Why the configured value was refused, if it was.
    #[must_use]
    pub fn invalid(&self) -> Option<&InvalidOperatorIds> {
        self.invalid.as_ref()
    }

    /// Whether `identity_id` holds the operator grant.
    #[must_use]
    pub fn allows(&self, identity_id: Uuid) -> bool {
        self.identities.contains(&identity_id)
    }

    /// When the operator list itself is invalid, log that as an error, so the
    /// cause of a refusal is in the logs of every refused request and not
    /// only at startup.
    pub(crate) fn log_if_invalid(&self) {
        if let Some(error) = &self.invalid {
            tracing::error!(
                %error,
                "{OPERATOR_IDENTITY_IDS} is invalid; nobody may use the operator console"
            );
        }
    }
}

/// A caller verified through zero sign in and granted operator access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operator {
    /// The operator's zero sign in identity.
    pub identity_id: Uuid,
    /// When the presented token expires (Unix seconds).
    pub expires_at: u64,
}

/// Why a request is not from an operator. Renders the session-check answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorRejection {
    /// No valid, active zero sign in session (HTTP 401).
    NotSignedIn,
    /// Signed in, but the identity holds no operator grant (HTTP 403).
    NotAnOperator,
    /// zero sign in could not be checked right now (HTTP 503).
    Unavailable,
}

impl From<VerifyError> for OperatorRejection {
    fn from(error: VerifyError) -> Self {
        match error {
            VerifyError::NotSignedIn => Self::NotSignedIn,
            VerifyError::Unavailable => Self::Unavailable,
        }
    }
}

impl IntoResponse for OperatorRejection {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Self::NotSignedIn => (
                StatusCode::UNAUTHORIZED,
                serde_json::json!({
                    "error": "not_signed_in",
                    "identityVerified": false,
                    "operatorAuthorized": false,
                }),
            ),
            Self::NotAnOperator => (
                StatusCode::FORBIDDEN,
                serde_json::json!({
                    "error": "not_an_operator",
                    "identityVerified": true,
                    "operatorAuthorized": false,
                }),
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::json!({
                    "error": "sign_in_unavailable",
                    "identityVerified": false,
                    "operatorAuthorized": false,
                }),
            ),
        };
        no_store((status, Json(body)).into_response())
    }
}

/// Mark a response as private and uncacheable.
pub(crate) fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for Operator {
    type Rejection = OperatorRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, OperatorRejection> {
        let token = request_token(&parts.headers).ok_or(OperatorRejection::NotSignedIn)?;
        let signed_in = state.zero_sign_in.verify(token, unix_now()).await?;
        let grants = &state.config.operator_grants;
        if !grants.allows(signed_in.identity_id) {
            grants.log_if_invalid();
            tracing::info!(identity_id = %signed_in.identity_id, "signed in without an operator grant");
            return Err(OperatorRejection::NotAnOperator);
        }
        Ok(Self {
            identity_id: signed_in.identity_id,
            expires_at: signed_in.expires_at,
        })
    }
}

/// The access token from exactly one `Authorization: Bearer` header, or else
/// from exactly one non-empty `access_token` cookie. Anything ambiguous is none.
pub(crate) fn request_token(headers: &HeaderMap) -> Option<&str> {
    let mut authorization = headers.get_all(header::AUTHORIZATION).iter();
    if let Some(value) = authorization.next() {
        if authorization.next().is_some() {
            return None;
        }
        let value = value.to_str().ok()?;
        let (scheme, token) = value.split_once(' ')?;
        let token = token.trim();
        return (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token);
    }
    let mut cookies = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| *name == "access_token")
        .map(|(_, value)| value);
    match (cookies.next(), cookies.next()) {
        (Some(token), None) if !token.is_empty() => Some(token),
        _ => None,
    }
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "33333333-3333-4333-8333-333333333333";
    const B: &str = "44444444-4444-4444-8444-444444444444";

    #[test]
    fn grants_parse_a_comma_separated_uuid_list() {
        let grants = OperatorGrants::parse(&format!(" {A}, ,{B} ")).unwrap();
        assert!(grants.allows(A.parse().unwrap()));
        assert!(grants.allows(B.parse().unwrap()));
        assert!(!grants.allows(Uuid::nil()));
    }

    #[test]
    fn missing_or_empty_grants_authorize_nobody_without_error() {
        let a: Uuid = A.parse().unwrap();
        for value in [
            Err(VarError::NotPresent),
            Ok(String::new()),
            Ok(" , ".to_owned()),
        ] {
            let grants = OperatorGrants::from_env_var(value.clone());
            assert!(!grants.allows(a), "{value:?}");
            assert_eq!(grants.invalid(), None, "{value:?}");
        }
    }

    #[test]
    fn invalid_grants_authorize_nobody_and_say_why() {
        let a: Uuid = A.parse().unwrap();
        let cases = [
            (
                Ok(format!("{A},not-a-uuid")),
                InvalidOperatorIds::NotAUuid("not-a-uuid".into()),
            ),
            (Ok("auth0|x".to_owned()), InvalidOperatorIds::NotAUuid("auth0|x".into())),
            (
                Ok(format!("{A};{B}")),
                InvalidOperatorIds::NotAUuid(format!("{A};{B}")),
            ),
            (
                Err(VarError::NotUnicode(std::ffi::OsString::from("x"))),
                InvalidOperatorIds::NotUnicode,
            ),
        ];
        for (value, expected) in cases {
            let grants = OperatorGrants::from_env_var(value.clone());
            assert!(!grants.allows(a), "{value:?}");
            assert_eq!(grants.invalid(), Some(&expected), "{value:?}");
        }
        assert_eq!(
            OperatorGrants::parse("x"),
            Err(InvalidOperatorIds::NotAUuid("x".into()))
        );
    }

    #[test]
    fn env_value_grants_the_listed_identities() {
        let grants = OperatorGrants::from_env_value(Some(A));
        assert!(grants.allows(A.parse().unwrap()));
        assert!(!grants.allows(B.parse().unwrap()));
        assert_eq!(grants.invalid(), None);
        assert_eq!(OperatorGrants::from_env_value(None), OperatorGrants::default());
    }

    type Pairs<'a> = &'a [(header::HeaderName, &'a str)];

    fn headers(pairs: Pairs<'_>) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(name.clone(), value.parse().unwrap());
        }
        map
    }

    #[test]
    fn token_comes_from_one_bearer_header_or_one_cookie() {
        use header::{AUTHORIZATION as AUTH, COOKIE};
        let cases: &[(Pairs<'_>, Option<&str>)] = &[
            (&[], None),
            (&[(AUTH, "Bearer abc")], Some("abc")),
            (&[(AUTH, "bearer abc")], Some("abc")),
            (&[(AUTH, "Basic abc")], None),
            (&[(AUTH, "Bearer ")], None),
            (&[(AUTH, "abc")], None),
            (&[(AUTH, "Bearer a"), (AUTH, "Bearer b")], None),
            (
                &[(AUTH, "Bearer abc"), (COOKIE, "access_token=c")],
                Some("abc"),
            ),
            (&[(AUTH, "Basic abc"), (COOKIE, "access_token=c")], None),
            (&[(COOKIE, "other=1; access_token=c")], Some("c")),
            (&[(COOKIE, "access_token=")], None),
            (&[(COOKIE, "web_access_token=c")], None),
            (&[(COOKIE, "access_token=a; access_token=b")], None),
            (
                &[(COOKIE, "access_token=a"), (COOKIE, "access_token=b")],
                None,
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(request_token(&headers(pairs)), *expected, "{pairs:?}");
        }
    }
}

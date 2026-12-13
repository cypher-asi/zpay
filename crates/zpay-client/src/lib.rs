//! zpay Client SDK.
//!
//! This crate provides a client library for services to interact with the zpay API.
//!
//! # Authentication
//!
//! There is no API key. Service endpoints (`/v1/usage`, `/v1/usage/batch`,
//! `/v1/usage/quote`, `/v1/usage/check`) require `Authorization: Bearer <token>`,
//! where the token is a zauth (zero sign in) access token with audience
//! `zpay`, issued to an allowed service (e.g. aura-gateway). zpay derives
//! the calling service from the token identity. zauth access tokens live at
//! most 900 seconds, so obtain a fresh token from zauth before it expires and
//! swap it in with [`ZpayClient::with_access_token`].
//!
//! # Example
//!
//! ```no_run
//! use zpay_client::{ZpayClient, LlmUsageEvent};
//!
//! # async fn example() -> Result<(), zpay_client::ClientError> {
//! let client = ZpayClient::new(
//!     "http://zpay.billing-system.svc:8080",
//!     "<zauth access token, aud zpay>",
//! )?;
//!
//! // Report LLM usage
//! let response = client.report_llm_usage(LlmUsageEvent {
//!     event_id: "evt_123".to_string(),
//!     user_id: "user-uuid".to_string(),
//!     agent_id: Some("agent-uuid".to_string()),
//!     provider: "anthropic".to_string(),
//!     model: "claude-3-5-sonnet".to_string(),
//!     input_tokens: 1000,
//!     output_tokens: 500,
//!     metadata: None,
//! }).await?;
//!
//! println!("New balance: {} credits", response.balance_cents);
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![warn(clippy::all)]
#![warn(clippy::pedantic)]

mod client;
mod error;
mod types;

pub use client::{ClientOptions, ZpayClient};
pub use error::ClientError;
pub use types::*;

//! `zpay-migrate`: a placeholder. zpay has no database migrations; the user
//! chose to remove them for now (docs/configuration.md, Decisions).
//!
//! The binary stays only because the "Migrate production database" step of
//! `.github/workflows/ci.yml` still runs `zpay-migrate apply`, and workflow
//! files cannot be changed until the Aura GitHub App gets Workflows write on
//! this repository. It reads no environment, opens no connection, changes
//! nothing and exits 0, so the release goes on to deploy. Delete it together
//! with that step and the "Package database upgrade tool" steps.

use std::process::ExitCode;

const MESSAGE: &str =
    "zpay-migrate: zpay has no database migrations; nothing was done and no database was contacted";

fn main() -> ExitCode {
    println!("{MESSAGE}");
    ExitCode::SUCCESS
}

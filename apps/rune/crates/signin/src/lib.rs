//! Signing an agent in: the dialog, the method picker, the account list behind it.
//!
//! - [`dialog`]: `AgentSignIn.tsx`. A handler calls [`dialog::open`], and the
//!   screen that opened it calls [`dialog::float`] while drawing.
//! - [`method`]: `settings/SignInMethod.tsx`, the fields a sign-in form is made of.
//! - [`accounts`]: `useAgentAccounts.ts`, who each agent is signed in as.
//! - [`failure`]: `ServerUpdateLine.tsx`, a failed call's line.

pub mod accounts;
mod agent;
pub mod dialog;
pub mod failure;
mod machines;
pub mod method;
#[cfg(test)]
mod tests;
mod wire;

pub use agent::SignInAgent;
pub use failure::Failure;
pub use machines::{LOCAL, Land, Machines, Release};
pub use wire::{Account, AccountState, AgentAccounts, AuthOption, LoginStart, ProviderChoice, SignInChoices};

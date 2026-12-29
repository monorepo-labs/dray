//! Pull requests: marks, status, checks, readiness, polling and merging, for
//! every screen that draws them.
//!
//! The rules and the readers hold no clock and make no call, so they are tested
//! as plain values. [`PrData`] is the part that runs them: the app lists it once,
//! handlers call [`watch`], [`show_prs`] and [`act`], and drawing reads
//! [`pr_for`] and [`prs`]. A path may be `dray://<server>/…`, or a repo by name
//! alone ([`slug_key`]).

mod detail;
mod draw;
mod every;
mod marks;
mod merge;
mod merge_access;
mod panel;
mod paths;
mod pick;
mod pr;
mod repo_access;
mod state;
mod text;
mod types;
mod work;

pub use detail::{DetailRead, Picked};
pub use draw::{counts, tone_ink};
pub use marks::{Mentions, Watch};
pub use merge::{forget_merge, merge_button, merge_control, merge_done, open_methods};
pub use merge_access::MergeVia;
pub use panel::{PanelRead, PrActing, PrAction};
pub use paths::{LOCAL, qualify, server_of_path, split_path};
pub use pick::{PAGE_VIEW, TASK_VIEW, comment_key};
pub use pr::*;
pub use repo_access::{attach_slug, blocks_clone, github_slug};
pub use state::*;
pub use text::*;
pub use types::*;
pub use work::{WorkStatus, arrive_at_work, branch_here, read_work, work_status};

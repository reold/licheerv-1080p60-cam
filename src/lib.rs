//! licheerv-1080p60-cam: a 1080p60 camera node for the LicheeRV Nano (SG2002).
//!
//! Design rule of this crate: **no simulated data path**. Every number that the
//! verifier accepts must come from a real Linux device: V4L2, I2C, or a real
//! FOSS binary run on the stream. A missing device is a failure (`BLOCKED`),
//! never a synthetic pass. Pure arithmetic is allowed only when it is labelled
//! "declared" and it is checked against a datasheet budget, not against a mock.

pub mod capture;
pub mod gyro;
pub mod judge;
pub mod mux;
pub mod node;
pub mod profile;
pub mod report;
pub mod v4l2;

pub use judge::Verdict;
pub use report::Session;

/// True when the error means "this machine has no hardware path", which must
/// exit 2 and never 0.
pub fn is_blocked(e: &anyhow::Error) -> bool {
    format!("{e:#}").contains("BLOCKED")
}

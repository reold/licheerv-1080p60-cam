//! Sensor / module profiles and the datasheet budget arithmetic.
//!
//! A profile is data, not code. To use a different module (for example a
//! OnePlus replacement module) you write a new JSON file. Nothing in the
//! capture path is rebuilt.
//!
//! Every budget below is labelled `declared`: it compares the requested mode
//! against numbers from a datasheet or from the research log. It is a design
//! gate, not a measurement. `judge` treats those checks as critical but
//! reports their evidence class so a reader never mistakes them for proof.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// SG2002 limits. Sources:
/// - "ISP rated 5M@30" and "JPEG max 2880x1620@30": research log section 2.
/// - 250 Mpix/s: NanoKVM-OS engineering notes, mild overclock, section 12.
/// - 1080p JPEG near 100 fps on the same chip: NanoKVM `VIFPS = 60` report.
pub const SG2002_ISP_PIX_S: f64 = 5_000_000.0 * 30.0; // 150_000_000
pub const SG2002_JPEG_PIX_S: f64 = 2880.0 * 1620.0 * 30.0; // 139_968_000
pub const SG2002_JPEG_OC_PIX_S: f64 = 250_000_000.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub note: String,
    pub module: Module,
    pub mode: Mode,
    pub mipi: Mipi,
    /// Checks the node must make on real hardware before it records.
    #[serde(default)]
    pub required_evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Module {
    pub sensor: String,
    /// Human name, e.g. "OnePlus 9 Pro replacement module (mock)".
    pub description: String,
    pub i2c_bus: String,
    /// Sensor I2C address, 7 bit.
    pub sensor_addr: u16,
    pub eeprom_addr: u16,
    pub vcm_addr: Option<u16>,
    /// Expected first bytes of the EEPROM, lowercase hex, no spaces.
    /// The node reads the real bus and compares. Empty string = no check.
    #[serde(default)]
    pub eeprom_expected_prefix: String,
    #[serde(default)]
    pub eeprom_bytes: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Bits per pixel out of the sensor, raw Bayer (10 or 12).
    pub bit_depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mipi {
    pub lanes: u32,
    pub lane_mbps: f64,
    /// Extra line/frame blanking allowance, e.g. 1.15 for 15 percent.
    pub blanking_factor: f64,
    /// Usable share of the D-PHY line rate after protocol overhead.
    pub link_efficiency: f64,
    /// Where the two numbers above come from. Must not be empty.
    pub source: String,
}

impl Mode {
    pub fn pixel_rate(&self) -> f64 {
        self.width as f64 * self.height as f64 * self.fps as f64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetReport {
    pub pixel_rate_px_s: f64,
    pub isp_rating_px_s: f64,
    pub jpeg_rating_px_s: f64,
    pub jpeg_oc_rating_px_s: f64,
    pub isp_margin: f64,
    pub jpeg_margin: f64,
    pub jpeg_oc_margin: f64,
    pub mipi_payload_bps: f64,
    pub mipi_capacity_bps: f64,
    pub mipi_margin: f64,
    pub fits_isp: bool,
    pub fits_jpeg: bool,
    pub fits_mipi: bool,
    pub sources: Vec<String>,
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read profile {}", path.display()))?;
        let p: Profile = serde_json::from_str(&text)
            .with_context(|| format!("parse profile {}", path.display()))?;
        p.validate()?;
        Ok(p)
    }

    /// Rejects profiles that cannot be checked. A profile with no source for
    /// its link numbers is not usable, because the check would be meaningless.
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(self.mode.width > 0 && self.mode.height > 0, "bad mode size");
        anyhow::ensure!(self.mode.fps > 0, "bad fps");
        anyhow::ensure!(
            self.mode.bit_depth == 8 || self.mode.bit_depth == 10 || self.mode.bit_depth == 12,
            "bit_depth must be 8, 10 or 12"
        );
        anyhow::ensure!(self.mipi.lanes >= 1 && self.mipi.lanes <= 4, "lanes 1..4");
        anyhow::ensure!(self.mipi.lane_mbps > 0.0, "lane_mbps must be > 0");
        anyhow::ensure!(
            self.mipi.blanking_factor >= 1.0 && self.mipi.blanking_factor < 3.0,
            "blanking_factor out of range"
        );
        anyhow::ensure!(
            self.mipi.link_efficiency > 0.0 && self.mipi.link_efficiency <= 1.0,
            "link_efficiency 0..1"
        );
        anyhow::ensure!(
            !self.mipi.source.trim().is_empty(),
            "mipi.source is required: an unsourced link budget is not a check"
        );
        anyhow::ensure!(!self.name.trim().is_empty(), "name is required");
        Ok(())
    }

    pub fn budget(&self) -> BudgetReport {
        let px = self.mode.pixel_rate();
        let payload = px * self.mode.bit_depth as f64 * self.mipi.blanking_factor;
        let capacity = self.mipi.lanes as f64 * self.mipi.lane_mbps * 1e6 * self.mipi.link_efficiency;
        BudgetReport {
            pixel_rate_px_s: px,
            isp_rating_px_s: SG2002_ISP_PIX_S,
            jpeg_rating_px_s: SG2002_JPEG_PIX_S,
            jpeg_oc_rating_px_s: SG2002_JPEG_OC_PIX_S,
            isp_margin: SG2002_ISP_PIX_S / px,
            jpeg_margin: SG2002_JPEG_PIX_S / px,
            jpeg_oc_margin: SG2002_JPEG_OC_PIX_S / px,
            mipi_payload_bps: payload,
            mipi_capacity_bps: capacity,
            mipi_margin: capacity / payload,
            fits_isp: px <= SG2002_ISP_PIX_S,
            fits_jpeg: px <= SG2002_JPEG_PIX_S,
            fits_mipi: payload <= capacity,
            sources: vec![
                "ISP 5M@30 and JPEG 2880x1620@30: research log section 2".into(),
                "250 Mpix/s mild overclock: NanoKVM-OS notes, research log section 12".into(),
                format!("MIPI link numbers: {}", self.mipi.source),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sg2002_1080p60_budget_is_consistent_with_the_report() {
        // 1920 x 1080 x 60 = 124.4 million pixels a second (report section 1).
        assert_eq!(1920.0 * 1080.0 * 60.0, 124_416_000.0);
        const _: () = assert!(124_416_000.0 <= SG2002_ISP_PIX_S);
        const _: () = assert!(124_416_000.0 <= SG2002_JPEG_PIX_S);
        assert_eq!(SG2002_JPEG_PIX_S, 139_968_000.0);
        // But 1080p at 120 fps does not fit the stock rating.
        const _: () = assert!(1920.0 * 1080.0 * 120.0 > SG2002_JPEG_PIX_S);
    }
}

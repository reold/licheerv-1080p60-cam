//! The shipped profiles must load, validate, and pass their own declared
//! budget. A profile that cannot be checked is rejected at load time.

use oneplus_isp_node::profile::Profile;
use std::path::Path;

fn load(name: &str) -> Profile {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("profiles")
        .join(name);
    Profile::load(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"))
}

#[test]
fn licheerv_imx327_profile_fits_the_chip() {
    let p = load("licheerv-nano-imx327-1080p60.json");
    assert_eq!(p.mode.width, 1920);
    assert_eq!(p.mode.height, 1080);
    assert_eq!(p.mode.fps, 60);
    let b = p.budget();
    assert!(b.fits_isp, "ISP margin {}", b.isp_margin);
    assert!(b.fits_jpeg, "JPEG margin {}", b.jpeg_margin);
    assert!(b.fits_mipi, "MIPI margin {}", b.mipi_margin);
    // 1080p60 sits under the stock JPEG rating, with a real margin.
    assert!(b.jpeg_margin > 1.1 && b.jpeg_margin < 1.2, "{}", b.jpeg_margin);
}

#[test]
fn oneplus_mock_profile_fits_the_declared_link() {
    let p = load("oneplus-replacement-imx766-mock.json");
    assert_eq!(p.module.sensor, "IMX766");
    assert_eq!(p.mipi.lanes, 4);
    let b = p.budget();
    assert!(b.fits_mipi, "MIPI margin {}", b.mipi_margin);
    assert!(b.fits_jpeg);
}

#[test]
fn a_profile_without_a_link_source_is_rejected() {
    let p = load("licheerv-nano-imx327-1080p60.json");
    let mut p = p;
    p.mipi.source = "  ".into();
    assert!(p.validate().is_err());
}

#[test]
fn a_profile_that_cannot_reach_60_is_rejected_by_the_budget() {
    let mut p = load("licheerv-nano-imx327-1080p60.json");
    p.mode.width = 3840;
    p.mode.height = 2160;
    let b = p.budget();
    assert!(!b.fits_isp);
    assert!(!b.fits_jpeg);
    assert!(b.isp_margin < 1.0);
}

//! camverify: three ways to check, all of them honest.
//!
//!   camverify run [options]        capture on the real device, then judge
//!   camverify judge session.json   re-judge a record from the board
//!   camverify budgets --profile P  declared arithmetic only, no hardware
//!
//! `judge` exists so a record made on the board can be re-checked anywhere,
//! including on a laptop in CI. The verdict is computed from the stored
//! measurements, so it cannot be improved by where it runs.

use oneplus_isp_node::judge::judge;
use oneplus_isp_node::is_blocked;
use oneplus_isp_node::node::{execute, parse_args, usage, Parsed};
use oneplus_isp_node::profile::Profile;
use oneplus_isp_node::report::Session;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().cloned().unwrap_or_default();

    match cmd.as_str() {
        "run" => {
            args.remove(0);
            let cfg = match parse_args(&args) {
                Ok(Parsed::Help) => {
                    println!("{}", usage());
                    return;
                }
                Ok(Parsed::Config(c)) => c,
                Err(e) => {
                    eprintln!("error: {e:#}");
                    std::process::exit(1);
                }
            };
            match execute(&cfg) {
                Ok(o) => {
                    print!("{}", o.verdict.render());
                    std::process::exit(if o.verdict.pass { 0 } else { 1 });
                }
                Err(e) => {
                    eprintln!("error: {e:#}");
                    std::process::exit(if is_blocked(&e) { 2 } else { 1 });
                }
            }
        }
        "judge" => {
            let path = match args.get(1) {
                Some(p) => p.clone(),
                None => {
                    eprintln!("usage: camverify judge <session.json>");
                    std::process::exit(1);
                }
            };
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("error: cannot read {path}: {e}");
                    std::process::exit(1);
                }
            };
            let session: Session = match serde_json::from_str(&text) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {path} is not a session record: {e}");
                    std::process::exit(1);
                }
            };
            let v = judge(&session);
            print!("{}", v.render());
            std::process::exit(if v.pass { 0 } else { 1 });
        }
        "budgets" => {
            let p = match args.iter().position(|a| a == "--profile") {
                Some(i) => match args.get(i + 1) {
                    Some(v) => v.clone(),
                    None => {
                        eprintln!("--profile needs a value");
                        std::process::exit(1);
                    }
                },
                None => {
                    eprintln!("usage: camverify budgets --profile <profile.json>");
                    std::process::exit(1);
                }
            };
            let profile = match Profile::load(std::path::Path::new(&p)) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error: {e:#}");
                    std::process::exit(1);
                }
            };
            let b = profile.budget();
            println!("profile {} ({})", profile.name, profile.module.sensor);
            println!(
                "mode {}x{}@{} {} bit = {:.1} Mpix/s",
                profile.mode.width,
                profile.mode.height,
                profile.mode.fps,
                profile.mode.bit_depth,
                b.pixel_rate_px_s / 1e6
            );
            println!(
                "ISP    : {:.1} vs {:.1} Mpix/s, margin {:.2}x -> {}",
                b.pixel_rate_px_s / 1e6,
                b.isp_rating_px_s / 1e6,
                b.isp_margin,
                if b.fits_isp { "fits" } else { "DOES NOT FIT" }
            );
            println!(
                "JPEG   : {:.1} vs {:.1} Mpix/s, margin {:.2}x -> {}",
                b.pixel_rate_px_s / 1e6,
                b.jpeg_rating_px_s / 1e6,
                b.jpeg_margin,
                if b.fits_jpeg { "fits" } else { "DOES NOT FIT" }
            );
            println!(
                "MIPI   : {:.0} vs {:.0} Mbit/s, margin {:.2}x -> {}",
                b.mipi_payload_bps / 1e6,
                b.mipi_capacity_bps / 1e6,
                b.mipi_margin,
                if b.fits_mipi { "fits" } else { "DOES NOT FIT" }
            );
            for s in &b.sources {
                println!("source : {s}");
            }
            println!("NOTE: these are declared numbers. They are not proof of a working camera.");
            let ok = b.fits_isp && b.fits_jpeg && b.fits_mipi;
            std::process::exit(if ok { 0 } else { 1 });
        }
        other if other == "-h" || other == "--help" || other.is_empty() => {
            println!(
                "usage:\n  camverify run [options]\n  camverify judge <session.json>\n  camverify budgets --profile <profile.json>\n\n{}",
                usage()
            );
        }
        other => {
            eprintln!("unknown command {other}\n\n{}", usage());
            std::process::exit(1);
        }
    }
}

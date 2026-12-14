//! camd: run the camera node once and judge the result.
//!
//! Exit 0 = PASS (hardware evidence met the spec), 1 = FAIL, 2 = BLOCKED
//! (hardware or a FOSS binary is missing, so nothing was proven).

use oneplus_isp_node::is_blocked;
use oneplus_isp_node::node::{execute, parse_args, usage, Parsed};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
            println!("session record: {}", o.session_path.display());
            println!("verdict file  : {}", o.verdict_path.display());
            std::process::exit(if o.verdict.pass { 0 } else { 1 });
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            if is_blocked(&e) {
                eprintln!("nothing was proven: this run had no hardware path");
                std::process::exit(2);
            }
            std::process::exit(1);
        }
    }
}

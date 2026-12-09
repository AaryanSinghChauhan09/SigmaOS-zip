//! sigmaos-zip — zip(1)-compatible CLI.

use sigmaos_zip::{create, ComponentError, ZipOptions};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "zip [OPTIONS] ARCHIVE FILES...
Create a ZIP archive.

Options:
  -r            recurse into directories
  -j            junk (strip) directory names
  -q            quiet
  -0 .. -9      compression level (0 = store)
  -h, --help    show this help
  -V, --version show version
";

fn main() -> ExitCode {
    let mut opts = ZipOptions::default();
    let mut quiet = false;
    let mut pos: Vec<String> = Vec::new();
    for a in env::args().skip(1) {
        match a.as_str() {
            "-r" => opts.recurse = true,
            "-j" => opts.junk_paths = true,
            "-q" => quiet = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("zip 0.1.0 (SigmaOS)");
                return ExitCode::SUCCESS;
            }
            s if s.len() == 2 && s.starts_with('-') && s.as_bytes()[1].is_ascii_digit() => {
                opts.level = (s.as_bytes()[1] - b'0') as u32;
            }
            _ if a.starts_with('-') => {
                eprintln!("zip: invalid option: {a}");
                return ExitCode::from(1);
            }
            _ => pos.push(a),
        }
    }
    if pos.len() < 2 {
        eprint!("{USAGE}");
        return ExitCode::from(1);
    }
    let archive = PathBuf::from(&pos[0]);
    let files = &pos[1..];
    match create(&archive, files, &opts) {
        Ok(n) => {
            if !quiet {
                println!("{} files added to {}", n, archive.display());
            }
            ExitCode::SUCCESS
        }
        Err(ComponentError::Usage(m)) => {
            eprintln!("zip: {m}");
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("zip: {e}");
            ExitCode::from(1)
        }
    }
}

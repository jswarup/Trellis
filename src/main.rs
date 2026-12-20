// main.rs ---------------------------------------------------------------------------------------------------------
#![allow(non_snake_case)]
use std::env;
use trellislib::cove::runner::{RunOptions, run_all};

// Command-line entry point selecting the desktop workbench, Python diagnostics, or Cove tests.

//-------------------------------------------------------------------------------------------------

// Print usage
fn print_usage()
{
    println!("Trellis systems & algorithms framework");
    println!();
    println!("Usage:");
    println!("  trellis --ui, -ui, ui       Launch the Trellis (Fascia) desktop GUI application");
    println!("  trellis -t, -test [filter]  Run all tests (or matching filter) with assertions enabled");
    println!("  trellis -c [filter]       Run console tests (assertions bypassed unless -test is specified)");
    println!("  trellis -e [filter]       Run example tests (assertions bypassed unless -test is specified)");
    println!("  trellis <filter>          Run tests matching <filter> (assertions bypassed unless -test is specified)");
    println!("  trellis -v [0|1|2]        Set test output verbosity");
    println!("  trellis --probe-python    Probe in-process Python runtime integration");
    println!("  trellis -h, --help        Display this help message");
}

//-------------------------------------------------------------------------------------------------

// Run the program entry point
fn main()
{
    let args: Vec<String> = env::args().collect();
    let mut is_test_mode = false;
    let mut has_test_flag = false;
    let mut has_console_flag = false;
    let mut has_example_flag = false;
    let mut test_filter: Option<String> = None;
    let mut verbosity: i32 = 1;
    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--ui" || arg == "-ui" || arg == "ui" || arg == "gui" {
            #[cfg( feature = "desktop")]
            {
                if let Err(e) = trellislib::fascia::run_app() {
                    eprintln!("Error launching Trellis UI: {:?}", e);
                }
                return;
            }
            #[cfg( not( feature = "desktop"))]
            {
                eprintln!("Trellis was compiled without the 'desktop' feature enabled.");
                std::process::exit(1);
            }
        } else if arg == "-test" || arg == "--test" || arg == "-t" {
            is_test_mode = true;
            has_test_flag = true;
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                test_filter = Some(args[i + 1].clone());
                i += 1;
            }
        } else if let Some(stripped) = arg.strip_prefix("--test=") {
            is_test_mode = true;
            has_test_flag = true;
            test_filter = Some(stripped.to_string());
        } else if arg == "-c" {
            is_test_mode = true;
            has_console_flag = true;
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                test_filter = Some(args[i + 1].clone());
                i += 1;
            }
        } else if arg == "-e" {
            is_test_mode = true;
            has_example_flag = true;
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                test_filter = Some(args[i + 1].clone());
                i += 1;
            }
        } else if arg == "-v" {
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                verbosity = args[i + 1].parse::<i32>().unwrap_or(1);
                i += 1;
            } else {
                verbosity = 1;
            }
        } else if let Some(stripped) = arg.strip_prefix("-v=") {
            verbosity = stripped.parse::<i32>().unwrap_or(1);
        } else if arg == "-h" || arg == "--help" {
            print_usage();
            return;
        } else if arg == "--probe-python" || arg == "-probe-python" {
            #[cfg(feature = "python")]
            {
                println!("Probing embedded Python runtime...");
                match trellislib::python::probe_runtime() {
                    Ok(ver) => {
                        println!("SUCCESS: Python initialized and imported 'trellis' (version: {})", ver);
                        return;
                    }
                    Err(e) => {
                        eprintln!("FAILURE: Python probe error: {}", e);
                        std::process::exit(1);
                    }
                }
            }
            #[cfg(not(feature = "python"))]
            {
                eprintln!("Trellis was compiled without the 'python' feature enabled.");
                std::process::exit(1);
            }
        } else if !arg.starts_with('-') {
            // Positional filter argument
            is_test_mode = true;
            test_filter = Some(arg.clone());
        }
        i += 1;
    }
    if is_test_mode {
        let asserts_enabled = has_test_flag;
        let console_output = has_console_flag || has_example_flag;
        let opts = RunOptions { filter: test_filter,
                                verbosity,
                                asserts_enabled,
                                console_output,
                                run_all_tests: has_test_flag
                                               || (!has_console_flag && !has_example_flag),
                                run_console: has_console_flag,
                                run_examples: has_example_flag };
        let exit_code = run_all(opts);
        std::process::exit(exit_code);
    }
    print_usage();
}

//-------------------------------------------------------------------------------------------------

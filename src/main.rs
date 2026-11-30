use std::process::ExitCode;

/// Inference recurses with the nesting of the code it checks, and with the calls it follows.
const STACK_SIZE: usize = 512 * 1024 * 1024;

fn main() -> ExitCode {
  let checker = std::thread::Builder::new()
    .stack_size(STACK_SIZE)
    .spawn(cli::run)
    .expect("the checker thread can be started");
  checker.join().unwrap_or(ExitCode::from(2))
}

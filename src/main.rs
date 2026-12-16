use std::process::ExitCode;

/// The checker makes and drops many small values (types, slots of the store, frames); mimalloc
/// does that much faster than the system allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Inference recurses with the nesting of the code it checks, and with the calls it follows.
const STACK_SIZE: usize = 512 * 1024 * 1024;

fn main() -> ExitCode {
  let checker = std::thread::Builder::new()
    .stack_size(STACK_SIZE)
    .spawn(cli::run)
    .expect("the checker thread can be started");
  checker.join().unwrap_or(ExitCode::from(2))
}

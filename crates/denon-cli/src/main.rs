use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::process::ExitCode;

use denon_cli::connector::Connector;
use denon_cli::paths::Paths;
use denon_cli::setup_guard::Answers;
use denon_cli::{Environment, Outcome, arguments, logging, run};

fn main() -> ExitCode {
    let cli = match arguments::parse(std::env::args_os()) {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            let code = u8::try_from(error.exit_code()).unwrap_or(Outcome::Usage.code());
            return ExitCode::from(code);
        }
    };
    let mut stderr = io::stderr();
    let paths = match Paths::from_executable() {
        Ok(paths) => paths,
        Err(error) => {
            let _ = writeln!(stderr, "error: cannot locate the executable: {error}");
            return ExitCode::from(Outcome::Usage.code());
        }
    };
    if let Err(error) = logging::init(&paths.log(), cli.verbose) {
        let _ = writeln!(stderr, "warning: logging disabled: {error}");
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = writeln!(stderr, "error: cannot start the runtime: {error}");
            return ExitCode::from(Outcome::Refused.code());
        }
    };
    let mut stdout = io::stdout().lock();
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    // A question written to a redirected stderr is not seen, so it is not asked either.
    let can_ask = io::stdin().is_terminal() && io::stderr().is_terminal();
    let answers: Answers =
        can_ask.then(|| Box::new(BufReader::new(io::stdin())) as Box<dyn BufRead + Send>);
    let environment = Environment {
        paths,
        connector: Connector::new(),
        answers,
    };
    let outcome = runtime.block_on(run(cli, environment, stop, &mut stdout, &mut stderr));
    ExitCode::from(outcome.code())
}

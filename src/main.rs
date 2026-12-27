use clap::{Parser, Subcommand};
use std::path::PathBuf;
use useless_os::acp;
use useless_os::console;
use useless_os::owner;
use useless_os::web;
use useless_os::Runtime;

#[derive(Parser)]
#[command(name = "useless", about = "Experimental agent-first appliance body")]
struct Cli {
    #[arg(long, default_value = "var")]
    home: PathBuf,
    #[arg(long, default_value = "trusted")]
    trusted: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Init,
    Sign,
    Boot,
    Status,
    /// Approve agent-generated credentials on this device.
    Pair {
        #[command(subcommand)]
        command: useless_os::pair::Command,
    },
    /// Collect, inspect and export local evaluation evidence.
    Eval {
        #[command(subcommand)]
        command: useless_os::eval::Command,
    },
    /// Transfer a signed application between approved devices.
    Application {
        #[command(subcommand)]
        command: useless_os::factory::Package,
    },
    SelfModel,
    LlmStatus,
    LlmUpdate,
    Enroll {
        callers: Vec<String>,
        #[arg(long)]
        revoke: Option<String>,
    },
    Console,
    Owner,
    Web {
        #[arg(long)]
        listen: Option<String>,
    },
    Acp,
    Intend {
        text: String,
    },
    Do {
        action: String,
        target: Option<String>,
        #[arg(long)]
        text: Option<String>,
    },
    GuestServe {
        name: String,
    },
    Pending,
    Approve {
        id: String,
    },
    Reject {
        id: String,
    },
}

fn main() {
    let cli = Cli::parse();
    let runtime = Runtime::new(cli.home, cli.trusted);
    let result = match cli.command {
        Command::Init => runtime.init(),
        Command::Sign => runtime.sign(),
        Command::Boot => runtime.boot(),
        Command::Pair { command } => useless_os::pair::run(&runtime, command)
            .map_err(useless_os::runtime::RuntimeError::Message),
        Command::Eval { command } => match useless_os::eval::run(&runtime.home, command) {
            Ok(()) => return,
            Err(err) => Err(useless_os::runtime::RuntimeError::Message(err.to_string())),
        },
        Command::Application { command } => command
            .run(&runtime)
            .map_err(useless_os::runtime::RuntimeError::Message),
        Command::Status => runtime
            .current_bundle()
            .map(|bundle| format!("booted {}", bundle.bundle_hash)),
        Command::SelfModel => runtime.execute("self.read", None, None),
        Command::LlmStatus => runtime.llm_status(),
        Command::LlmUpdate => runtime.llm_update(),
        Command::Enroll { callers, revoke } => {
            if let Some(name) = revoke {
                useless_os::auth::revoke_local(&runtime.home, &name)
                    .map_err(useless_os::runtime::RuntimeError::Message)
            } else {
                useless_os::auth::enroll_local(&runtime.home, &callers)
                    .map_err(useless_os::runtime::RuntimeError::Message)
            }
        }
        Command::Console => console::run(&runtime),
        Command::Owner => owner::run(runtime.clone()),
        Command::Web { listen } => {
            let addr = web::listen_addr(listen.as_deref());
            web::run(runtime.clone(), &addr)
        }
        Command::Acp => acp::run_stdio(runtime.clone()),
        Command::Intend { text } => {
            let worker = runtime.clone();
            useless_os::secret::run_turn(
                &runtime.home,
                move || worker.intend(&text),
                useless_os::runtime::RuntimeError::Message,
            )
        }
        Command::Do {
            action,
            target,
            text,
        } => runtime.execute(&action, target.as_deref(), text.as_deref()),
        Command::GuestServe { name } => runtime.guest_serve(&name),
        Command::Pending => runtime.pending_preview(),
        Command::Approve { id } => runtime.approve_pending(&id),
        Command::Reject { id } => runtime.reject_pending(&id),
    };

    match result {
        Ok(output) => println!("{output}"),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

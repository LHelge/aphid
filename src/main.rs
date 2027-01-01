mod cli;

use std::process::ExitCode;

use aphid::Error;
use clap::Parser;
use cli::{Cli, Command};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {}", e.report());
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), Error> {
    match cli.command.unwrap_or(Command::Serve { port: 3000 }) {
        Command::Build {
            output,
            precompress,
        } => {
            let options = aphid::BuildOptions::default().precompress(precompress);
            aphid::build_with(&cli.config, &output, options).await
        }
        Command::Serve { port } => aphid::serve(&cli.config, port).await,
        Command::New { name, agent } => aphid::scaffold_new(&name, agent),
        Command::Init { path, agent } => aphid::scaffold_init(
            &path.unwrap_or_else(|| std::path::PathBuf::from(".")),
            agent,
        ),
        Command::Blog { action } => match action {
            cli::BlogAction::New { title } => aphid::new_blog_post(&cli.config, &title),
        },
        Command::Wiki { action } => match action {
            cli::WikiAction::New { title } => aphid::new_wiki_page(&cli.config, &title),
        },
        Command::Page { action } => match action {
            cli::PageAction::New { title } => aphid::new_page(&cli.config, &title),
        },
        Command::Agent { tool } => aphid::agent_init(tool, std::path::Path::new(".")),
    }
}

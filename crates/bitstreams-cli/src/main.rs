mod adat_ops;
mod args;
mod metadata_helpers;
mod spdif_ops;
mod validation_ops;
mod view_ops;
mod wave_ops;

use args::{Cli, Commands, GenCommands, ParseCommands, WaveCommands};
use clap::Parser;

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Commands::Gen { cmd } => run_gen(cmd),
        Commands::Parse { cmd } => run_parse(cmd),
        Commands::Validate(args) => validation_ops::run_validate(args),
        Commands::Wave { cmd } => run_wave(cmd),
        Commands::View(args) => view_ops::run_view(args),
    }
}

fn run_gen(cmd: GenCommands) -> Result<(), String> {
    match cmd {
        GenCommands::Adat(args) => adat_ops::run_gen_adat(args),
        GenCommands::SpdifRaw(args) => spdif_ops::run_gen_spdif_raw(args),
        GenCommands::SpdifBmc(args) => spdif_ops::run_gen_spdif_bmc(args),
    }
}

fn run_parse(cmd: ParseCommands) -> Result<(), String> {
    match cmd {
        ParseCommands::Adat(args) => adat_ops::run_parse_adat(args),
        ParseCommands::SpdifRaw(args) => spdif_ops::run_parse_spdif_raw(args),
        ParseCommands::SpdifBmc(args) => spdif_ops::run_parse_spdif_bmc(args),
    }
}

fn run_wave(cmd: WaveCommands) -> Result<(), String> {
    match cmd {
        WaveCommands::Export(args) => wave_ops::run_wave_export(args),
        WaveCommands::Import(args) => wave_ops::run_wave_import(args),
    }
}

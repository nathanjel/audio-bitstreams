use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "bitstreams")]
#[command(about = "ADAT/SPDIF bitstream generation and validation for FPGA test workflows")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    Gen {
        #[command(subcommand)]
        cmd: GenCommands,
    },
    Parse {
        #[command(subcommand)]
        cmd: ParseCommands,
    },
    Validate(ValidateArgs),
    Wave {
        #[command(subcommand)]
        cmd: WaveCommands,
    },
    View(ViewArgs),
}

#[derive(Subcommand, Debug)]
pub enum GenCommands {
    Adat(GenAudioArgs),
    SpdifRaw(GenAudioArgs),
    SpdifBmc(GenSpdifBmcArgs),
}

#[derive(Subcommand, Debug)]
pub enum ParseCommands {
    Adat(ParseAdatArgs),
    SpdifRaw(ParseArgs),
    SpdifBmc(ParseBmcArgs),
}

#[derive(Subcommand, Debug)]
pub enum WaveCommands {
    Export(WaveExportArgs),
    Import(WaveImportArgs),
}

#[derive(Args, Debug)]
pub struct GenAudioArgs {
    #[arg(long)]
    pub input_wav: Option<PathBuf>,
    #[arg(long)]
    pub pattern: Option<String>,
    #[arg(long, default_value_t = 1024)]
    pub frames: usize,
    #[arg(long, default_value_t = 2)]
    pub channels: usize,
    #[arg(long, default_value_t = 48000)]
    pub sample_rate: u32,
    #[arg(long, default_value_t = 24)]
    pub sample_bits: u8,
    #[arg(long, default_value = "none")]
    pub smux: String,
    #[arg(long)]
    pub out_bin: PathBuf,
    #[arg(long)]
    pub out_meta: PathBuf,
}

#[derive(Args, Debug)]
pub struct GenSpdifBmcArgs {
    #[arg(long)]
    pub input_raw_bin: PathBuf,
    #[arg(long)]
    pub input_raw_meta: PathBuf,
    #[arg(long, default_value_t = 10_000_000.0)]
    pub line_fs: f64,
    #[arg(long)]
    pub out_bin: PathBuf,
    #[arg(long)]
    pub out_meta: PathBuf,
}

#[derive(Args, Debug)]
pub struct ParseArgs {
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long)]
    pub out_wav: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct ParseAdatArgs {
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long)]
    pub out_wav: Option<PathBuf>,
    #[arg(long)]
    pub out_sample_bits: Option<u8>,
    #[arg(long)]
    pub out_channels: Option<String>,
}

#[derive(Args, Debug)]
pub struct ParseBmcArgs {
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long)]
    pub out_wav: Option<PathBuf>,
    #[arg(long)]
    pub out_raw_bin: Option<PathBuf>,
    #[arg(long)]
    pub out_raw_meta: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct ValidateArgs {
    #[arg(long)]
    pub protocol: String,
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long)]
    pub against_pattern: Option<String>,
    #[arg(long)]
    pub against_wav: Option<PathBuf>,
    #[arg(long)]
    pub report_json: PathBuf,
    #[arg(long, default_value_t = false)]
    pub continue_on_error: bool,
}

#[derive(Args, Debug)]
pub struct WaveExportArgs {
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long)]
    pub out_vcd: PathBuf,
    #[arg(long, default_value_t = 1)]
    pub timescale_ns: u64,
}

#[derive(Args, Debug)]
pub struct WaveImportArgs {
    #[arg(long)]
    pub in_vcd: PathBuf,
    #[arg(long)]
    pub out_bin: PathBuf,
    #[arg(long)]
    pub out_meta: PathBuf,
    #[arg(long, default_value_t = true)]
    pub strict: bool,
}

#[derive(Args, Debug)]
pub struct ViewArgs {
    #[arg(long)]
    pub in_bin: PathBuf,
    #[arg(long)]
    pub in_meta: PathBuf,
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    #[arg(
        long,
        default_value = "auto",
        help = "Port number or 'auto' for OS-assigned free port"
    )]
    pub port: String,
    #[arg(long, default_value_t = false)]
    pub no_open: bool,
}

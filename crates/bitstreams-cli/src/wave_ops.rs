use crate::args::{WaveExportArgs, WaveImportArgs};
use crate::metadata_helpers::bit_len_from_metadata;
use bitstreams_core::format::{read_bits_packed, read_metadata, write_bits_packed, write_metadata};
use bitstreams_core::wave::{read_vcd, write_vcd};

pub fn run_wave_export(args: WaveExportArgs) -> Result<(), String> {
    let md = read_metadata(&args.in_meta)?;
    let bit_len = bit_len_from_metadata(&md)?;
    let bits = read_bits_packed(&args.in_bin, bit_len)?;
    write_vcd(&args.out_vcd, &bits, &md, args.timescale_ns)
}

pub fn run_wave_import(args: WaveImportArgs) -> Result<(), String> {
    let (bits, md) = read_vcd(&args.in_vcd)?;
    if !args.strict {
        // Non-strict mode currently maps to strict parser behavior; keep flag for forward compatibility.
    }
    write_bits_packed(&args.out_bin, &bits)?;
    write_metadata(&args.out_meta, &md)
}

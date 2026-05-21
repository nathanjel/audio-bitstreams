module spdif_stage3_tb #(
    parameter int SAMPLE_BITS = 24
) (
    input  logic clk,
    input  logic rst_n,
    input  logic line_in,
    output logic locked,
    output logic [2:0] sample_rate_code,
    output logic subframe_valid,
    output logic [31:0] subframe_bits,
    output logic sample_valid,
    output logic signed [31:0] sample_out,
    output logic channel_right,
    output logic frame_start,
    output logic parity_error
);
    logic halfcell_valid;
    logic halfcell_level;

    spdif_rx_pipeline #(
        .SAMPLE_BITS(SAMPLE_BITS)
    ) u_dut (
        .clk(clk),
        .rst_n(rst_n),
        .line_in(line_in),
        .locked(locked),
        .sample_rate_code(sample_rate_code),
        .halfcell_valid(halfcell_valid),
        .halfcell_level(halfcell_level),
        .subframe_valid(subframe_valid),
        .subframe_bits(subframe_bits),
        .sample_valid(sample_valid),
        .sample_out(sample_out),
        .channel_right(channel_right),
        .frame_start(frame_start),
        .parity_error(parity_error)
    );
endmodule

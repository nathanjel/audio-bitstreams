module spdif_rx_pipeline #(
    parameter int CLK_HZ = 100_000_000,
    parameter int INTERVAL_TOLERANCE_CLKS = 1,
    parameter int LOCK_ACQUIRE_COUNT = 16,
    parameter int LOCK_LOSS_COUNT = 4,
    parameter int SAMPLE_BITS = 24
) (
    input  logic clk,
    input  logic rst_n,
    input  logic line_in,
    output logic locked,
    output logic [2:0] sample_rate_code,
    output logic halfcell_valid,
    output logic halfcell_level,
    output logic subframe_valid,
    output logic [31:0] subframe_bits,
    output logic sample_valid,
    output logic signed [31:0] sample_out,
    output logic channel_right,
    output logic frame_start,
    output logic parity_error
);
    logic edge_seen;
    logic invalid_interval;
    logic [15:0] edge_interval_clks;
    logic valid_flag;
    logic user_flag;
    logic channel_status_flag;
    logic [3:0] preamble_bits;

    spdif_edge_cdr_100m #(
        .CLK_HZ(CLK_HZ),
        .INTERVAL_TOLERANCE_CLKS(INTERVAL_TOLERANCE_CLKS),
        .LOCK_ACQUIRE_COUNT(LOCK_ACQUIRE_COUNT),
        .LOCK_LOSS_COUNT(LOCK_LOSS_COUNT)
    ) u_stage1 (
        .clk(clk),
        .rst_n(rst_n),
        .line_in(line_in),
        .locked(locked),
        .sample_rate_code(sample_rate_code),
        .halfcell_valid(halfcell_valid),
        .halfcell_level(halfcell_level),
        .edge_seen(edge_seen),
        .invalid_interval(invalid_interval),
        .edge_interval_clks(edge_interval_clks)
    );

    stage2_bmc_decoder u_stage2 (
        .clk(clk),
        .rst_n(rst_n),
        .locked(locked),
        .halfcell_valid(halfcell_valid),
        .halfcell_level(halfcell_level),
        .subframe_valid(subframe_valid),
        .subframe_bits(subframe_bits)
    );

    stage3_spdif_parser #(
        .SAMPLE_BITS(SAMPLE_BITS)
    ) u_stage3 (
        .clk(clk),
        .rst_n(rst_n),
        .subframe_valid(subframe_valid),
        .subframe_bits(subframe_bits),
        .sample_valid(sample_valid),
        .sample_out(sample_out),
        .channel_right(channel_right),
        .frame_start(frame_start),
        .parity_error(parity_error),
        .valid_flag(valid_flag),
        .user_flag(user_flag),
        .channel_status_flag(channel_status_flag),
        .preamble_bits(preamble_bits)
    );
endmodule

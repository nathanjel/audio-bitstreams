module spdif_stage2_tb (
    input  logic clk,
    input  logic rst_n,
    input  logic line_in,
    input  logic direct_mode,
    input  logic direct_halfcell_valid,
    input  logic direct_halfcell_level,
    output logic locked,
    output logic [2:0] sample_rate_code,
    output logic subframe_valid,
    output logic [31:0] subframe_bits
);
    logic cdr_locked;
    logic cdr_halfcell_valid;
    logic cdr_halfcell_level;
    logic edge_seen;
    logic invalid_interval;
    logic [15:0] edge_interval_clks;
    logic stage2_locked;
    logic stage2_halfcell_valid;
    logic stage2_halfcell_level;

    spdif_edge_cdr_100m u_stage1 (
        .clk(clk),
        .rst_n(rst_n),
        .line_in(line_in),
        .locked(cdr_locked),
        .sample_rate_code(sample_rate_code),
        .halfcell_valid(cdr_halfcell_valid),
        .halfcell_level(cdr_halfcell_level),
        .edge_seen(edge_seen),
        .invalid_interval(invalid_interval),
        .edge_interval_clks(edge_interval_clks)
    );

    assign stage2_locked = direct_mode ? rst_n : cdr_locked;
    assign stage2_halfcell_valid = direct_mode ? direct_halfcell_valid : cdr_halfcell_valid;
    assign stage2_halfcell_level = direct_mode ? direct_halfcell_level : cdr_halfcell_level;
    assign locked = stage2_locked;

    stage2_bmc_decoder u_stage2 (
        .clk(clk),
        .rst_n(rst_n),
        .locked(stage2_locked),
        .halfcell_valid(stage2_halfcell_valid),
        .halfcell_level(stage2_halfcell_level),
        .subframe_valid(subframe_valid),
        .subframe_bits(subframe_bits)
    );
endmodule

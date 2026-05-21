module spdif_stage1_tb (
    input  logic clk,
    input  logic rst_n,
    input  logic line_in,
    output logic locked,
    output logic [2:0] sample_rate_code,
    output logic halfcell_valid,
    output logic halfcell_level,
    output logic edge_seen,
    output logic invalid_interval,
    output logic [15:0] edge_interval_clks
);
    spdif_edge_cdr_100m u_dut (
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
endmodule

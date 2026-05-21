module adat_smux_tx_tb (
    input  logic         clk,
    input  logic         rst_n,
    input  logic         enable,
    input  logic [1:0]   smux_mode,
    input  logic [3:0]   active_pair_mask,
    output logic [3:0]   fifo_rd_en,
    input  logic [3:0]   fifo_empty,
    input  logic [47:0]  fifo0_data,
    input  logic [47:0]  fifo1_data,
    input  logic [47:0]  fifo2_data,
    input  logic [47:0]  fifo3_data,
    input  logic         rate_family,
    output logic         adat_out,
    output logic         adapter_underrun,
    output logic         tx_underrun,
    output logic         frame_pulse
);
    logic wire_valid;
    logic wire_ready;
    logic [191:0] wire_samples_flat;
    logic smux_active;
    logic adapter_frame_pulse;

    adat_smux_source_adapter adapter_i (
        .clk(clk),
        .rst_n(rst_n),
        .enable(enable),
        .smux_mode(smux_mode),
        .active_pair_mask(active_pair_mask),
        .fifo_rd_en(fifo_rd_en),
        .fifo_empty(fifo_empty),
        .fifo0_data(fifo0_data),
        .fifo1_data(fifo1_data),
        .fifo2_data(fifo2_data),
        .fifo3_data(fifo3_data),
        .wire_valid(wire_valid),
        .wire_ready(wire_ready),
        .wire_samples_flat(wire_samples_flat),
        .smux_active(smux_active),
        .underrun(adapter_underrun),
        .frame_pulse(adapter_frame_pulse)
    );

    adat_tx tx_i (
        .adat_bit_clk(clk),
        .rst_n(rst_n),
        .enable(enable),
        .smux_active(smux_active),
        .rate_family(rate_family),
        .wire_valid(wire_valid),
        .wire_ready(wire_ready),
        .wire_samples_flat(wire_samples_flat),
        .adat_out(adat_out),
        .underrun(tx_underrun),
        .frame_pulse(frame_pulse)
    );

    logic unused_adapter_frame_pulse;
    assign unused_adapter_frame_pulse = adapter_frame_pulse;
endmodule

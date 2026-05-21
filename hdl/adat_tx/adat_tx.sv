module adat_tx (
    input  logic         adat_bit_clk,
    input  logic         rst_n,

    input  logic         enable,
    input  logic         smux_active,
    input  logic         rate_family,

    input  logic         wire_valid,
    output logic         wire_ready,
    input  logic [191:0] wire_samples_flat,

    output logic         adat_out,
    output logic         underrun,
    output logic         frame_pulse
);
    logic pending_valid;
    logic [191:0] pending_samples;
    logic [191:0] encoder_samples;
    logic [255:0] frame_symbols;
    logic serializer_frame_ready;
    logic serializer_enable;
    logic tx_started;

    wire consume_frame = serializer_frame_ready;
    wire accept_frame = wire_valid && wire_ready;

    assign wire_ready = enable && (!pending_valid || consume_frame);
    assign encoder_samples = pending_valid ? pending_samples : 192'd0;

    always_ff @(posedge adat_bit_clk or negedge rst_n) begin
        if (!rst_n) begin
            pending_valid <= 1'b0;
            pending_samples <= '0;
            underrun <= 1'b0;
            tx_started <= 1'b0;
        end else if (!enable) begin
            pending_valid <= 1'b0;
            pending_samples <= '0;
            underrun <= 1'b0;
            tx_started <= 1'b0;
        end else begin
            if (consume_frame) begin
                if (!pending_valid && tx_started) begin
                    underrun <= 1'b1;
                end
                tx_started <= 1'b1;
                pending_valid <= 1'b0;
            end

            if (accept_frame) begin
                pending_samples <= wire_samples_flat;
                pending_valid <= 1'b1;
            end
        end
    end

    adat_frame_encoder encoder_i (
        .wire_samples_flat(encoder_samples),
        .smux_active(smux_active),
        .frame_symbols(frame_symbols)
    );

    adat_nrzi_serializer serializer_i (
        .clk(adat_bit_clk),
        .rst_n(rst_n),
        .enable(serializer_enable),
        .frame_symbols(frame_symbols),
        .frame_ready(serializer_frame_ready),
        .frame_pulse(frame_pulse),
        .adat_out(adat_out)
    );

    assign serializer_enable = enable && (tx_started || pending_valid);

    logic unused_rate_family;
    assign unused_rate_family = rate_family;
endmodule

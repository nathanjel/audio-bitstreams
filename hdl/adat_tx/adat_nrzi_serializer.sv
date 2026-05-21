module adat_nrzi_serializer (
    input  logic         clk,
    input  logic         rst_n,
    input  logic         enable,
    input  logic [255:0] frame_symbols,
    output logic         frame_ready,
    output logic         frame_pulse,
    output logic         adat_out
);
    logic [255:0] current_frame_symbols;
    logic [7:0] bit_index;
    logic active;

    assign frame_ready = enable && (!active || bit_index == 8'd255);

    always_ff @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            current_frame_symbols <= '0;
            bit_index <= 8'd0;
            active <= 1'b0;
            adat_out <= 1'b0;
            frame_pulse <= 1'b0;
        end else begin
            frame_pulse <= 1'b0;

            if (!enable) begin
                current_frame_symbols <= '0;
                bit_index <= 8'd0;
                active <= 1'b0;
                adat_out <= 1'b0;
            end else if (!active) begin
                current_frame_symbols <= frame_symbols;
                bit_index <= 8'd0;
                active <= 1'b1;
            end else begin
                if (current_frame_symbols[bit_index]) begin
                    adat_out <= ~adat_out;
                end

                if (bit_index == 8'd255) begin
                    current_frame_symbols <= frame_symbols;
                    bit_index <= 8'd0;
                    frame_pulse <= 1'b1;
                end else begin
                    bit_index <= bit_index + 8'd1;
                end
            end
        end
    end
endmodule

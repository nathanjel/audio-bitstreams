module adat_frame_encoder (
    input  logic [191:0] wire_samples_flat,
    input  logic         smux_active,
    output logic [255:0] frame_symbols
);
    logic [195:0] payload;

    always_comb begin
        payload = '0;
        frame_symbols = '0;

        for (int ch = 0; ch < 8; ch++) begin
            for (int bit_idx = 0; bit_idx < 24; bit_idx++) begin
                payload[ch * 24 + bit_idx] =
                    wire_samples_flat[ch * 24 + (23 - bit_idx)];
            end
        end

        payload[192] = 1'b0;
        payload[193] = 1'b0;
        payload[194] = smux_active;
        payload[195] = 1'b0;

        frame_symbols[10] = 1'b1;
        for (int group = 0; group < 49; group++) begin
            for (int bit_idx = 0; bit_idx < 4; bit_idx++) begin
                frame_symbols[11 + group * 5 + bit_idx] =
                    payload[group * 4 + bit_idx];
            end
            frame_symbols[11 + group * 5 + 4] = 1'b1;
        end
    end
endmodule

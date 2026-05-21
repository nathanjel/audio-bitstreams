module stage3_spdif_parser #(
    parameter int SAMPLE_BITS = 24
) (
    input  logic clk,
    input  logic rst_n,
    input  logic subframe_valid,
    input  logic [31:0] subframe_bits,
    output logic sample_valid,
    output logic signed [31:0] sample_out,
    output logic channel_right,
    output logic frame_start,
    output logic parity_error,
    output logic valid_flag,
    output logic user_flag,
    output logic channel_status_flag,
    output logic [3:0] preamble_bits
);
    function automatic logic odd_parity_27(input logic [26:0] bits);
        logic parity;
        int i;
        begin
            parity = 1'b0;
            for (i = 0; i < 27; i++) begin
                parity = parity ^ bits[i];
            end
            odd_parity_27 = ~parity;
        end
    endfunction

    function automatic logic signed [31:0] sign_extend24(input logic [23:0] v);
        begin
            sign_extend24 = $signed({{8{v[23]}}, v});
        end
    endfunction

    function automatic logic signed [31:0] sign_extend16(input logic [15:0] v);
        begin
            sign_extend16 = $signed({{16{v[15]}}, v});
        end
    endfunction

    always_ff @(posedge clk) begin
        if (!rst_n) begin
            sample_valid <= 1'b0;
            sample_out <= 32'sd0;
            channel_right <= 1'b0;
            frame_start <= 1'b0;
            parity_error <= 1'b0;
            valid_flag <= 1'b0;
            user_flag <= 1'b0;
            channel_status_flag <= 1'b0;
            preamble_bits <= 4'd0;
        end else begin
            sample_valid <= 1'b0;
            if (subframe_valid) begin
                logic parity_expected;
                logic [23:0] sample24;
                logic [15:0] sample16;

                sample_valid <= 1'b1;
                preamble_bits <= subframe_bits[3:0];
                frame_start <= (subframe_bits[3:0] == 4'b0001);   // B: raw bit sequence 1000
                channel_right <= (subframe_bits[3:0] == 4'b0101); // W: raw bit sequence 1010

                sample24 = subframe_bits[27:4];
                sample16 = subframe_bits[19:4];
                if (SAMPLE_BITS == 16) begin
                    sample_out <= sign_extend16(sample16);
                end else begin
                    sample_out <= sign_extend24(sample24);
                end

                valid_flag <= subframe_bits[28];
                user_flag <= subframe_bits[29];
                channel_status_flag <= subframe_bits[30];

                parity_expected = odd_parity_27(subframe_bits[30:4]);
                parity_error <= (subframe_bits[31] != parity_expected);
            end
        end
    end
endmodule

module stage2_bmc_decoder (
    input  logic clk,
    input  logic rst_n,
    input  logic locked,
    input  logic halfcell_valid,
    input  logic halfcell_level,
    output logic subframe_valid,
    output logic [31:0] subframe_bits
);
    typedef enum logic [0:0] {
        SEARCH_PREAMBLE = 1'b0,
        COLLECT_PAYLOAD = 1'b1
    } state_t;

    state_t state;

    logic [7:0] half_window;
    logic [3:0] half_count;
    logic pair_phase;
    logic pair_first;
    logic [4:0] bit_index;

    function automatic logic [2:0] preamble_code(input logic [7:0] levels);
        begin
            if (levels == 8'b11101000 || levels == 8'b00010111) begin
                preamble_code = 3'd1; // B
            end else if (levels == 8'b11100010 || levels == 8'b00011101) begin
                preamble_code = 3'd2; // M
            end else if (levels == 8'b11100100 || levels == 8'b00011011) begin
                preamble_code = 3'd3; // W
            end else begin
                preamble_code = 3'd0;
            end
        end
    endfunction

    function automatic logic [3:0] raw_preamble_bits(input logic [2:0] code);
        begin
            case (code)
                3'd1: raw_preamble_bits = 4'b0001; // B: raw bit sequence 1000
                3'd2: raw_preamble_bits = 4'b1001; // M
                3'd3: raw_preamble_bits = 4'b0101; // W: raw bit sequence 1010
                default: raw_preamble_bits = 4'b0000;
            endcase
        end
    endfunction

    always_ff @(posedge clk) begin
        if (!rst_n) begin
            state <= SEARCH_PREAMBLE;
            half_window <= 8'd0;
            half_count <= 4'd0;
            pair_phase <= 1'b0;
            pair_first <= 1'b0;
            bit_index <= 5'd0;
            subframe_valid <= 1'b0;
            subframe_bits <= 32'd0;
        end else begin
            subframe_valid <= 1'b0;

            if (!locked) begin
                state <= SEARCH_PREAMBLE;
                half_count <= 4'd0;
                pair_phase <= 1'b0;
                bit_index <= 5'd0;
            end else if (halfcell_valid) begin
                logic [7:0] next_window;
                logic [2:0] pcode;

                next_window = {half_window[6:0], halfcell_level};
                half_window <= next_window;
                if (half_count < 4'd8) begin
                    half_count <= half_count + 4'd1;
                end

                case (state)
                    SEARCH_PREAMBLE: begin
                        if (half_count >= 4'd7) begin
                            pcode = preamble_code(next_window);
                            if (pcode != 3'd0) begin
                                subframe_bits[3:0] <= raw_preamble_bits(pcode);
                                bit_index <= 5'd4;
                                pair_phase <= 1'b0;
                                state <= COLLECT_PAYLOAD;
                            end
                        end
                    end
                    COLLECT_PAYLOAD: begin
                        if (!pair_phase) begin
                            pair_first <= halfcell_level;
                            pair_phase <= 1'b1;
                        end else begin
                            subframe_bits[bit_index] <= pair_first ^ halfcell_level;
                            pair_phase <= 1'b0;
                            if (bit_index == 5'd31) begin
                                subframe_valid <= 1'b1;
                                state <= SEARCH_PREAMBLE;
                                bit_index <= 5'd0;
                            end else begin
                                bit_index <= bit_index + 5'd1;
                            end
                        end
                    end
                    default: begin
                        state <= SEARCH_PREAMBLE;
                    end
                endcase
            end
        end
    end
endmodule

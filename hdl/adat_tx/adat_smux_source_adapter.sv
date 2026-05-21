module adat_smux_source_adapter (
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

    output logic         wire_valid,
    input  logic         wire_ready,
    output logic [191:0] wire_samples_flat,
    output logic         smux_active,

    output logic         underrun,
    output logic         frame_pulse
);
    typedef enum logic [0:0] {
        BUILD_FRAME = 1'b0,
        HOLD_FRAME = 1'b1
    } state_t;

    state_t state;
    logic [191:0] build_frame;
    logic [1:0] phase_idx;
    logic [1:0] pair_idx;

    assign smux_active = smux_mode != 2'd0;

    function automatic logic [1:0] max_phase(input logic [1:0] mode);
        begin
            case (mode)
                2'd1: max_phase = 2'd1;
                2'd2: max_phase = 2'd3;
                default: max_phase = 2'd0;
            endcase
        end
    endfunction

    function automatic logic [1:0] max_pair(input logic [1:0] mode);
        begin
            case (mode)
                2'd1: max_pair = 2'd1;
                2'd2: max_pair = 2'd0;
                default: max_pair = 2'd3;
            endcase
        end
    endfunction

    function automatic logic pair_enabled(
        input logic [3:0] mask,
        input logic [1:0] pair
    );
        begin
            pair_enabled = mask[pair];
        end
    endfunction

    function automatic logic [47:0] fifo_word(
        input logic [1:0] pair
    );
        begin
            case (pair)
                2'd0: fifo_word = fifo0_data;
                2'd1: fifo_word = fifo1_data;
                2'd2: fifo_word = fifo2_data;
                default: fifo_word = fifo3_data;
            endcase
        end
    endfunction

    function automatic logic [191:0] place_word(
        input logic [191:0] frame,
        input logic [1:0] mode,
        input logic [1:0] phase,
        input logic [1:0] pair,
        input logic [47:0] word
    );
        logic [191:0] next_frame;
        logic [23:0] left;
        logic [23:0] right;
        int unsigned slot_left;
        int unsigned slot_right;
        begin
            next_frame = frame;
            left = word[23:0];
            right = word[47:24];

            case (mode)
                2'd1: begin
                    slot_left = int'(pair) * 4 + int'(phase);
                    slot_right = int'(pair) * 4 + 2 + int'(phase);
                    next_frame[slot_left * 24 +: 24] = left;
                    next_frame[slot_right * 24 +: 24] = right;
                end
                2'd2: begin
                    slot_left = int'(phase);
                    slot_right = 4 + int'(phase);
                    next_frame[slot_left * 24 +: 24] = left;
                    next_frame[slot_right * 24 +: 24] = right;
                end
                default: begin
                    slot_left = int'(pair) * 2;
                    slot_right = int'(pair) * 2 + 1;
                    next_frame[slot_left * 24 +: 24] = left;
                    next_frame[slot_right * 24 +: 24] = right;
                end
            endcase

            place_word = next_frame;
        end
    endfunction

    wire active_pair = pair_enabled(active_pair_mask, pair_idx);
    wire current_empty = fifo_empty[pair_idx];
    wire current_valid = active_pair && !current_empty;
    wire at_last_pair = pair_idx == max_pair(smux_mode);
    wire at_last_phase = phase_idx == max_phase(smux_mode);
    wire at_last_step = at_last_pair && at_last_phase;

    always_comb begin
        fifo_rd_en = 4'd0;
        if (enable && state == BUILD_FRAME && current_valid) begin
            fifo_rd_en[pair_idx] = 1'b1;
        end
    end

    always_ff @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            state <= BUILD_FRAME;
            build_frame <= '0;
            phase_idx <= 2'd0;
            pair_idx <= 2'd0;
            wire_valid <= 1'b0;
            wire_samples_flat <= '0;
            underrun <= 1'b0;
            frame_pulse <= 1'b0;
        end else begin
            frame_pulse <= 1'b0;

            if (!enable) begin
                state <= BUILD_FRAME;
                build_frame <= '0;
                phase_idx <= 2'd0;
                pair_idx <= 2'd0;
                wire_valid <= 1'b0;
                wire_samples_flat <= '0;
                underrun <= 1'b0;
            end else begin
                case (state)
                    BUILD_FRAME: begin
                        logic [191:0] next_frame;
                        logic [47:0] word;

                        word = current_valid ? fifo_word(pair_idx) : 48'd0;
                        next_frame = place_word(
                            build_frame,
                            smux_mode,
                            phase_idx,
                            pair_idx,
                            word
                        );

                        build_frame <= next_frame;
                        if (active_pair && current_empty) begin
                            underrun <= 1'b1;
                        end

                        if (at_last_step) begin
                            wire_samples_flat <= next_frame;
                            wire_valid <= 1'b1;
                            state <= HOLD_FRAME;
                            build_frame <= '0;
                            phase_idx <= 2'd0;
                            pair_idx <= 2'd0;
                        end else if (at_last_pair) begin
                            pair_idx <= 2'd0;
                            phase_idx <= phase_idx + 2'd1;
                        end else begin
                            pair_idx <= pair_idx + 2'd1;
                        end
                    end

                    HOLD_FRAME: begin
                        if (wire_ready) begin
                            wire_valid <= 1'b0;
                            frame_pulse <= 1'b1;
                            state <= BUILD_FRAME;
                        end
                    end

                    default: begin
                        state <= BUILD_FRAME;
                    end
                endcase
            end
        end
    end
endmodule

module spdif_edge_cdr_100m #(
    parameter int CLK_HZ = 100_000_000,
    parameter int INTERVAL_TOLERANCE_CLKS = 1,
    parameter int DETECT_EDGE_COUNT = 32,
    parameter int LOCK_SCORE_THRESHOLD = 64,
    parameter int LOCK_SCORE_MARGIN = 8,
    parameter int LOCK_ACQUIRE_COUNT = 16,
    parameter int LOCK_LOSS_COUNT = 4
) (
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
    localparam int RATE_COUNT = 6;
    localparam int MAX_GAP_CLKS_UNLOCKED = 80;

    logic line_meta;
    logic line_sync;
    logic line_prev;
    logic prior_level;
    logic seen_first_edge;
    logic [15:0] edge_counter;
    logic [7:0] lock_score;
    logic [7:0] candidate_score [RATE_COUNT];
    logic [7:0] detect_edges;
    logic [2:0] queued_count;
    logic queued_level;

    function automatic int sample_rate_hz(input logic [2:0] code);
        begin
            case (code)
                3'd1: sample_rate_hz = 44_100;
                3'd2: sample_rate_hz = 48_000;
                3'd3: sample_rate_hz = 88_200;
                3'd4: sample_rate_hz = 96_000;
                3'd5: sample_rate_hz = 176_400;
                3'd6: sample_rate_hz = 192_000;
                default: sample_rate_hz = 0;
            endcase
        end
    endfunction

    function automatic int rounded_interval(input logic [2:0] code, input int cells);
        int denom;
        begin
            denom = 128 * sample_rate_hz(code);
            if (denom == 0) begin
                rounded_interval = 0;
            end else begin
                rounded_interval = ((CLK_HZ * cells) + (denom / 2)) / denom;
            end
        end
    endfunction

    function automatic logic in_window(input logic [15:0] value, input int center);
        int lo;
        int hi;
        begin
            lo = center - INTERVAL_TOLERANCE_CLKS;
            hi = center + INTERVAL_TOLERANCE_CLKS;
            if (lo < 1) begin
                lo = 1;
            end
            in_window = (center > 0) && (int'(value) >= lo) && (int'(value) <= hi);
        end
    endfunction

    function automatic logic [1:0] classify_interval(
        input logic [15:0] value,
        input logic [2:0] code
    );
        begin
            if (in_window(value, rounded_interval(code, 1))) begin
                classify_interval = 2'd1;
            end else if (in_window(value, rounded_interval(code, 2))) begin
                classify_interval = 2'd2;
            end else if (in_window(value, rounded_interval(code, 3))) begin
                classify_interval = 2'd3;
            end else begin
                classify_interval = 2'd0;
            end
        end
    endfunction

    function automatic logic [2:0] interval_score(
        input logic [15:0] value,
        input logic [2:0] code
    );
        int err;
        int best_err;
        int center;
        int cells;
        begin
            best_err = 32'h7fff_ffff;
            for (cells = 1; cells <= 3; cells++) begin
                center = rounded_interval(code, cells);
                err = int'(value) - center;
                if (err < 0) begin
                    err = -err;
                end
                if (err < best_err) begin
                    best_err = err;
                end
            end

            if (best_err == 0) begin
                interval_score = 3'd3;
            end else if (best_err <= INTERVAL_TOLERANCE_CLKS) begin
                interval_score = 3'd1;
            end else begin
                interval_score = 3'd0;
            end
        end
    endfunction

    function automatic logic [15:0] max_gap_clks(input logic [2:0] code);
        begin
            if (code == 3'd0) begin
                max_gap_clks = 16'(MAX_GAP_CLKS_UNLOCKED);
            end else begin
                max_gap_clks = 16'(rounded_interval(code, 4) + INTERVAL_TOLERANCE_CLKS + 2);
            end
        end
    endfunction

    function automatic logic [7:0] sat_add_score(input logic [7:0] value, input logic [2:0] delta);
        begin
            if (int'(value) > (255 - int'(delta))) begin
                sat_add_score = 8'hff;
            end else begin
                sat_add_score = value + {5'd0, delta};
            end
        end
    endfunction

    always_ff @(posedge clk) begin
        if (!rst_n) begin
            line_meta <= 1'b0;
            line_sync <= 1'b0;
            line_prev <= 1'b0;
            prior_level <= 1'b0;
            seen_first_edge <= 1'b0;
            edge_counter <= 16'd0;
            lock_score <= 8'd0;
            locked <= 1'b0;
            sample_rate_code <= 3'd0;
            halfcell_valid <= 1'b0;
            halfcell_level <= 1'b0;
            edge_seen <= 1'b0;
            invalid_interval <= 1'b0;
            edge_interval_clks <= 16'd0;
            queued_count <= 3'd0;
            queued_level <= 1'b0;
            detect_edges <= 8'd0;
            for (int i = 0; i < RATE_COUNT; i++) begin
                candidate_score[i] <= 8'd0;
            end
        end else begin
            logic edge_now;
            logic [1:0] interval_cells;
            logic next_locked;
            logic [2:0] next_sample_rate_code;
            logic [7:0] next_scores [RATE_COUNT];
            logic [7:0] best_score;
            logic [7:0] second_score;
            logic [2:0] best_code;
            logic any_candidate_hit;

            line_meta <= line_in;
            line_sync <= line_meta;
            line_prev <= line_sync;

            edge_now = (line_sync != line_prev);
            interval_cells = classify_interval(edge_counter, sample_rate_code);
            next_locked = locked;
            next_sample_rate_code = sample_rate_code;

            for (int i = 0; i < RATE_COUNT; i++) begin
                next_scores[i] = candidate_score[i];
            end

            edge_seen <= edge_now;
            invalid_interval <= 1'b0;
            halfcell_valid <= 1'b0;

            if (queued_count != 3'd0 && locked) begin
                halfcell_valid <= 1'b1;
                halfcell_level <= queued_level;
                queued_count <= queued_count - 3'd1;
            end

            if (edge_now) begin
                edge_interval_clks <= edge_counter;
                edge_counter <= 16'd1;

                if (!seen_first_edge) begin
                    seen_first_edge <= 1'b1;
                end else if (!locked) begin
                    any_candidate_hit = 1'b0;
                    for (int i = 0; i < RATE_COUNT; i++) begin
                        logic [2:0] score_delta;

                        score_delta = interval_score(edge_counter, 3'(i + 1));
                        if (score_delta != 3'd0) begin
                            next_scores[i] = sat_add_score(candidate_score[i], score_delta);
                            any_candidate_hit = 1'b1;
                        end else if (candidate_score[i] != 8'd0) begin
                            next_scores[i] = candidate_score[i] - 8'd1;
                        end
                    end

                    if (detect_edges != 8'hff) begin
                        detect_edges <= detect_edges + 8'd1;
                    end

                    best_score = 8'd0;
                    second_score = 8'd0;
                    best_code = 3'd0;
                    for (int i = 0; i < RATE_COUNT; i++) begin
                        if (next_scores[i] > best_score) begin
                            second_score = best_score;
                            best_score = next_scores[i];
                            best_code = 3'(i + 1);
                        end else if (next_scores[i] > second_score) begin
                            second_score = next_scores[i];
                        end
                    end

                    if (any_candidate_hit
                        && int'(detect_edges) >= (DETECT_EDGE_COUNT - 1)
                        && int'(best_score) >= LOCK_SCORE_THRESHOLD
                        && int'(best_score) >= (int'(second_score) + LOCK_SCORE_MARGIN)) begin
                        next_locked = 1'b1;
                        next_sample_rate_code = best_code;
                        lock_score <= 8'(LOCK_ACQUIRE_COUNT);
                    end
                end else if (interval_cells != 2'd0) begin
                    if (lock_score != 8'hff) begin
                        lock_score <= lock_score + 8'd1;
                    end

                    if (queued_count == 3'd0) begin
                        queued_count <= {1'b0, interval_cells};
                        queued_level <= prior_level;
                    end
                end else begin
                    invalid_interval <= 1'b1;
                    if (lock_score != 8'd0) begin
                        lock_score <= lock_score - 8'd1;
                    end
                    if (int'(lock_score) <= (LOCK_LOSS_COUNT + 1)) begin
                        next_locked = 1'b0;
                        next_sample_rate_code = 3'd0;
                    end
                end

                prior_level <= line_sync;
            end else begin
                if (edge_counter != 16'hffff) begin
                    edge_counter <= edge_counter + 16'd1;
                end
                if (seen_first_edge && edge_counter > max_gap_clks(sample_rate_code)) begin
                    invalid_interval <= locked;
                    if (locked && lock_score != 8'd0) begin
                        lock_score <= lock_score - 8'd1;
                    end
                    if (locked && int'(lock_score) <= (LOCK_LOSS_COUNT + 1)) begin
                        next_locked = 1'b0;
                        next_sample_rate_code = 3'd0;
                    end
                end
            end

            for (int i = 0; i < RATE_COUNT; i++) begin
                candidate_score[i] <= next_scores[i];
            end

            locked <= next_locked;
            sample_rate_code <= next_sample_rate_code;
            if (!next_locked) begin
                queued_count <= 3'd0;
                if (locked) begin
                    detect_edges <= 8'd0;
                    for (int i = 0; i < RATE_COUNT; i++) begin
                        candidate_score[i] <= 8'd0;
                    end
                end
            end
        end
    end
endmodule

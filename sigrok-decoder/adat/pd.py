##
## This file is part of the libsigrokdecode project.
##
## Copyright (C) 2026
##
## This program is free software; you can redistribute it and/or modify
## it under the terms of the GNU General Public License as published by
## the Free Software Foundation; either version 2 of the License, or
## (at your option) any later version.
##

import sigrokdecode as srd


ADAT_SYNC = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
SYNC_BITS = len(ADAT_SYNC)
SLOT_BITS = 24
SLOTS_PER_FRAME = 8
USER_BITS = 4
PAYLOAD_BITS = SLOT_BITS * SLOTS_PER_FRAME + USER_BITS
CODED_GROUP_BITS = 5
CODED_PAYLOAD_BITS = (PAYLOAD_BITS // 4) * CODED_GROUP_BITS
FRAME_BITS = SYNC_BITS + CODED_PAYLOAD_BITS


class Decoder(srd.Decoder):
    api_version = 3
    id = 'adat'
    name = 'ADAT'
    longname = 'Alesis Digital Audio Transfer'
    desc = 'Decodes ADAT lightpipe from a single physical data line.'
    license = 'gplv2+'
    inputs = ['logic']
    outputs = []
    tags = ['Audio']
    channels = (
        {'id': 'data', 'name': 'Data', 'desc': 'ADAT data line'},
    )
    options = (
        {'id': 'min_lock_frames', 'desc': 'Minimum frames for lock estimate', 'default': '3', 'values': ('1', '2', '3', '4', '5', '6')},
        {'id': 'resync_on_error', 'desc': 'Resync on timing/frame errors', 'default': 'yes', 'values': ('yes', 'no')},
        {'id': 'nominal_bitrate', 'desc': 'Nominal bit rate (Hz, 0=auto)', 'default': '0'},
        {'id': 'smux_mode_on_flag', 'desc': 'S/MUX mode when SMUX user bit is 1', 'default': '2x', 'values': ('2x', '4x')},
        {'id': 'show_what', 'desc': 'Data displayed in annotations', 'default': 'channels', 'values': ('both', 'channels', 'slots')},
    )
    annotations = (
        ('timing', 'Timing Info'),
        ('sync', 'Frame Sync'),
        ('bit', 'Bit'),
        ('slot', 'Slot Value'),
        ('sample', 'Sample Value'),
        ('error', 'Error'),
        ('user', 'User Bits'),
    )
    annotation_rows = (
        ('bits', 'Bits', (2,)),
        ('frame', 'Frame', (1, 3, 4, 6)),
        ('info', 'Info', (0, 5)),
    )

    def __init__(self):
        self.reset()

    def reset(self):
        self.samplerate = None
        self.out_ann = None
        self.prev_edge = None
        self.locked = False
        self.ui = None
        self.pulse_widths = []
        self.sync_window = []
        self.in_frame = False
        self.payload = []
        self.frame_count = 0
        self.level_after_prev_edge = None
        self.prev_cell_level = None
        self.bit_index = 0
        self.sync_locked = False
        self.sync_tentative_start = None
        self.last_sync_start = None

    def start(self):
        self.out_ann = self.register(srd.OUTPUT_ANN)

    def metadata(self, key, value):
        if key == srd.SRD_CONF_SAMPLERATE:
            self.samplerate = value

    def putx(self, ss, es, data):
        self.put(ss, es, self.out_ann, data)

    def _opt_int(self, name, default):
        v = self.options.get(name, default)
        try:
            return int(v)
        except Exception:
            return default

    def _resync_on_error(self):
        return self.options.get('resync_on_error', 'yes') == 'yes'

    def _smux_mode_on_flag(self):
        return self.options.get('smux_mode_on_flag', '2x')

    def _show_channels_on(self):
        return self.options.get('show_what', 'channels') in ('both', 'channels')

    def _show_slots_on(self):
        return self.options.get('show_what', 'slots') in ('both', 'slots')

    def _emit_lock_info(self, ss, es):
        if not self.samplerate or not self.ui:
            self.putx(ss, es, [0, ['ADAT clock lock']])
            return
        bit_rate = self.samplerate / self.ui
        frame_rate = bit_rate / FRAME_BITS
        self.putx(
            ss,
            es,
            [0, ['Frame rate: %6.2f kHz; Bit rate: %6.3f MBit/s' %
                 (frame_rate / 1000.0, bit_rate / 1000000.0)]],
        )

    def _try_lock_clock(self, ss, es, width):
        self.pulse_widths.append(width)
        min_frames = self._opt_int('min_lock_frames', 3)
        min_pulses = max(12, min_frames * 24)
        if len(self.pulse_widths) < min_pulses:
            return

        nominal = self._opt_int('nominal_bitrate', 0)
        if nominal > 0 and self.samplerate:
            nominal_ui = self.samplerate / nominal
        else:
            nominal_ui = None

        widths = sorted(self.pulse_widths)
        small = widths[:max(5, len(widths) // 6)]
        ui_est = sum(small) / len(small)
        if nominal_ui:
            ui_est = (ui_est + nominal_ui) * 0.5

        if ui_est < 1.0:
            self.putx(ss, es, [5, ['Clock recovery failed (UI < 1 sample)']])
            self.pulse_widths = self.pulse_widths[-min_pulses:]
            return

        self.ui = ui_est
        self.locked = True
        self.sync_window = []
        self.payload = []
        self.in_frame = False
        self.bit_index = 0
        self.prev_cell_level = None
        self.sync_locked = False
        self.sync_tentative_start = None
        self.last_sync_start = None
        self._emit_lock_info(ss, es)

    def _drop_lock(self):
        self.sync_window = []
        self.in_frame = False
        self.payload = []
        self.bit_index = 0
        self.prev_cell_level = None
        self.sync_locked = False
        self.sync_tentative_start = None
        self.last_sync_start = None

    def _finalize_frame(self):
        if len(self.payload) != CODED_PAYLOAD_BITS:
            if self._resync_on_error():
                self.putx(
                    self.payload[0][1] if self.payload else 0,
                    self.payload[-1][2] if self.payload else 0,
                    [5, ['Frame payload size mismatch']],
                )
            self.in_frame = False
            self.payload = []
            return

        payload_bits = []
        groups = PAYLOAD_BITS // 4
        for group_idx in range(groups):
            start = group_idx * CODED_GROUP_BITS
            chunk = self.payload[start:start + CODED_GROUP_BITS]
            forced = chunk[4][0]
            if forced != 1:
                self.putx(chunk[4][1], chunk[4][2], [5, ['Malformed 4b+1 group (forced bit != 1)']])
                self.in_frame = False
                self.payload = []
                if self._resync_on_error():
                    self.sync_locked = False
                    self.sync_tentative_start = None
                    self.last_sync_start = None
                return
            payload_bits.extend([chunk[0][0], chunk[1][0], chunk[2][0], chunk[3][0]])

        audio_bits = payload_bits[:SLOT_BITS * SLOTS_PER_FRAME]
        user_bits = payload_bits[SLOT_BITS * SLOTS_PER_FRAME:]
        slot_values = []
        slot_ranges = []

        for slot in range(SLOTS_PER_FRAME):
            start = slot * SLOT_BITS
            chunk = audio_bits[start:start + SLOT_BITS]
            value = 0
            for bit in chunk:
                value = (value << 1) | bit

            symbol_start = slot * 30
            symbol_end = symbol_start + 30
            ss = self.payload[symbol_start][1]
            es = self.payload[symbol_end - 1][2]
            if self._show_slots_on():
                self.putx(ss, es, [3, ['Slot %d: 0x%06x' % (slot, value)]])
                self.putx(ss, es, [4, ['S%d=0x%06x' % (slot, value)]])
            slot_values.append(value)
            slot_ranges.append((ss, es))

        user_start = SLOTS_PER_FRAME * 30
        user_end = user_start + 5
        uss = self.payload[user_start][1]
        ues = self.payload[user_end - 1][2]
        self.putx(
            uss,
            ues,
            [6, ['User: TC=%d MIDI=%d SMUX=%d RES=%d' %
                 (user_bits[0], user_bits[1], user_bits[2], user_bits[3])]],
        )

        smux_bit = user_bits[2]
        selected_smux = self._smux_mode_on_flag()
        if smux_bit == 0:
            factor = 1
            if selected_smux == '4x':
                self.putx(
                    uss,
                    ues,
                    [5, ['S/MUX 4x selected but SMUX user bit is 0, falling back to x1']],
                )
        else:
            factor = 4 if selected_smux == '4x' else 2

        if self._show_channels_on():
            logical_channels = SLOTS_PER_FRAME // factor
            for ch in range(logical_channels):
                slot_start = ch * factor
                slot_end = slot_start + factor - 1
                css = slot_ranges[slot_start][0]
                ces = slot_ranges[slot_end][1]
                vals = slot_values[slot_start:slot_end + 1]
                if factor == 1:
                    text = 'C%d=0x%06x (x1)' % (ch, vals[0])
                else:
                    joined = ' '.join(['0x%06x' % v for v in vals])
                    text = 'C%d=[%s] (x%d)' % (ch, joined, factor)
                self.putx(css, ces, [4, [text]])

        self.frame_count += 1
        self.in_frame = False
        self.payload = []

    def _consume_symbol(self, symbol, ss, es):
        self.putx(ss, es, [2, [str(symbol)]])

        if not self.in_frame:
            self.sync_window.append((symbol, ss, es))
            if len(self.sync_window) > SYNC_BITS:
                self.sync_window.pop(0)
            if len(self.sync_window) == SYNC_BITS:
                only_symbols = [b for (b, _, _) in self.sync_window]
                if only_symbols == ADAT_SYNC:
                    sync_start = self.bit_index - SYNC_BITS + 1
                    if not self.sync_locked:
                        if self.sync_tentative_start is None:
                            self.sync_tentative_start = sync_start
                        else:
                            delta = sync_start - self.sync_tentative_start
                            if abs(delta - FRAME_BITS) <= 2:
                                self.sync_locked = True
                                self.last_sync_start = sync_start
                                self.in_frame = True
                                self.payload = []
                                self.putx(self.sync_window[0][1], self.sync_window[-1][2], [1, ['Frame sync']])
                            else:
                                self.sync_tentative_start = sync_start
                    else:
                        delta = sync_start - self.last_sync_start
                        if abs(delta - FRAME_BITS) <= 2:
                            self.last_sync_start = sync_start
                            self.in_frame = True
                            self.payload = []
                            self.putx(self.sync_window[0][1], self.sync_window[-1][2], [1, ['Frame sync']])
                        elif delta > FRAME_BITS + 2:
                            self.sync_locked = False
                            self.sync_tentative_start = sync_start
                            self.last_sync_start = None
                            self.putx(self.sync_window[0][1], self.sync_window[-1][2], [5, ['Frame sync phase lost']])
            self.bit_index += 1
            return

        self.payload.append((symbol, ss, es))
        if len(self.payload) == CODED_PAYLOAD_BITS:
            self._finalize_frame()
        self.bit_index += 1

    def _decode_run(self, ss, es, run_level):
        width = es - ss
        run_cells = max(1, int(round(width / self.ui)))
        snapped = run_cells * self.ui
        drift = abs(width - snapped)

        if drift > self.ui * 0.45:
            self.putx(ss, es, [5, ['Timing drift: pulse=%d ui=%d' % (width, run_cells)]])
            if self._resync_on_error():
                self.locked = False
                self.pulse_widths = []
                self._drop_lock()
                return

        level = 1 if run_level else 0
        for i in range(run_cells):
            bss = int(round(ss + i * self.ui))
            bes = int(round(ss + (i + 1) * self.ui))
            prev = self.prev_cell_level if self.prev_cell_level is not None else 0
            symbol = prev ^ level
            self.prev_cell_level = level
            self._consume_symbol(symbol, bss, bes)

    def decode(self):
        # Wait for first edge to initialize edge timing.
        (data,) = self.wait({0: 'e'})
        self.prev_edge = self.samplenum
        self.level_after_prev_edge = data

        while True:
            (data,) = self.wait({0: 'e'})
            edge = self.samplenum
            width = edge - self.prev_edge
            ss = self.prev_edge
            es = edge
            self.prev_edge = edge

            if width <= 0:
                continue

            if not self.locked:
                self._try_lock_clock(ss, es, width)
                continue

            # Track UI using short pulses to follow slow drift.
            if width <= self.ui * 1.35:
                self.ui = self.ui * 0.9 + width * 0.1

            self._decode_run(ss, es, self.level_after_prev_edge)
            self.level_after_prev_edge = data

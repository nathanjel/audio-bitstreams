SIM ?= verilator
TOPLEVEL_LANG ?= verilog
STAGE ?= stage1
SAMPLE_RATE_HZ ?= 48000
PWD := $(shell pwd)
REPO_ROOT := $(abspath $(PWD)/../..)
SIM_BUILD ?= sim_build_$(STAGE)
WAVE_TEST ?=
WAVE_BUILD ?= sim_build_wave_$(STAGE)_$(SAMPLE_RATE_HZ)
WAVE_RESULTS ?= results_wave_$(STAGE)_$(SAMPLE_RATE_HZ).xml

ifeq ($(TRACE),1)
COMPILE_ARGS += --trace --trace-structs
SIM_ARGS += --trace
endif

VERILOG_SOURCES = \
	$(REPO_ROOT)/hdl/spdif_rx/spdif_edge_cdr_100m.sv \
	$(REPO_ROOT)/hdl/spdif_rx/stage2_bmc_decoder.sv \
	$(REPO_ROOT)/hdl/spdif_rx/stage3_spdif_parser.sv \
	$(REPO_ROOT)/hdl/spdif_rx/spdif_rx_pipeline.sv

ADAT_TX_SOURCES = \
	$(REPO_ROOT)/hdl/adat_tx/adat_frame_encoder.sv \
	$(REPO_ROOT)/hdl/adat_tx/adat_nrzi_serializer.sv \
	$(REPO_ROOT)/hdl/adat_tx/adat_tx.sv

ADAT_SMUX_SOURCES = \
	$(REPO_ROOT)/hdl/adat_tx/adat_smux_source_adapter.sv

ifeq ($(STAGE),stage1)
	TOPLEVEL = spdif_stage1_tb
	COCOTB_TEST_MODULES = test_stage1_clock_recovery
	VERILOG_SOURCES += $(PWD)/tb/spdif_stage1_tb.sv
endif

ifeq ($(STAGE),stage2)
	TOPLEVEL = spdif_stage2_tb
	COCOTB_TEST_MODULES = test_stage2_bmc_decoder
	VERILOG_SOURCES += $(PWD)/tb/spdif_stage2_tb.sv
endif

ifeq ($(STAGE),stage3)
	TOPLEVEL = spdif_stage3_tb
	COCOTB_TEST_MODULES = test_stage3_spdif_parser
	VERILOG_SOURCES += $(PWD)/tb/spdif_stage3_tb.sv
endif

ifeq ($(STAGE),adat_tx)
	TOPLEVEL = adat_tx
	COCOTB_TEST_MODULES = test_adat_tx
	VERILOG_SOURCES = $(ADAT_TX_SOURCES)
endif

ifeq ($(STAGE),adat_smux_adapter)
	TOPLEVEL = adat_smux_source_adapter
	COCOTB_TEST_MODULES = test_adat_smux_adapter
	VERILOG_SOURCES = $(ADAT_SMUX_SOURCES)
endif

ifeq ($(STAGE),adat_smux_tx)
	TOPLEVEL = adat_smux_tx_tb
	COCOTB_TEST_MODULES = test_adat_smux_tx
	VERILOG_SOURCES = $(ADAT_SMUX_SOURCES) $(ADAT_TX_SOURCES) $(PWD)/tb/adat_smux_tx_tb.sv
endif

export PYTHONPATH := $(PWD):$(PYTHONPATH)
export SAMPLE_RATE_HZ

include $(shell cocotb-config --makefiles)/Makefile.sim

.PHONY: wave
wave:
	$(RM) dump.vcd dump.fst
	"$(MAKE)" -f $(firstword $(MAKEFILE_LIST)) sim STAGE=$(STAGE) SIM_BUILD=$(WAVE_BUILD) COCOTB_RESULTS_FILE=$(WAVE_RESULTS) COCOTB_TEST_FILTER=$(WAVE_TEST) TRACE=1
	@echo "Waveform written to $(PWD)/dump.vcd"

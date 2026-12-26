# SPDX-License-Identifier: MIT
#
# builds the leaf-spine program of ns3-load-balance with make, because its own build tool
# wants an older Python.
#
#   make -f ns-3.mk TREE=<its clone> OUT=<directory>

MODULES := core network stats internet bridge mpi traffic-control tlb clove config-store \
	applications point-to-point flow-monitor link-monitor xpath-routing drb-routing \
	tlb-probing conga-routing letflow-routing drill-routing
# for other systems, or in place of what is used here
SKIP := %/win32-system-wall-clock-ms.cc %/int64x64-cairo.cc %/cairo-wideint.cc %/int64x64-double.h \
	%/int64x64-cairo.h %/cairo-wideint-private.h %/realtime-simulator-impl.cc \
	%/wall-clock-synchronizer.cc %/realtime-simulator-impl.h %/wall-clock-synchronizer.h \
	%/sqlite-data-output.cc %/gtk-config-store.cc %/gtk-config-store.h %/model-node-creator.cc \
	%/model-typeid-creator.cc %/display-functions.cc %/xml-config.cc %/histogram-test.cc

in = $(filter-out $(SKIP),$(wildcard $(addprefix $(TREE)/src/$1/,model/*.$2 helper/*.$2 utils/*.$2)))
SOURCES := $(foreach module,$(MODULES),$(call in,$(module),cc))
OBJECTS := $(patsubst $(TREE)/src/%.cc,$(OUT)/obj/%.o,$(SOURCES))
EXAMPLE := $(TREE)/examples/load-balance

CXXFLAGS := -O2 -w -std=gnu++14 -fpermissive -I$(OUT) $(addprefix -include ,cstdint cstdlib cstring functional limits)

$(OUT)/conga: $(EXAMPLE)/conga-simulation-large.cc $(OUT)/obj/cdf.o $(OBJECTS)
	$(CXX) $(CXXFLAGS) $^ -lpthread -o $@

$(OUT)/obj/cdf.o: $(EXAMPLE)/cdf.c $(OUT)/ns3/core-config.h
	$(CC) -O2 -w -c $< -o $@

$(OUT)/obj/%.o: $(TREE)/src/%.cc $(OUT)/ns3/core-config.h
	@mkdir -p $(@D)
	$(CXX) $(CXXFLAGS) -c $< -o $@

define module_header
	for header in $(notdir $(call in,$1,h)); do echo "#include \"$$header\""; done >$(OUT)/ns3/$1-module.h

endef

$(OUT)/ns3/core-config.h:
	mkdir -p $(OUT)/ns3 $(OUT)/obj
	cp $(foreach module,$(MODULES),$(call in,$(module),h)) $(OUT)/ns3
	$(foreach module,$(MODULES),$(call module_header,$(module)))
	touch $(OUT)/ns3/config-store-config.h $(OUT)/ns3/network-config.h
	for have in INT64X64_USE_128 HAVE___UINT128_T HAVE_STDINT_H HAVE_INTTYPES_H HAVE_SYS_TYPES_H \
		HAVE_SYS_STAT_H HAVE_DIRENT_H HAVE_STDLIB_H HAVE_GETENV HAVE_SIGNAL_H HAVE_PTHREAD_H; do \
		echo "#define $$have 1"; done >$@

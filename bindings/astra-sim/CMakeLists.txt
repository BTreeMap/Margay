cmake_minimum_required(VERSION 3.22)
project(astra-sim-margay CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# ASTRA_SIM: its source. MARGAY_C: libmargay_c.a
add_subdirectory(${ASTRA_SIM} AstraSim)
add_executable(astra-sim-margay main.cc)
target_include_directories(astra-sim-margay PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/../c ${ASTRA_SIM} ${ASTRA_SIM}/extern ${ASTRA_SIM}/extern/helper)
target_link_libraries(astra-sim-margay PRIVATE AstraSim ${MARGAY_C} pthread dl m)

# rj-arith (AMD rocjitsu, MIT) built on its own, with the rj_oracle harness.
# ROCJITSU is a checkout of ROCm/rocm-systems emulation/rocjitsu with cmake/, lib/cpu/ and
# lib/arith/ (build.sh fetches them). Settings copied from rocjitsu's top-level CMakeLists.txt.

cmake_minimum_required(VERSION 3.22)
project(rj_arith_oracle LANGUAGES C CXX)

if(NOT ROCJITSU)
    message(FATAL_ERROR "set ROCJITSU to emulation/rocjitsu of ROCm/rocm-systems")
endif()

list(APPEND CMAKE_MODULE_PATH ${ROCJITSU}/cmake)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(BUILD_TESTING OFF)

if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_CXX_COMPILER_ID MATCHES "^(GNU|Clang)$")
    add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:-fno-exceptions>")
endif()
if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU" AND CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL "14")
    add_compile_options(-Wno-uninitialized)
endif()

add_subdirectory(${ROCJITSU}/lib/cpu rj_cpu)
add_subdirectory(${ROCJITSU}/lib/arith rj_arith)

add_executable(rj_oracle rj_oracle.cpp)
target_link_libraries(rj_oracle PRIVATE rj_arith)

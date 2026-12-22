# llama-cpp-sys-2 0.1.161 defines __AVXVNNI__ for Alder Lake but passes only
# /arch:AVX2 to clang-cl. Keep VNNI out of the CPU detector and baseline DLLs.
if(MSVC AND CMAKE_C_COMPILER_ID STREQUAL "Clang")
    add_compile_options("$<$<STREQUAL:$<TARGET_PROPERTY:NAME>,ggml-cpu-alderlake>:-mavxvnni>")
endif()

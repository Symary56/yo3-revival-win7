// Put before each of Lua's files (build.rs): its allocator takes and frees memory through arena.cpp.
#pragma once
#include <cstddef>
#include <cstdlib>
#include <stdlib.h>
extern "C" void* yo3_realloc(void* p, std::size_t size) noexcept;
extern "C" void yo3_free(void* p) noexcept;
#define realloc(p, size) yo3_realloc(p, size)
#define free(p) yo3_free(p)

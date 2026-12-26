// Duels that can be rewound. The core can't copy a duel, but it keeps nothing outside its duel object, and everything it
// takes comes from operator new and Lua's realloc. So a duel can live in one block of addresses of its own: saving it is
// copying the block's used part away, and rewinding it copying that back to the same place, where every pointer still
// holds. A duel's calls run between YO3_ArenaEnter(arena) and YO3_ArenaEnter(null) (core.rs); outside them, and for every
// other duel, memory comes from malloc as ever.
//
// Everything the allocator knows (its free lists, how far it is) is inside the block, so it is rewound with the rest.
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <new>
#include <string>
#ifdef _WIN32
#include <windows.h>
#else
#include <sys/mman.h>
#endif

namespace {

// Addresses set aside for a duel; memory is taken only for what it uses (a duel needs a few MB).
constexpr size_t RESERVED = size_t(1) << 30;
constexpr size_t COMMIT = size_t(1) << 20;
constexpr size_t HEADER = 16;
// 16-byte steps up to 1024, then four steps a doubling.
constexpr unsigned SMALL = 64;
constexpr unsigned CLASSES = SMALL + 1 + 4 * 21;

struct Arena {
	char* top;
	char* committed;
	char* end;
	void* free[CLASSES];
};

thread_local Arena* current = nullptr;

unsigned class_of(size_t size) {
	if(size <= SMALL * 16)
		return static_cast<unsigned>((size + 15) / 16);
	unsigned doubling = 63 - __builtin_clzll(size - 1); // 2^doubling < size <= 2^(doubling+1)
	unsigned step = static_cast<unsigned>((size - 1 - (size_t(1) << doubling)) >> (doubling - 2));
	return SMALL + 1 + 4 * (doubling - 10) + step;
}

size_t size_of(unsigned cls) {
	if(cls <= SMALL)
		return size_t(cls) * 16;
	unsigned doubling = 10 + (cls - SMALL - 1) / 4, step = (cls - SMALL - 1) % 4;
	return (size_t(1) << doubling) + (size_t(step + 1) << (doubling - 2));
}

unsigned& header(void* p) {
	return *reinterpret_cast<unsigned*>(static_cast<char*>(p) - HEADER);
}

bool commit(Arena* a, char* to) {
#ifdef _WIN32
	if(to <= a->committed)
		return true;
	size_t more = (static_cast<size_t>(to - a->committed) + COMMIT - 1) / COMMIT * COMMIT;
	if(!VirtualAlloc(a->committed, more, MEM_COMMIT, PAGE_READWRITE))
		return false;
	a->committed += more;
#else
	(void)a, (void)to;
#endif
	return true;
}

void* take(Arena* a, size_t size) {
	if(size > RESERVED / 2)
		return nullptr;
	unsigned cls = class_of(size ? size : 1);
	if(void* p = a->free[cls]) {
		std::memcpy(&a->free[cls], p, sizeof(void*));
		return p;
	}
	size_t whole = HEADER + size_of(cls);
	if(static_cast<size_t>(a->end - a->top) < whole || !commit(a, a->top + whole))
		return nullptr;
	void* p = a->top + HEADER;
	a->top += whole;
	header(p) = cls;
	return p;
}

void give(Arena* a, void* p) {
	unsigned cls = header(p);
	std::memcpy(p, &a->free[cls], sizeof(void*));
	a->free[cls] = p;
}

bool inside(const Arena* a, const void* p) {
	return p >= static_cast<const void*>(a) && p < static_cast<const void*>(a->end);
}

void* get(size_t size) {
	return current ? take(current, size) : std::malloc(size ? size : 1);
}

void drop(void* p) {
	if(!p)
		return;
	if(current && inside(current, p))
		give(current, p);
	else
		std::free(p);
}

}

void* operator new(size_t size) {
	if(void* p = get(size))
		return p;
	throw std::bad_alloc();
}
void* operator new(size_t size, const std::nothrow_t&) noexcept { return get(size); }
void* operator new[](size_t size) { return operator new(size); }
void* operator new[](size_t size, const std::nothrow_t&) noexcept { return get(size); }
void operator delete(void* p) noexcept { drop(p); }
void operator delete(void* p, size_t) noexcept { drop(p); }
void operator delete(void* p, const std::nothrow_t&) noexcept { drop(p); }
void operator delete[](void* p) noexcept { drop(p); }
void operator delete[](void* p, size_t) noexcept { drop(p); }
void operator delete[](void* p, const std::nothrow_t&) noexcept { drop(p); }

extern "C" {

// Lua's allocator calls these for realloc and free (build.rs renames them in its files).
void* yo3_realloc(void* p, size_t size) noexcept {
	if(!current || (p && !inside(current, p)))
		return std::realloc(p, size);
	if(!p)
		return take(current, size);
	size_t had = size_of(header(p));
	if(class_of(size ? size : 1) == header(p))
		return p;
	void* moved = take(current, size);
	if(!moved)
		return nullptr;
	std::memcpy(moved, p, had < size ? had : size);
	give(current, p);
	return moved;
}

void yo3_free(void* p) noexcept {
	drop(p);
}

// A new block, or null when the system has no addresses to spare.
void* YO3_ArenaNew() {
#ifdef _WIN32
	char* base = static_cast<char*>(VirtualAlloc(nullptr, RESERVED, MEM_RESERVE, PAGE_READWRITE));
	if(!base)
		return nullptr;
	if(!VirtualAlloc(base, COMMIT, MEM_COMMIT, PAGE_READWRITE)) {
		VirtualFree(base, 0, MEM_RELEASE);
		return nullptr;
	}
#else
	void* got = mmap(nullptr, RESERVED, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
	if(got == MAP_FAILED)
		return nullptr;
	char* base = static_cast<char*>(got);
#endif
	Arena* a = reinterpret_cast<Arena*>(base);
	std::memset(a, 0, sizeof(Arena));
	a->top = base + (sizeof(Arena) + 15) / 16 * 16;
	a->committed = base + COMMIT;
	a->end = base + RESERVED;
	return a;
}

void YO3_ArenaFree(void* arena) {
#ifdef _WIN32
	VirtualFree(arena, 0, MEM_RELEASE);
#else
	munmap(arena, RESERVED);
#endif
}

// This thread's memory comes from `arena` (null: malloc) from now on; the one before.
void* YO3_ArenaEnter(void* arena) {
	Arena* before = current;
	current = static_cast<Arena*>(arena);
	return before;
}

// The bytes in use from the block's start.
size_t YO3_ArenaUsed(const void* arena) {
	return static_cast<size_t>(static_cast<const Arena*>(arena)->top - static_cast<const char*>(arena));
}

// Whether the C++ library's own code takes its memory here too: a string that grew inside it (libstdc++ holds
// std::string's code) must be in the block, or a rewind would leave it pointing at freed memory.
int YO3_ArenaHolds(void* arena) {
	void* before = YO3_ArenaEnter(arena);
	bool in;
	{
		std::string s;
		s.append(100, 'x');
		s.reserve(5000);
		s.append(6000, 'y');
		in = inside(static_cast<Arena*>(arena), s.data());
	}
	YO3_ArenaEnter(before);
	return in;
}

}

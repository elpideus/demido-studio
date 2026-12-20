# BoringSSL (btls-sys, under the web search's browser-like handshake) on Windows ARM64, built natively with MSVC.
# BoringSSL's assembly needs clang there; with MSVC the x86 files were chosen and the link failed (release dry run
# of 2026-12-21). btls-sys turns assembly off itself only when cross-compiling for Windows; a native ARM64 build is
# given the same here, through cmake-rs's CMAKE_TOOLCHAIN_FILE_<target>. No system name is set, so CMake does not
# think it is cross-compiling.
set(OPENSSL_NO_ASM ON CACHE BOOL "BoringSSL without assembly: MSVC cannot assemble it on ARM64" FORCE)

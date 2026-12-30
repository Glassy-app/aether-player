#!/usr/bin/env bash
# llvm-mingw ships compiler-rt instead of libgcc; rust's windows-gnu target
# requests -lgcc/-lgcc_eh. Create compatibility symlinks (run once per toolchain).
TC="${1:-/home/z/my-project/toolchain/llvm-mingw}"
B=$(find "$TC/lib/clang" -name "libclang_rt.builtins-x86_64.a" | head -1)
[ -z "$B" ] && { echo "builtins lib not found under $TC"; exit 1; }
mkdir -p "$TC/x86_64-w64-mingw32/lib"
for d in "$TC/x86_64-w64-mingw32/lib" "$TC/lib"; do
  ln -sf "$B" "$d/libgcc.a"
  ln -sf "$B" "$d/libgcc_eh.a"
done
echo "libgcc compat symlinks created in $TC"

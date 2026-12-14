#!/bin/sh
# Run from the repository root on Linux with rustup's llvm-tools-preview installed.
set -eu
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
tools="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin"
export CARGO_TARGET_DIR="$work/target" RUSTFLAGS="-Cinstrument-coverage"
export LLVM_PROFILE_FILE="$work/%m-%p.profraw"
cargo test --locked >&2
"$tools/llvm-profdata" merge -sparse "$work"/*.profraw -o "$work/profile"
bin="$CARGO_TARGET_DIR/debug"
set --
for file in "$bin"/deps/halftone-*; do
    if [ -x "$file" ]; then set -- "$@" -object "$file"; fi
done
root="$(pwd -P)/src"
"$tools/llvm-cov" export -format=lcov -instr-profile="$work/profile" "$bin/halftone" "$@" "$root" > "$work/coverage.lcov"

# Production modules keep their test module at the end. Count each line once
# across the executable and the unit-test binary, including hits in CLI children.
awk -v root="$root" '
    FILENAME ~ /\.rs$/ {
        if (FILENAME == root "/motion_tests.rs") next
        if (FNR == 1) stop[FILENAME] = 1e9
        if ($0 == "#[cfg(test)]" && FNR < stop[FILENAME]) stop[FILENAME] = FNR
        next
    }
    /^SF:/ { file = substr($0,4) }
    /^DA:/ && file in stop {
        split(substr($0,4), a, ",")
        if (a[1]+0 >= stop[file]) next
        key = file SUBSEP a[1]
        if (!(key in lines)) { total[file]++; all++; lines[key] = 0 }
        if (!lines[key] && a[2]+0 > 0) { hit[file]++; covered++; lines[key] = 1 }
    }
    END {
        if (all == 0) exit 1
        print "| File | Lines hit | Coverage |"
        print "|---|---:|---:|"
        for (f in total)
            printf "| %s | %d/%d | %.2f%% |\n", substr(f,length(root)+2), hit[f], total[f], 100*hit[f]/total[f]
        printf "| **Total** | **%d/%d** | **%.2f%%** |\n", covered, all, 100*covered/all
        # Preserve the exact baseline of 3,661 / 3,845 lines, displayed as 95.21%.
        if (covered * 3845 < all * 3661) exit 1
    }
' "$root"/*.rs "$work/coverage.lcov"

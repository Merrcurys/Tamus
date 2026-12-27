#!/usr/bin/env bash
# Resolve the required symbol versions from the shipped executable. The
# builder's own glibc and the package's declared floor can differ.
set -euo pipefail
export LC_ALL=C
if [[ $# != 1 || ! -f $1 ]]; then
    echo "Usage: bash packaging/linux-glibc.sh ELF" >&2
    exit 2
fi
readelf --wide --version-info -- "$1" | awk '
    $2 == "Name:" && $3 ~ /^GLIBC_/ {
        if ($3 == "GLIBC_ABI_DT_RELR") {
            print "2.36"
        } else if ($3 ~ /^GLIBC_[0-9]+([.][0-9]+)+$/) {
            print substr($3, 7)
        } else {
            print "Unsupported glibc requirement: " $3 > "/dev/stderr"
            exit 1
        }
        seen = 1
    }
    END {
        if (!seen) {
            print "No glibc symbol versions in the binary" > "/dev/stderr"
            exit 1
        }
    }
' | sort -Vu | tail -n 1

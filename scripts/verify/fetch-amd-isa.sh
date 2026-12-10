#!/bin/sh
# AMD's machine-readable GPU ISA specification (GPUOpen, MIT): the archive and its RDNA 2
# file, checked against the hashes `apps/viper-lab/data/amd-isa-rdna2.json` was derived from.
# Data only: nothing fetched is run. Then:
#   cargo run -p viper-lab -- verify import <folder>/amdgpu_isa_rdna2.xml \
#       --out apps/viper-lab/data/amd-isa-rdna2.json
set -eu

URL=https://gpuopen.com/download/AMD_GPU_MR_ISA_XML_2026_08_06.zip
ARCHIVE_SHA256=82404f1126761b7877595b622afa7e1f311f2f41e89a3abe9aaf8ad045c082e2
FILE=amdgpu_isa_rdna2.xml
FILE_SHA256=d671ecbc36543674ab59e9b2feffd56718fd2137e7ad913c314f2e2508b9f4f7

dir=${1:?usage: fetch-amd-isa.sh <folder>}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

check() {
    got=$(sha256 "$1")
    [ "$got" = "$2" ] || { echo "$1: SHA-256 $got, expected $2" >&2; exit 1; }
}

mkdir -p "$dir"
curl -fsSL -o "$dir/mrisa.zip" "$URL"
check "$dir/mrisa.zip" "$ARCHIVE_SHA256"
unzip -o -q "$dir/mrisa.zip" "$FILE" -d "$dir"
check "$dir/$FILE" "$FILE_SHA256"
echo "$dir/$FILE"

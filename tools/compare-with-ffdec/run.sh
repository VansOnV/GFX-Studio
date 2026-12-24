#!/bin/sh
# usage: sh run.sh <jpexs-decompiler dir> <file.gfx>
set -e
FF=$1; GFX=$2; HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$HERE/../..
W=${TMPDIR:-/tmp}/ffcmp; rm -rf "$W"; mkdir -p "$W/lib"
LIB=$FF/libsrc/ffdec_lib
CP="$W/build:$(ls "$LIB"/lib/*.jar "$FF"/lib/*.jar | tr '\n' ':')"
mkdir -p "$W/build"
find "$LIB/src" -name '*.java' > "$W/src.txt"
javac -nowarn -encoding UTF-8 -proc:none -cp "$CP" -d "$W/build" @"$W/src.txt" 2>&1 | grep -v '^Note' || true
(cd "$LIB/src" && find . -type f ! -name '*.java' -exec cp --parents {} "$W/build/" \;)
javac -nowarn -cp "$CP" -d "$W" "$HERE/Dump.java" "$HERE/Asm.java"
(cd "$ROOT" && cargo build --release --example dumpcode --example asmcheck --example asmhex)
java -cp "$W:$CP" Dump "$GFX" "$W/ff"
java -cp "$W:$CP" Dump "$GFX" "$W/ff" as
"$ROOT/target/release/examples/dumpcode" "$GFX" "$W/ours"
echo "== P-code"; python3 "$HERE/cmp.py" "$W/ours" "$W/ff" 3
echo "== ActionScript"; python3 "$HERE/cmpas.py" "$W/ours" "$W/ff" 3
echo "== our assembler on FFDec text"; "$ROOT/target/release/examples/asmcheck" "$GFX" "$W/ff"
echo "== sample.txt, FFDec vs ours"
java -cp "$W:$CP" Asm "$HERE/sample.txt" > "$W/ff.hex"
"$ROOT/target/release/examples/asmhex" "$HERE/sample.txt" > "$W/our.hex"
python3 -c "a=open('$W/our.hex').read().strip()+'00';b=open('$W/ff.hex').read().strip();print('IDENTICAL' if a==b else 'DIFFERENT')"

# Compare GFX Studio with real FFDec

Builds FFDec's library from its source and checks our P-code and decompiler against it. Needs Java (javac), Python 3 and Rust. FFDec is GPL-3.0 and is not included; clone https://github.com/jindrapetrik/jpexs-decompiler first.

```sh
sh run.sh /path/to/jpexs-decompiler /path/to/file.gfx
```

It prints:
1. P-code from FFDec against ours (indentation, the line break after labels and the final `End` are ignored). FFDec removes unreachable `Jump`s after `Return`; we keep the original bytes, so a few scripts can differ by that.
2. Decompiled ActionScript from FFDec against ours (whitespace ignored).
3. FFDec's P-code text assembled by our assembler, compared with the original bytes.
4. `sample.txt` (Try/Catch/Finally, DefineFunction2, GetURL2, GotoFrame2, floats...) assembled by FFDec's own assembler and by ours; the bytes must match.

Results on the two sample files for 0.3.0: P-code 66/68 identical (the other 2 are the dead `Jump`), ActionScript 68/68 (whitespace aside), assembling FFDec's text 66/68 byte-exact (same 2), sample.txt identical.

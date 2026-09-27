# Classic layout compatibility data

Systemless uses bundled URW and Coppet outlines for fallback font pixels. This directory
contains separately licensed logical metrics used where a classic-compatible
layout is required. It does not contain Apple font software or glyph artwork.

## Chicago 12 advances

`chicago12-advances.bin` records 95 one-byte logical advances in Mac Roman
ASCII order, from `0x20` through `0x7E`. On Mac OS 9.0 in SheepShaver, @rlanday's 68K probe used
`GetFNum("Chicago")` to select family 16383, set plain 12-point text, and
called `CharWidth` for each character. The table contains the ASCII rows of
the measured CharWidth column. Its SHA-256 is
`f6d4c00199ea5d1751dbd60a44e26d823250074e17b1fef145d172e8496d3bee`. [Probe measurements](https://github.com/rlanday/systemless/blob/8724e283c88c09008648bd6362225265522bce5b/quickdraw/chicago12-widths-mac-os-9.csv)

## Geneva 9 advances

`geneva9-advances.bin` contains 95 one-byte logical advances in Mac Roman ASCII
order, from `0x20` through `0x7E`. Its SHA-256 is
`44262c59655597d527318a7ba9b62350defba4f556cb97172d0fea05a6f0fd35`.

The values come exclusively from the `advance` fields in Systemless's
historical OFL-licensed Kurrajong 9 source:

- public commit: `0540ef827d800fbdb00eafc67922cef3245b81e5`
- path: `src/quickdraw/fonts/pixel_font/geneva9.rs`
- Git blob: `afc3cc9ec393dd1c6341c6375aedb95d3d106cd0`
- source SHA-256:
  `2578381b3fcf9f3bde359d1b258bcf0b95fcff8ea3181863d0c395c7563bfada`
- copyright: Copyright (c) 2026 Ben Letchford
- licence: SIL Open Font License 1.1
- Reserved Font Name: Systemless

PR #1524 later removed the old bitmap catalogue. The compatibility component
retains only the 95 advance values from that licensed Systemless source. It
excludes the historical bitmap pixels, masks, bearings, origins, heights, and
all extended characters. [Coppet](../coppet/README.md) supplies the 9-point ASCII
artwork; URW retains extended Mac Roman glyphs and the existing font metrics.

To verify the public source and component:

```sh
git show 0540ef827d800fbdb00eafc67922cef3245b81e5:src/quickdraw/fonts/pixel_font/geneva9.rs > /tmp/geneva9.rs
python3 - /tmp/geneva9.rs /tmp/geneva9-advances.bin <<'PY'
import pathlib
import re
import sys

source = pathlib.Path(sys.argv[1]).read_text()
advances = [int(value) for value in re.findall(r"g!\(\s*(\d+)", source)]
assert len(advances) == 95
pathlib.Path(sys.argv[2]).write_bytes(bytes(advances))
PY
shasum -a 256 /tmp/geneva9.rs /tmp/geneva9-advances.bin
cmp /tmp/geneva9-advances.bin src/quickdraw/fonts/compatibility/geneva9-advances.bin
```

The source file should hash to `2578381b...` and the component to
`44262c59...`. Extracting the first numeric argument from each of its 95 `g!`
records, in source order, reproduces `geneva9-advances.bin` exactly.

See [OFL.txt](OFL.txt) for the component's copyright and licence notice.

## Chicago 12 bearings and frame

`chicago12-bearings.bin` contains 95 signed one-byte left bearings in Mac
Roman ASCII order from `0x20` through `0x7E`, for drawing Chicago 12 from
Chicago Kare. Its SHA-256 is
`5d0b6e35fea233863184d9e51722f2772103e7d22b6b2776855316d062c17007`. The face's
ascent 12, descent 3, leading 1 and maximum width 14 are constants in
[`mod.rs`](mod.rs).

They come exclusively from Systemless's historical OFL-licensed Jarrah 12
source, whose header records its advances, origins and side bearings as
conformed to the classic Chicago 12 strike. The advances it records are the
same 95 bytes as `chicago12-advances.bin`, measured on Mac OS 9 above. The
source:

- public commit: `0540ef827d800fbdb00eafc67922cef3245b81e5`
- path: `src/quickdraw/fonts/pixel_font/chicago12.rs`
- Git blob: `37ae148146affd46ddeb03c7838a81f524c72348`
- source SHA-256:
  `267441f4309c7b157e4e273e376d56190340930b984cd1a3f8fd37e1f3c340bc`
- copyright: Copyright (c) 2026 Ben Letchford
- licence: SIL Open Font License 1.1
- Reserved Font Name: Systemless

The advances are the first argument of each of the 95 `g!` records, the
bearings the first element of the origin pair that follows it, and the frame
the source's `CHICAGO_12_METRICS` constant. The component excludes the bitmap
pixels, vertical origins, heights and all extended characters; Chicago Kare
supplies the pixels.

To verify the public source and components:

```sh
git show 0540ef827d800fbdb00eafc67922cef3245b81e5:src/quickdraw/fonts/pixel_font/chicago12.rs > /tmp/chicago12.rs
python3 - /tmp/chicago12.rs <<'PY'
import pathlib
import re
import sys

source = pathlib.Path(sys.argv[1]).read_text()
records = re.findall(r"g!\(\s*(\d+)\s*,\s*\(\s*(-?\d+)\s*,", source)
assert len(records) == 95
pathlib.Path("/tmp/chicago12-advances.bin").write_bytes(bytes(int(a) for a, _ in records))
pathlib.Path("/tmp/chicago12-bearings.bin").write_bytes(bytes(int(b) & 0xFF for _, b in records))
PY
shasum -a 256 /tmp/chicago12.rs
cmp /tmp/chicago12-advances.bin src/quickdraw/fonts/compatibility/chicago12-advances.bin
cmp /tmp/chicago12-bearings.bin src/quickdraw/fonts/compatibility/chicago12-bearings.bin
```

## Charcoal 12 advances, bearings and frame

`charcoal12-advances.bin` contains 95 one-byte logical advances and
`charcoal12-bearings.bin` 95 signed one-byte left bearings, each in Mac Roman
ASCII order from `0x20` through `0x7E`, for the
[Charcoal 12 FontStruction](../fontstruct/charcoal-12/README.md), whose glyphs
they place. Their SHA-256 hashes are
`ea63577dfd0c4a87f5440db80708d1bf4eef205c8088386ed115a671a9d59ed9` and
`23d4e40eafc0652fe06e6f3fd0619e26187f8778877be31d736cf66c8f22c910`. The face's
ascent 12, descent 3, leading 1 and maximum width 12 are constants in
[`mod.rs`](mod.rs).

They were measured by this project off the screen of Mac OS 8.5 running in
Infinite Mac on 27 September 2026, the way the FontStruction's glyphs were
drawn, and contain no font software. SimpleText, Charcoal 12, with the
Appearance control panel's "Smooth all fonts on screen" off, showed a line of
eight `H` and then every printable ASCII character between two `H`, ten to a
line. Each glyph was found on the screen by its exact shape from the
FontStruction, which matched all 95. An `H`'s advance is the step between the
first line's `H`; a character's advance is the step between the `H` either
side of it less that; its bearing is where its ink starts after the `H` before
it, less that `H`'s advance, plus the `H`'s bearing. The pen stands one column
right of TextEdit's caret: in the same session Chicago 12's `H` stands two
columns right of the caret, where the Chicago 12 table above puts it one right
of the pen. The line is the caret's height, 16 pixels, with the baseline 12
below its top. Redrawing the eleven typed lines from these tables and the
FontStruction reproduces every one of the screen's 6,810 black pixels; the
FontStruction's own spacing misses 6,798 of them.

## Monaco maximum advance

The bundled Monaco substitute retains its own outline pixels and per-glyph
advances. Its `widMax` compatibility metric is derived at each requested size
from the classic scalable Monaco family's normalized maximum advance of
1552/2048 em. This is metadata only; no original font software or glyph artwork
is included. `GetFontInfo` and `FontMetrics` now report the measured
[classic line metrics](#classic-line-metrics) instead; the face keeps this
value for Systemless's own layout.

## Classic line metrics

`GetFontInfo`, `FontMetrics` and `StdTxMeas` report Mac OS 9.0's line metrics
(ascent, descent, widMax and leading) for Chicago, New York, Geneva, Monaco,
Palatino, Times, Helvetica, Courier and Symbol while their glyphs come from the
bundled substitutes. The values were measured by a small 68K program on Mac
OS 9.0 running in SheepShaver, which called `TextFont`, `TextFace`, `TextSize`,
`RealFont` and `GetFontInfo` for each family at every size from 6 to 48 points, plain and
bold, with bitmaps preferred (the default). `../classic_metrics.rs` encodes them
as one rule per field and family plus the few sizes that break the rules; the
rules and exceptions reproduce all 774 measured records. Bold changes only
widMax. Sizes outside 6 to 48 points follow the rules.

This is metadata only: the values come from calling `GetFontInfo` on a running
system, and nothing is taken from Apple's font files. Whenever a guest font or a
`SYSTEMLESS_ORIGINAL_FONTS_DIR` strike is what gets drawn, its own metrics are
reported instead.

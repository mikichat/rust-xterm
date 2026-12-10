# Bundled fonts

`D2Coding-Ver1.3.2-20180524-all.ttc` — D2Coding Ver 1.3.2 (2018-05-24) by NAVER Corporation,
the "all" collection with the regular, bold, ligature regular and ligature bold faces.

Copied unchanged from `D2CodingAll/D2Coding-Ver1.3.2-20180524-all.ttc` in the D2Coding
release (SHA-256 `3722c0295b77510e969003241e12cdbffe27e30e80f3c73137439d18e23b9bdb`,
8,454,044 bytes). It is embedded into the executable by `setup_fonts` in `src/app.rs`
(face 0 = D2Coding regular) and is the **default terminal font**.

It is a true monospace font, which is why it suits a terminal: Latin letters, digits,
box-drawing characters and symbols are one cell wide (500/1000 em), and every one of the
11,172 Hangul syllables is exactly two cells wide (1000/1000 em). The grid therefore stays
aligned with Korean text in it.

License: SIL Open Font License 1.1 (https://openfontlicense.org). The font may be bundled
and redistributed with software; it must not be sold on its own, and the reserved font
name "D2Coding" may not be used for modified versions. Source:
https://github.com/naver/d2codingfont

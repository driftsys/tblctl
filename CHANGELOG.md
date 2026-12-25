# Changelog

## [0.3.2] (2026-12-25)

### Documentation

- **repo:** format with prim 0.11 ([#36]) ([eae8ec5])

[0.3.2]: https://github.com/driftsys/tblctl/compare/v0.3.1...v0.3.2
[eae8ec5]: https://github.com/driftsys/tblctl/commit/eae8ec5
[#36]: https://github.com/driftsys/tblctl/issues/36

## [0.3.1] (2026-12-24)

### Bug Fixes

- **classify:** detect colour on a part of a text ([#34]) ([bab8e53]), refs
  [#13]
- **classify:** stop three silent losses of colour ([#33]) ([787fe34]), refs
  [#13]
- **classify:** find pictures in the older XLS picture record ([#31])
  ([2645aa8]), closes [#30]
- **import:** escape a backslash in a link stub ([#32]) ([7f760c9]), closes
  [#27]

### Performance

- **classify:** compare cell colours without copying them ([#35]) ([0a01b31]),
  refs [#13]

[0.3.1]: https://github.com/driftsys/tblctl/compare/v0.3.0...v0.3.1
[bab8e53]: https://github.com/driftsys/tblctl/commit/bab8e53
[#34]: https://github.com/driftsys/tblctl/issues/34
[#13]: https://github.com/driftsys/tblctl/issues/13
[787fe34]: https://github.com/driftsys/tblctl/commit/787fe34
[#33]: https://github.com/driftsys/tblctl/issues/33
[2645aa8]: https://github.com/driftsys/tblctl/commit/2645aa8
[#31]: https://github.com/driftsys/tblctl/issues/31
[#30]: https://github.com/driftsys/tblctl/issues/30
[7f760c9]: https://github.com/driftsys/tblctl/commit/7f760c9
[#32]: https://github.com/driftsys/tblctl/issues/32
[#27]: https://github.com/driftsys/tblctl/issues/27
[0a01b31]: https://github.com/driftsys/tblctl/commit/0a01b31
[#35]: https://github.com/driftsys/tblctl/issues/35

## [0.3.0] (2026-12-23)

### Bug Fixes

- **import:** write times and durations in a readable form ([#28]) ([82cc887]),
  closes [#22]
- **import:** keep an existing page unless --force is given ([#26]) ([a3284aa]),
  closes [#24]

### Features

- **docs:** add an agent skill for tblctl ([#25]) ([b4683ad])

[0.3.0]: https://github.com/driftsys/tblctl/compare/v0.2.3...v0.3.0
[82cc887]: https://github.com/driftsys/tblctl/commit/82cc887
[#28]: https://github.com/driftsys/tblctl/issues/28
[#22]: https://github.com/driftsys/tblctl/issues/22
[a3284aa]: https://github.com/driftsys/tblctl/commit/a3284aa
[#26]: https://github.com/driftsys/tblctl/issues/26
[#24]: https://github.com/driftsys/tblctl/issues/24
[b4683ad]: https://github.com/driftsys/tblctl/commit/b4683ad
[#25]: https://github.com/driftsys/tblctl/issues/25

## [0.2.3] (2026-12-22)

### Bug Fixes

- **classify:** ignore the link font colour of hyperlink cells ([#18])
  ([a7af010])

### Features

- **check:** pass a table that is a T0 revision history ([#20]) ([ae190ad])
- **check:** add the REVIEW state and make --strict work ([#19]) ([31b5e73])

[0.2.3]: https://github.com/driftsys/tblctl/compare/v0.2.2...v0.2.3
[a7af010]: https://github.com/driftsys/tblctl/commit/a7af010
[#18]: https://github.com/driftsys/tblctl/issues/18
[ae190ad]: https://github.com/driftsys/tblctl/commit/ae190ad
[#20]: https://github.com/driftsys/tblctl/issues/20
[31b5e73]: https://github.com/driftsys/tblctl/commit/31b5e73
[#19]: https://github.com/driftsys/tblctl/issues/19

## [0.2.2] (2026-12-06)

### Bug Fixes

- **classify:** detect images in ODS, mark XLS and XLSB images unknown ([#17])
  ([7d01118])

[0.2.2]: https://github.com/driftsys/tblctl/compare/v0.2.1...v0.2.2
[7d01118]: https://github.com/driftsys/tblctl/commit/7d01118
[#17]: https://github.com/driftsys/tblctl/issues/17

## [0.2.1] (2026-12-06)

### Documentation

- **repo:** remove repeated issue references from the 0.2.0 changelog ([#14])
  ([4314e7d])

### Bug Fixes

- **classify:** detect colour without cell references and in x14 formats ([#15])
  ([7d47838])

[0.2.1]: https://github.com/driftsys/tblctl/compare/v0.2.0...v0.2.1
[4314e7d]: https://github.com/driftsys/tblctl/commit/4314e7d
[#14]: https://github.com/driftsys/tblctl/issues/14
[7d47838]: https://github.com/driftsys/tblctl/commit/7d47838
[#15]: https://github.com/driftsys/tblctl/issues/15

## [0.2.0] (2026-11-27)

### Features

- **classify:** classify tables with meaningful cell colour as T3 ([#12])
  ([e51236a]), closes [#8]
- **import:** align Markdown table columns by default ([#7]) ([ed63659])
- **import:** add --as to force the output format ([#6]) ([cffc037])

[0.2.0]: https://github.com/driftsys/tblctl/compare/v0.1.0...v0.2.0
[e51236a]: https://github.com/driftsys/tblctl/commit/e51236a
[#12]: https://github.com/driftsys/tblctl/issues/12
[#8]: https://github.com/driftsys/tblctl/issues/8
[ed63659]: https://github.com/driftsys/tblctl/commit/ed63659
[#7]: https://github.com/driftsys/tblctl/issues/7
[cffc037]: https://github.com/driftsys/tblctl/commit/cffc037
[#6]: https://github.com/driftsys/tblctl/issues/6

## [0.1.0] (2026-11-13)

### Features

- **cli:** clig.dev human output and a JSON envelope for agents ([#5])
  ([55eed5e])
- **cli:** first version of classify, import, check and export ([#4])
  ([2b5e6b1])

[0.1.0]: https://github.com/driftsys/tblctl/compare/v0.0.1...v0.1.0
[55eed5e]: https://github.com/driftsys/tblctl/commit/55eed5e
[#5]: https://github.com/driftsys/tblctl/issues/5
[2b5e6b1]: https://github.com/driftsys/tblctl/commit/2b5e6b1
[#4]: https://github.com/driftsys/tblctl/issues/4

## 0.0.1 (2026-11-11)

### Features

- scaffold tblctl CLI with stub commands ([97543e5])

[97543e5]: https://github.com/driftsys/tblctl/commit/97543e5

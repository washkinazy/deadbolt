# Changelog

## [0.5.4](https://github.com/washkinazy/waytumbler/compare/v0.5.3...v0.5.4) (2027-01-02)


### Bug Fixes

* hide the password placeholder while focused ([#41](https://github.com/washkinazy/waytumbler/issues/41)) ([4d18c21](https://github.com/washkinazy/waytumbler/commit/4d18c21cf5f751cd14d7144703c36df3f33dde73))

## [0.5.3](https://github.com/washkinazy/waytumbler/compare/v0.5.2...v0.5.3) (2027-01-02)


### Bug Fixes

* include PAM modules in the RPM build and runtime ([#39](https://github.com/washkinazy/waytumbler/issues/39)) ([7c00eb1](https://github.com/washkinazy/waytumbler/commit/7c00eb1cacda550a54f0a847118e89bebb2f5da7))

## [0.5.2](https://github.com/washkinazy/waytumbler/compare/v0.5.1...v0.5.2) (2027-01-02)


### Bug Fixes

* keep the password caret aligned and address Waytumbler audit findings ([#36](https://github.com/washkinazy/waytumbler/issues/36)) ([ac41f0d](https://github.com/washkinazy/waytumbler/commit/ac41f0d20fc69c1762d5628a2f98bc1c153c60a7))

## [0.5.1](https://github.com/washkinazy/waytumbler/compare/v0.5.0...v0.5.1) (2027-01-01)


### Bug Fixes

* remove lock screen panel backgrounds ([#34](https://github.com/washkinazy/waytumbler/issues/34)) ([697dbbc](https://github.com/washkinazy/waytumbler/commit/697dbbc0edcf0388124d6f0817476f68fc0affeb))

## [0.5.0](https://github.com/washkinazy/waytumbler/compare/v0.4.0...v0.5.0) (2027-01-01)


### Features

* configure lock screen layout with KDL ([#32](https://github.com/washkinazy/waytumbler/issues/32)) ([384eb41](https://github.com/washkinazy/waytumbler/commit/384eb41a64517da37f133c4ee2c56ca2b98a7a8b))

## [0.4.0](https://github.com/washkinazy/waytumbler/compare/v0.3.0...v0.4.0) (2027-01-01)


### Features

* add configurable wallpaper dimming ([#30](https://github.com/washkinazy/waytumbler/issues/30)) ([120d1c3](https://github.com/washkinazy/waytumbler/commit/120d1c32d2ae7ade057c5ab0a231b504797ca0af))

## [0.3.0](https://github.com/washkinazy/waytumbler/compare/v0.2.0...v0.3.0) (2027-01-01)


### ⚠ BREAKING CHANGES

* The locker command and RPM are now named waytumbler, and user settings are read from the waytumbler configuration directory.

### Features

* rename Deadbolt to Waytumbler ([#28](https://github.com/washkinazy/waytumbler/issues/28)) ([134176a](https://github.com/washkinazy/waytumbler/commit/134176ab11b7dc74593f13205e8f70e4b203c548))

## [0.2.0](https://github.com/washkinazy/deadbolt/compare/v0.1.4...v0.2.0) (2027-01-01)


### ⚠ BREAKING CHANGES

* Deadbolt now follows the GTK 4 theme. Legacy font, theme, colors, and password styling settings are ignored.

### Bug Fixes

* use native GTK styling on the lock screen ([#26](https://github.com/washkinazy/deadbolt/issues/26)) ([7a18bfa](https://github.com/washkinazy/deadbolt/commit/7a18bfa67aaa74482475af9e7ab11d397c844813))

## [0.1.4](https://github.com/washkinazy/deadbolt/compare/v0.1.3...v0.1.4) (2027-01-01)


### Bug Fixes

* close inherited stderr in the lock worker ([#24](https://github.com/washkinazy/deadbolt/issues/24)) ([bb79823](https://github.com/washkinazy/deadbolt/commit/bb798233360a555da121258ab349b9267786ebbb))

## [0.1.3](https://github.com/washkinazy/deadbolt/compare/v0.1.2...v0.1.3) (2027-01-01)


### Features

* rename Visor to Deadbolt ([3a372fc](https://github.com/washkinazy/deadbolt/commit/3a372fcbfb5080d4211b65506ea82e80f7147142))

## [1.2.1](https://github.com/washkinazy/visor/compare/v1.2.0...v1.2.1) (2026-12-31)


### Bug Fixes

* fetch locked test dependencies before RPM checks ([#18](https://github.com/washkinazy/visor/issues/18)) ([461216d](https://github.com/washkinazy/visor/commit/461216dc4d2dff3d19b8958f6dbc88fa7cab7579))

## [1.2.0](https://github.com/washkinazy/visor/compare/v1.1.0...v1.2.0) (2026-12-31)


### Features

* publish Fedora packages through COPR ([#16](https://github.com/washkinazy/visor/issues/16)) ([b15f4d0](https://github.com/washkinazy/visor/commit/b15f4d02e826b3532a86dfa17a8167b156088a6d))

## [1.1.0](https://github.com/washkinazy/visor/compare/v1.0.1...v1.1.0) (2026-12-31)


### Features

* move the lock screen to GTK 4 ([#14](https://github.com/washkinazy/visor/issues/14)) ([a6f923e](https://github.com/washkinazy/visor/commit/a6f923eca157662e662320284bf487a71c073217))

## [1.0.1](https://github.com/washkinazy/visor/compare/v1.0.0...v1.0.1) (2026-12-30)


### Bug Fixes

* **deps:** update Visor text dependencies and CI components ([#12](https://github.com/washkinazy/visor/issues/12)) ([dd9d2e6](https://github.com/washkinazy/visor/commit/dd9d2e64b89df390d94c47eff94bc5d70db71892))

## [1.0.0](https://github.com/washkinazy/visor/compare/v0.1.2...v1.0.0) (2026-12-30)


### Features

* add a configurable Nord lock screen ([#8](https://github.com/washkinazy/visor/issues/8)) ([3bc0082](https://github.com/washkinazy/visor/commit/3bc00822efe743069c148867f5dc50831130778e))


### Bug Fixes

* harden lock confirmation and password input ([98ee7c4](https://github.com/washkinazy/visor/commit/98ee7c4dfaabef4c93782a01629ecd5333217d84))

## [0.1.2](https://github.com/washkinazy/visor/compare/v0.1.1...v0.1.2) (2026-12-30)


### Bug Fixes

* **deps:** bump tiny-skia from 0.11.4 to 0.12.0 ([#3](https://github.com/washkinazy/visor/issues/3)) ([5af0ff6](https://github.com/washkinazy/visor/commit/5af0ff6f59f3fc32f7b5a50e79809f222cd2c74d))

## [0.1.1](https://github.com/washkinazy/visor/compare/v0.1.0...v0.1.1) (2026-12-30)


### Bug Fixes

* **deps:** bump the cargo-routine group with 2 updates ([#2](https://github.com/washkinazy/visor/issues/2)) ([aff02ba](https://github.com/washkinazy/visor/commit/aff02bab7e8d1804279d51edb2337a5c2940720e))

## [0.1.0]

Initial local prototype.

# Changelog

## [0.3.0](https://github.com/PedrobyJoao/vimutti-linux/compare/v0.2.0...v0.3.0) (2026-12-12)


### ⚠ BREAKING CHANGES

* remove mouse pointer opt
* remove fullscreen option
* remove startup option
* remove strict option
* remove postpone cmd

### Features

* disable AUR publishing cicd ([9879556](https://github.com/PedrobyJoao/vimutti-linux/commit/9879556bafb5d3a37750566dd80102f8e5970df5))
* enough timer -&gt; shutdown computer ([bf82acf](https://github.com/PedrobyJoao/vimutti-linux/commit/bf82acf8976efbb874123a04576864c686e6a04e))
* lock config changes until next day ([dd4dc6a](https://github.com/PedrobyJoao/vimutti-linux/commit/dd4dc6aeeb5bde214115b5e3ff4692841622acd9))
* persist on reboot ([c4871e2](https://github.com/PedrobyJoao/vimutti-linux/commit/c4871e2879e867e7fb428e0a1b644b93c3934d4f))
* remove fullscreen option ([ccc0f3e](https://github.com/PedrobyJoao/vimutti-linux/commit/ccc0f3e9315bb3f53c428353c68ea2a91a908915))
* remove mouse pointer opt ([4b90277](https://github.com/PedrobyJoao/vimutti-linux/commit/4b902776448ee4db053775ff9b30e804ab29cf35))
* remove postpone cmd ([7df1318](https://github.com/PedrobyJoao/vimutti-linux/commit/7df13186dda7ca57c9a23afd2ca370a18a4e3757))
* remove startup option ([5baf544](https://github.com/PedrobyJoao/vimutti-linux/commit/5baf544f18c5f3d5a6604500da9c341e19efc9ed))
* remove strict option ([a26da39](https://github.com/PedrobyJoao/vimutti-linux/commit/a26da39dcb67dcfbb0cf42b281ad588bd76d482f))
* remove temporary release stuffs ([846b920](https://github.com/PedrobyJoao/vimutti-linux/commit/846b9204194ac6de0c2cf32d99736043945acffb))
* status UI with cmd ([b0909b3](https://github.com/PedrobyJoao/vimutti-linux/commit/b0909b3d867415967397da8cfc3d77303590424e))
* v0.3 ([6d1321c](https://github.com/PedrobyJoao/vimutti-linux/commit/6d1321cd33ba2d2c2aaa25f8edd5a24bd3c2461d))
* weekly custom schedules ([549f8be](https://github.com/PedrobyJoao/vimutti-linux/commit/549f8be9b8228dd22cfb96f3474ae275f6793b10))


### Bug Fixes

* overlay rereads invalid configuration ([95a622c](https://github.com/PedrobyJoao/vimutti-linux/commit/95a622c42634302fc40b26e7a3e9d09ac5f19b9c))
* rebuild invalidates the daemon’s executable path ([922a6e7](https://github.com/PedrobyJoao/vimutti-linux/commit/922a6e7c4501821ea60dd053762ba5f25408525a))

## 0.2.0 (2026-11-09)


### Features

* agents, readme, roadmap mds ([b3c3577](https://github.com/PedrobyJoao/hyprbreathe/commit/b3c3577c310db75f33ca933692121783bc3e05c2))
* **CI:** run build+tests on release PR ([28eff33](https://github.com/PedrobyJoao/hyprbreathe/commit/28eff33ed55d3edd131ed7996e3be8865e21d92f))
* optimal screen time detection + idle comp ([b7a4691](https://github.com/PedrobyJoao/hyprbreathe/commit/b7a469160cf1778ebc9b7355dd82a02f9446a801))
* postponement only once ([01e7bf1](https://github.com/PedrobyJoao/hyprbreathe/commit/01e7bf1505c695b48a24e0abbbcbc30901f5d062))
* remove cmds: pause, reset, toggle, resume ([8fa422c](https://github.com/PedrobyJoao/hyprbreathe/commit/8fa422c365f6839887720f0f9007b6e86383acca))
* remove idle option ([45d87c2](https://github.com/PedrobyJoao/hyprbreathe/commit/45d87c26f6ed861bd6886442bbc8ff52b6834133))
* remove opacity option, opaque by default ([a60fab6](https://github.com/PedrobyJoao/hyprbreathe/commit/a60fab6105a24812445d18c144411d13e4ffc4a9))
* remove skip ([8a79a22](https://github.com/PedrobyJoao/hyprbreathe/commit/8a79a22e2cac0f7c0c8e1ae3463552593a20861a))
* remove some recovery options ([f008ff6](https://github.com/PedrobyJoao/hyprbreathe/commit/f008ff610e313de87dd904261e651763993ed378))


### Bug Fixes

* another typo ci yaml ([5297361](https://github.com/PedrobyJoao/hyprbreathe/commit/529736121ff091ed840012bfe29811dff619eac7))
* release version and older forked commits ([4329ca5](https://github.com/PedrobyJoao/hyprbreathe/commit/4329ca506fce1cdc3330b71cc6342273615a4c90))
* tests checking default with specific number of msgs ([b5c73de](https://github.com/PedrobyJoao/hyprbreathe/commit/b5c73de5ad9add4ca51b7f00394938415940abe3))
* typo yaml github workflow ([8ff47cc](https://github.com/PedrobyJoao/hyprbreathe/commit/8ff47cc5c4156272b6f0ebb713ac0eda5ee54d18))

## Changelog

hyprbreathe is an opinionated fork of breakd.
See [upstream history](docs/upstream-changelog.md).

## Unreleased

- Rename the application and runtime identities to hyprbreathe.
- Start independent versioning at 0.2.0.

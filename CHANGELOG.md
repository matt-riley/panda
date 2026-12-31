# Changelog

## [0.1.31](https://github.com/matt-riley/panda/compare/v0.1.30...v0.1.31) (2026-12-31)


### Bug Fixes

* **deps:** update weekly minor and pin updates ([#148](https://github.com/matt-riley/panda/issues/148)) ([5c8b19b](https://github.com/matt-riley/panda/commit/5c8b19b0c2068a373772b01ac9d9e73e204874ff))

## [0.1.30](https://github.com/matt-riley/panda/compare/v0.1.29...v0.1.30) (2026-12-28)


### Bug Fixes

* **cli:** clear live tool output on turn finish and adjust page size ([#123](https://github.com/matt-riley/panda/issues/123)) ([b972e33](https://github.com/matt-riley/panda/commit/b972e33c633068f0c23cd76cc2dbee9cf3c2b2dd))
* **cli:** expand tabs in tool previews, live output, and steering drafts ([#129](https://github.com/matt-riley/panda/issues/129)) ([20a0888](https://github.com/matt-riley/panda/commit/20a088829b39dd6e6b4b0f24787ea2867242a9f7))
* **cli:** run :retry through active turn loop ([#119](https://github.com/matt-riley/panda/issues/119)) ([9d2dc90](https://github.com/matt-riley/panda/commit/9d2dc90859c04a1185784adcb8b1b93667a96765))
* **cli:** sync footer effort when :model or :cycle changes reasoning ([#131](https://github.com/matt-riley/panda/issues/131)) ([93a1911](https://github.com/matt-riley/panda/commit/93a1911b7fd2462370721a8031688b789e59b09c))
* **codemode:** avoid batching classify calls and enforce per-call batch limits ([#127](https://github.com/matt-riley/panda/issues/127)) ([48a2d2b](https://github.com/matt-riley/panda/commit/48a2d2b633a7ac4455ba64b266b3497f70c433d7))
* **codemode:** preserve output item limit error and accommodate large MCP catalogs ([#132](https://github.com/matt-riley/panda/issues/132)) ([bfaaab3](https://github.com/matt-riley/panda/commit/bfaaab34a7d6cf26dcfab2dbdafaf1d46c4d0025))
* **coding:** validate SelectedTools against definitions and exclude tool_search from self-search ([#122](https://github.com/matt-riley/panda/issues/122)) ([ae561fa](https://github.com/matt-riley/panda/commit/ae561faa544aff07efe9710883099f20c753d192))
* **core:** cap default retry backoff at 60s ([#120](https://github.com/matt-riley/panda/issues/120)) ([0f77e4b](https://github.com/matt-riley/panda/commit/0f77e4b67a672c51295823f4d9dbcc0481041d3d))
* **core:** guard proactive compaction with !compacted ([#117](https://github.com/matt-riley/panda/issues/117)) ([3dcceeb](https://github.com/matt-riley/panda/commit/3dcceebf5c001d78805fe2240cbb31ea4dfecb8e))
* **core:** normalize model_window == Some(0) and clamp compaction thresholds ([#126](https://github.com/matt-riley/panda/issues/126)) ([6dfa0b6](https://github.com/matt-riley/panda/commit/6dfa0b6a28e480a1931a7ccb199557dc18ccfa93))
* **core:** replace stale non-user handoff rows cleanly on repair ([#130](https://github.com/matt-riley/panda/issues/130)) ([07cf14b](https://github.com/matt-riley/panda/commit/07cf14b5e6fb8b4ef51fd6b1f996a70df2039009))
* **local:** avoid UTF-8 split errors at 16 KiB skill header cap ([#134](https://github.com/matt-riley/panda/issues/134)) ([0f85903](https://github.com/matt-riley/panda/commit/0f85903121a3d9d8bf61f1e20e0d386796b3abbb))
* **local:** handle EINTR and WouldBlock in shell post-exit pipe drain ([#128](https://github.com/matt-riley/panda/issues/128)) ([eb04cb4](https://github.com/matt-riley/panda/commit/eb04cb407d4deede7ed9739e2722dede089e7b50))
* **local:** harden files::mutate and files::read against path/symlink/FIFO escapes ([#124](https://github.com/matt-riley/panda/issues/124)) ([9e3965c](https://github.com/matt-riley/panda/commit/9e3965cacf4960f27ebbbbd9454539e6a612a711))
* **local:** set SQLite busy_timeout in store open_database ([#114](https://github.com/matt-riley/panda/issues/114)) ([f44cbdc](https://github.com/matt-riley/panda/commit/f44cbdcdf1ceb2e49428e0236686222cf26b7d5d))
* **local:** update in-memory workspace in Disk::continue_here ([#115](https://github.com/matt-riley/panda/issues/115)) ([0641438](https://github.com/matt-riley/panda/commit/06414382590b5243fbd0f38370874e73425495a2))
* **mcp:** handle stdio framing errors and mid-write cancellation cleanly ([#116](https://github.com/matt-riley/panda/issues/116)) ([e1a6d74](https://github.com/matt-riley/panda/commit/e1a6d74e209dba0077d1c13846767b43a6478789))
* **mcp:** linear-time HTTP SSE line scanning and RFC 9110 Content-Type check ([#121](https://github.com/matt-riley/panda/issues/121)) ([5375c16](https://github.com/matt-riley/panda/commit/5375c16192e6bd44d283e386a51f4f7b6a1588e4))
* **memory:** archive checkpoints on save and reset missing path preferences ([#141](https://github.com/matt-riley/panda/issues/141)) ([3fdefdf](https://github.com/matt-riley/panda/commit/3fdefdf844e7dadeec14ca284e7bcf90d65815b7))
* **providers:** allow empty string text_delta and signature_delta in Anthropic stream ([#137](https://github.com/matt-riley/panda/issues/137)) ([b1f078a](https://github.com/matt-riley/panda/commit/b1f078adb458a98c8145b69f5999286eb10579d7))
* **providers:** avoid aborting in-flight OAuth refresh on cancel and set busy_timeout ([#125](https://github.com/matt-riley/panda/issues/125)) ([e998fb4](https://github.com/matt-riley/panda/commit/e998fb4170e19e746b6c9d0408c5f29194dfb3b3))
* **providers:** enforce WebSocket response size limit, map transient errors, and avoid cloning body ([#140](https://github.com/matt-riley/panda/issues/140)) ([ad7cc54](https://github.com/matt-riley/panda/commit/ad7cc541e6b9816edeaf5e32172059fce149c817))
* **providers:** look ahead past skipped messages before flushing chat tool images ([#118](https://github.com/matt-riley/panda/issues/118)) ([8c71be8](https://github.com/matt-riley/panda/commit/8c71be83bbe8f6141dedf1753a1fcb6664d3b4e5))
* **providers:** reuse pooled runtime/client in Jev and avoid redundant allocations ([#133](https://github.com/matt-riley/panda/issues/133)) ([32303b2](https://github.com/matt-riley/panda/commit/32303b2a8cfae9c078193ce3d7e4a7f0477a5ad2))
* **providers:** strip optional models/ prefix before checking gemini-3 in native history ([#143](https://github.com/matt-riley/panda/issues/143)) ([e9eadaa](https://github.com/matt-riley/panda/commit/e9eadaa322ff0c0e882a393e24f7fbe280e3f865))


### Performance Improvements

* **cli:** cache markdown reply rows incrementally and preserve wrapped cache ([#142](https://github.com/matt-riley/panda/issues/142)) ([3880549](https://github.com/matt-riley/panda/commit/3880549d37f19b72db905ebc7b900c1cf722145a))
* **codemode:** decode selected base64 images once ([#136](https://github.com/matt-riley/panda/issues/136)) ([33bd1f0](https://github.com/matt-riley/panda/commit/33bd1f05349c919a92f6b9b94aae1c30676b5687))
* **core:** make handoff fit() linear using additive token tenths ([#135](https://github.com/matt-riley/panda/issues/135)) ([815ac1e](https://github.com/matt-riley/panda/commit/815ac1e7b2dd6c24bdbadb43ae0185344acbe438))
* **core:** use zero-alloc json_len in compact_through and resolved tail in estimate_tokens ([#139](https://github.com/matt-riley/panda/issues/139)) ([ffaf2bb](https://github.com/matt-riley/panda/commit/ffaf2bbe416aaf5db88c2e584d016636b6cb1ced))
* **local:** avoid deep-cloning Session in commit_with_transcript and seed_fork ([#146](https://github.com/matt-riley/panda/issues/146)) ([faebf4f](https://github.com/matt-riley/panda/commit/faebf4f1e61f807ead89e68b5bfde239a3a575d2))
* **local:** eliminate recursive ANCESTORS CTE queries during import_pi ([#138](https://github.com/matt-riley/panda/issues/138)) ([2d5cce4](https://github.com/matt-riley/panda/commit/2d5cce4f0c030c185ce3c5cdb02098c53967e0f9))
* **local:** make tree::archive responder/preference/usage upserts incremental ([#144](https://github.com/matt-riley/panda/issues/144)) ([b818a23](https://github.com/matt-riley/panda/commit/b818a230af563d5654b3d788cc7e16d0f3d0317c))
* **providers:** reuse Stream::partial buffer and pooled runtime/client in inference ([#145](https://github.com/matt-riley/panda/issues/145)) ([36431c2](https://github.com/matt-riley/panda/commit/36431c2356e8ec95cd9c85b3b5a777b0d53fb3c1))

## [0.1.29](https://github.com/matt-riley/panda/compare/v0.1.28...v0.1.29) (2026-12-24)


### Bug Fixes

* **deps:** update rust crate walkdir to v3 ([#150](https://github.com/matt-riley/panda/issues/150)) ([229a5aa](https://github.com/matt-riley/panda/commit/229a5aa7682318146181d66d04381dbb48f1d9b1))

## [0.1.28](https://github.com/matt-riley/panda/compare/v0.1.27...v0.1.28) (2026-12-07)


### Bug Fixes

* **codemode:** support rquickjs 0.15 ([#110](https://github.com/matt-riley/panda/issues/110)) ([33b198a](https://github.com/matt-riley/panda/commit/33b198af3cb260901ba7c73aae7df86deda7ac52))

## [0.1.27](https://github.com/matt-riley/panda/compare/v0.1.26...v0.1.27) (2026-12-05)


### Bug Fixes

* **cli:** keep refusing symlinked listings in the Codemode model list ([3b59b63](https://github.com/matt-riley/panda/commit/3b59b6336c7d37de586e414010ab12065a9872b7))
* **cli:** recover legacy side files independently ([f7cca4b](https://github.com/matt-riley/panda/commit/f7cca4b3bc24d66a959145ab64c5597aff8357cc))
* **core:** keep the panda-v1 result event's string data ([a7d678f](https://github.com/matt-riley/panda/commit/a7d678f0444af8dfa865eccea89dbc8bb2259b69))


### Performance Improvements

* **cli:** fold resume-picker text once per listing ([95b382e](https://github.com/matt-riley/panda/commit/95b382e0cadadc6c51295e2829544bbd7f326ec4))
* **cli:** re-wrap only the changed transcript tail while streaming ([37b287a](https://github.com/matt-riley/panda/commit/37b287ac05eaf29206c0740766365056e1ab8529))
* **core:** size the context once per compaction check ([79c79aa](https://github.com/matt-riley/panda/commit/79c79aa29a020028c22a92924574c0414ed5a462))
* **providers:** reuse one runtime and HTTP clients across requests ([d0f65e4](https://github.com/matt-riley/panda/commit/d0f65e47c162c3fe1de5381e8db51212e0616794))

## [0.1.26](https://github.com/matt-riley/panda/compare/v0.1.25...v0.1.26) (2026-11-24)


### Features

* support offline session transfer on Linux ([#99](https://github.com/matt-riley/panda/issues/99)) ([cb5911c](https://github.com/matt-riley/panda/commit/cb5911c79505f81048285327f44d254f1d9fb415))

## [0.1.25](https://github.com/matt-riley/panda/compare/v0.1.24...v0.1.25) (2026-11-24)


### Features

* configure provider retries, deadlines and streaming transport ([#97](https://github.com/matt-riley/panda/issues/97)) ([adcf6be](https://github.com/matt-riley/panda/commit/adcf6bec215a98e20ad6af403fb39d5d37f6f905))
* enable writable Codemode by default ([#93](https://github.com/matt-riley/panda/issues/93)) ([f833f64](https://github.com/matt-riley/panda/commit/f833f6486ae6724c40de6b0fb70752553c949628))
* expose metered classification and image generation to Codemode ([#98](https://github.com/matt-riley/panda/issues/98)) ([5f9c458](https://github.com/matt-riley/panda/commit/5f9c458b9f503d019d6c66ff0cb5c16141f95698))
* extend deployment-specific model provider coverage ([#96](https://github.com/matt-riley/panda/issues/96)) ([50843d1](https://github.com/matt-riley/panda/commit/50843d12d23389d0cf4abbe25fa09afb8ae49593))
* manage MCP authentication, reconnect and tool exposure ([#95](https://github.com/matt-riley/panda/issues/95)) ([90e582f](https://github.com/matt-riley/panda/commit/90e582f071cf9464598f8c5137557794a8ff2094))

## [0.1.24](https://github.com/matt-riley/panda/compare/v0.1.23...v0.1.24) (2026-11-24)


### Features

* support terminal scrollback and inline PNG previews ([#92](https://github.com/matt-riley/panda/issues/92)) ([5c166b7](https://github.com/matt-riley/panda/commit/5c166b7f97ec8ef6f7f9514e64fc26af28b4f4c9))


### Bug Fixes

* **deps:** update weekly minor and pin updates ([#87](https://github.com/matt-riley/panda/issues/87)) ([d9da359](https://github.com/matt-riley/panda/commit/d9da3592b6265ce1a4b451aa05d309f940a10c06))

## [0.1.23](https://github.com/matt-riley/panda/compare/v0.1.22...v0.1.23) (2026-11-23)


### Bug Fixes

* isolate project MCP servers and protect nested skills ([#84](https://github.com/matt-riley/panda/issues/84)) ([b89b75b](https://github.com/matt-riley/panda/commit/b89b75be3514d75104a616f0ba82580b500e908c))

## [0.1.22](https://github.com/matt-riley/panda/compare/v0.1.21...v0.1.22) (2026-11-20)


### Features

* add native model protocols and virtual routing ([212cdae](https://github.com/matt-riley/panda/commit/212cdae5b1218e24c129e0d77d46fe03bb55d6ef))
* add native model protocols and virtual routing ([f0cb03c](https://github.com/matt-riley/panda/commit/f0cb03c2cf34634129bcc7da953f3bd0fc70d395))
* add offline diagnostics and document Pi product scope ([#71](https://github.com/matt-riley/panda/issues/71)) ([716ead6](https://github.com/matt-riley/panda/commit/716ead66cc8d843c610daf5d1d2eaa1499b45b8d))
* add source-backed native compaction and scheduling ([33a7050](https://github.com/matt-riley/panda/commit/33a7050289603a0a59b4d42d6defc1a136dde9c1))
* add source-backed native compaction and scheduling ([5386fac](https://github.com/matt-riley/panda/commit/5386facad132270cee7fdd00e008af012925b9df))
* add workspace-aware resume, terminal preferences and checkpoint recovery ([c543b83](https://github.com/matt-riley/panda/commit/c543b83e3c45e692a6c048d11c3b798d1dfbc675))
* add workspace-aware resume, terminal preferences and checkpoint recovery ([530350a](https://github.com/matt-riley/panda/commit/530350a6e8f9acb3209615a487edec4e83b12ecc))
* bound Codemode runs and scope workspace discovery ([#69](https://github.com/matt-riley/panda/issues/69)) ([ac962d9](https://github.com/matt-riley/panda/commit/ac962d9fc9131e5ca1c3ccb021390f6a99b9f05f))
* capture console output in Codemode ([#67](https://github.com/matt-riley/panda/issues/67)) ([18fb82e](https://github.com/matt-riley/panda/commit/18fb82e25df15bfd8e150883aea22a580cd1af85))
* enforce tool visibility and schedule concurrent calls ([61f0564](https://github.com/matt-riley/panda/commit/61f0564ef7c70c1a01b0edfc6f70cb1d4bee3872))
* enforce tool visibility and schedule concurrent calls ([4c9d9dd](https://github.com/matt-riley/panda/commit/4c9d9dd49628c9a39d2d8bcbd323ab1c6147510a))
* expose the shared session SDK and Pi RPC adapter ([ff5b0e8](https://github.com/matt-riley/panda/commit/ff5b0e8773e1fa9221c539d00d42c4d0a6c2ee07))
* expose the shared session SDK and Pi RPC adapter ([e672a87](https://github.com/matt-riley/panda/commit/e672a872fce01a1c46a9cc2879d03f1e5f93273d))
* make verified compaction the default and qualify handoffs ([93b9da9](https://github.com/matt-riley/panda/commit/93b9da95e104840aef88777076a90adcc663cee4))
* make verified compaction the default and qualify handoffs ([fc804ad](https://github.com/matt-riley/panda/commit/fc804ad0b392742e55b6de15cebad482cdbd925a))
* manage saved sessions and filter the session tree ([#72](https://github.com/matt-riley/panda/issues/72)) ([a592818](https://github.com/matt-riley/panda/commit/a592818655da75713903a5b1e72c24e35a891a0f))
* preserve ordered Codemode images and structured edit patches ([#73](https://github.com/matt-riley/panda/issues/73)) ([6a13310](https://github.com/matt-riley/panda/commit/6a133109fc03783d1a009d5c0c09ba74c9dd292f))
* resolve layered settings, instructions, templates and skills ([#70](https://github.com/matt-riley/panda/issues/70)) ([e1e1fe6](https://github.com/matt-riley/panda/commit/e1e1fe6fefaf605ec162fa4d6a305a376aa4d811))
* restore branch models and account for provider usage ([23ab6fa](https://github.com/matt-riley/panda/commit/23ab6fa36db2e8eb7abf9fa6087e1dbadc7120c2))
* restore branch models and account for provider usage ([d1d1142](https://github.com/matt-riley/panda/commit/d1d11423e897bd16b01a30f7ec0dca8c0b511355))
* trust project resources and integrate packages and MCP ([fa0c26d](https://github.com/matt-riley/panda/commit/fa0c26db9b96241f233a42b2120520a83c275d36))
* trust project resources and integrate packages and MCP ([6d3b87b](https://github.com/matt-riley/panda/commit/6d3b87bf920521e725c75eb147d0e468675c6ff0))


### Bug Fixes

* protect project instructions and unify tool dispatch ([#76](https://github.com/matt-riley/panda/issues/76)) ([e53582e](https://github.com/matt-riley/panda/commit/e53582e3de74e93d0473233b6c52eb4910e4fd43))
* retain captionless image turns in compaction plans ([c5cc16f](https://github.com/matt-riley/panda/commit/c5cc16f6d3a0ec06aa50658228719e409e86f345))

## [0.1.21](https://github.com/matt-riley/panda/compare/v0.1.20...v0.1.21) (2026-11-20)


### Features

* preserve partial Codemode output on script failure ([#66](https://github.com/matt-riley/panda/issues/66)) ([906dd3d](https://github.com/matt-riley/panda/commit/906dd3d849281cb80b90113f3e6143e28d0c86bf))
* support top-level return and exit in Codemode ([#64](https://github.com/matt-riley/panda/issues/64)) ([8c0ca40](https://github.com/matt-riley/panda/commit/8c0ca40fd920f5138566e1ea14acaba684038b8c))

## [0.1.20](https://github.com/matt-riley/panda/compare/v0.1.19...v0.1.20) (2026-11-20)


### Features

* add allowlist-aware tool discovery to Codemode ([#62](https://github.com/matt-riley/panda/issues/62)) ([88e0f0a](https://github.com/matt-riley/panda/commit/88e0f0aac3dc2c8621cdd84a15245db1eafafd88))
* add Codemode-only tool exposure for print and JSON runs ([#63](https://github.com/matt-riley/panda/issues/63)) ([f892481](https://github.com/matt-riley/panda/commit/f892481d7d11ac33e268596585e7a482f1e8cbc3))
* export sessions as standalone HTML ([#59](https://github.com/matt-riley/panda/issues/59)) ([8974d44](https://github.com/matt-riley/panda/commit/8974d44bf73a90d8d938f2a57a06de81f2911efc))
* guide branch summaries from the session tree ([#54](https://github.com/matt-riley/panda/issues/54)) ([8f54d71](https://github.com/matt-riley/panda/commit/8f54d7106a7268b16add5fc8695e7fa5193c3b37))
* persist Codemode values on session branches ([#60](https://github.com/matt-riley/panda/issues/60)) ([0d7e7a4](https://github.com/matt-riley/panda/commit/0d7e7a4e6387a0dba5d1b52489bd5e92e379c257))
* preserve full Codemode output with bounded previews ([#61](https://github.com/matt-riley/panda/issues/61)) ([65d5df7](https://github.com/matt-riley/panda/commit/65d5df79f6a466f4f30c72e5340b17bba647a845))
* recover from early provider length stops ([#57](https://github.com/matt-riley/panda/issues/57)) ([b1e123a](https://github.com/matt-riley/panda/commit/b1e123a8b100737f63cf1c378a32a7b3ecd91092))
* retain recent exchanges during compaction ([#56](https://github.com/matt-riley/panda/issues/56)) ([1781132](https://github.com/matt-riley/panda/commit/17811329f03f45bbc25f271ef1fe11b3294cc837))
* track file activity across compactions ([#58](https://github.com/matt-riley/panda/issues/58)) ([fca444e](https://github.com/matt-riley/panda/commit/fca444e1630b9a8231f41d2fbd812d98783b9126))

## [0.1.19](https://github.com/matt-riley/panda/compare/v0.1.18...v0.1.19) (2026-11-19)


### Features

* accept instructions for manual compaction ([#53](https://github.com/matt-riley/panda/issues/53)) ([e028d78](https://github.com/matt-riley/panda/commit/e028d78e32e21164c268dd404c4034df74cd812e))
* edit and filter labels in the session tree ([#52](https://github.com/matt-riley/panda/issues/52)) ([294d958](https://github.com/matt-riley/panda/commit/294d958f1d17f5f7578eb9687dc126a5675c027b))
* fork a session from a user prompt in the tree picker ([#51](https://github.com/matt-riley/panda/issues/51)) ([ec4b84b](https://github.com/matt-riley/panda/commit/ec4b84b877f1dc56ecc7ea4d4927f6b9783fd323))
* import and export Pi v3 JSONL sessions ([#48](https://github.com/matt-riley/panda/issues/48)) ([388be1c](https://github.com/matt-riley/panda/commit/388be1cb9ae7cbeeba07d8cb996bb6828caff785))


### Bug Fixes

* continue the most recently modified workspace session ([#50](https://github.com/matt-riley/panda/issues/50)) ([b6ec819](https://github.com/matt-riley/panda/commit/b6ec81963524a0ad8f85f359e6589542bc61b508))

## [0.1.18](https://github.com/matt-riley/panda/compare/v0.1.17...v0.1.18) (2026-11-19)


### Features

* bound shell timeouts and preserve full command output ([#46](https://github.com/matt-riley/panda/issues/46)) ([dd961b9](https://github.com/matt-riley/panda/commit/dd961b92e586e1c680f21d9dca2e0eccd39891c3))

## [0.1.17](https://github.com/matt-riley/panda/compare/v0.1.16...v0.1.17) (2026-11-19)


### Features

* read workspace images in plan mode and Codemode ([#44](https://github.com/matt-riley/panda/issues/44)) ([b044fdb](https://github.com/matt-riley/panda/commit/b044fdbf0da212ebbbbfb17bfe07ae2b1b6aba20))

## [0.1.16](https://github.com/matt-riley/panda/compare/v0.1.15...v0.1.16) (2026-11-19)


### Features

* resume print and JSON runs by session ID ([#40](https://github.com/matt-riley/panda/issues/40)) ([97f1156](https://github.com/matt-riley/panda/commit/97f115621054c8083783bf531a8d97ee0b807361))
* select the session directory for print and JSON runs ([#41](https://github.com/matt-riley/panda/issues/41)) ([8604485](https://github.com/matt-riley/panda/commit/8604485dd40538e37354d437144bf7bcc26f6b5f))
* start interactive sessions with a positional prompt ([#42](https://github.com/matt-riley/panda/issues/42)) ([d08f177](https://github.com/matt-riley/panda/commit/d08f1771ce7a3b4f72f20d6f52c8f0e0b92b0c9b))
* support atomic single-file batch edits ([#43](https://github.com/matt-riley/panda/issues/43)) ([2109cde](https://github.com/matt-riley/panda/commit/2109cde66cc2cfe5a01847bdce39389947abb71c))
* support system prompt overrides for print and JSON runs ([#38](https://github.com/matt-riley/panda/issues/38)) ([ff66638](https://github.com/matt-riley/panda/commit/ff66638b3d7814a756408c045e25e320e2c1b09e))

## [0.1.15](https://github.com/matt-riley/panda/compare/v0.1.14...v0.1.15) (2026-11-19)


### Features

* support tool selection for print and JSON runs ([#36](https://github.com/matt-riley/panda/issues/36)) ([ded2efc](https://github.com/matt-riley/panda/commit/ded2efc93ed5b556ecda8b03334f484657049694))

## [0.1.14](https://github.com/matt-riley/panda/compare/v0.1.13...v0.1.14) (2026-11-19)


### Features

* add context and case-insensitive matching to search ([#33](https://github.com/matt-riley/panda/issues/33)) ([83299c6](https://github.com/matt-riley/panda/commit/83299c600991882169e2a1c8b361406f9b20dfdf))
* add paginated ls to plan mode and Codemode ([#34](https://github.com/matt-riley/panda/issues/34)) ([8b95253](https://github.com/matt-riley/panda/commit/8b9525388f87921d6bcb1c555255e837842ab725))
* honor .gitignore in search and repo_map ([#32](https://github.com/matt-riley/panda/issues/32)) ([3f22dbf](https://github.com/matt-riley/panda/commit/3f22dbfcfb79141c4b5205074ad0907be7154eb5))
* support regex and glob search in plan mode and Codemode ([#31](https://github.com/matt-riley/panda/issues/31)) ([c3eec36](https://github.com/matt-riley/panda/commit/c3eec36537e278dfc13fc6c3e883b915aad92535))
* support reproducible one-shot CLI runs ([#35](https://github.com/matt-riley/panda/issues/35)) ([c4fed94](https://github.com/matt-riley/panda/commit/c4fed944ea45b7fe2ca8dfb5e058af714398c485))


### Bug Fixes

* guide tool selection for named files and paginated searches ([#29](https://github.com/matt-riley/panda/issues/29)) ([c2b2877](https://github.com/matt-riley/panda/commit/c2b2877fbf47b517816a1b5b8cd14e56e523043b))

## [0.1.13](https://github.com/matt-riley/panda/compare/v0.1.12...v0.1.13) (2026-11-19)


### Features

* add opt-in read-only Codemode ([#27](https://github.com/matt-riley/panda/issues/27)) ([24ee26f](https://github.com/matt-riley/panda/commit/24ee26fa1f30d70fa1f6235706b6aadf368583fc))

## [0.1.12](https://github.com/matt-riley/panda/compare/v0.1.11...v0.1.12) (2026-11-18)


### Features

* **core:** recover transient requests and compact against the model window ([#25](https://github.com/matt-riley/panda/issues/25)) ([6ca88f8](https://github.com/matt-riley/panda/commit/6ca88f8f06821969ab013b7ad6fb82ed5c053f9c))

## [0.1.11](https://github.com/matt-riley/panda/compare/v0.1.10...v0.1.11) (2026-11-18)


### Features

* **cli:** copy the last reply on the active branch ([#23](https://github.com/matt-riley/panda/issues/23)) ([7b88ecf](https://github.com/matt-riley/panda/commit/7b88ecf50323682fc3e57f667da75c847f67feb5))

## [0.1.10](https://github.com/matt-riley/panda/compare/v0.1.9...v0.1.10) (2026-11-18)


### Features

* **cli:** summarize a branch when switching in the session tree ([#21](https://github.com/matt-riley/panda/issues/21)) ([fa566f1](https://github.com/matt-riley/panda/commit/fa566f12aa7717718a2f543d49e1680e35cf3d98))

## [0.1.9](https://github.com/matt-riley/panda/compare/v0.1.8...v0.1.9) (2026-11-18)


### Features

* **cli:** navigate and branch within a session tree ([#19](https://github.com/matt-riley/panda/issues/19)) ([6b42d1d](https://github.com/matt-riley/panda/commit/6b42d1d01136e0a50ecc51bf8b6ccbc5a44e82ac))

## [0.1.8](https://github.com/matt-riley/panda/compare/v0.1.7...v0.1.8) (2026-11-18)


### Features

* **cli:** search and preview sessions in the resume picker ([#17](https://github.com/matt-riley/panda/issues/17)) ([951b759](https://github.com/matt-riley/panda/commit/951b759939611495e1fb69e293d551a2b6b27db7))

## [0.1.7](https://github.com/matt-riley/panda/compare/v0.1.6...v0.1.7) (2026-11-18)


### Features

* **cli:** complete Normal-mode commands in both prompts ([#15](https://github.com/matt-riley/panda/issues/15)) ([f7426f3](https://github.com/matt-riley/panda/commit/f7426f317cc5aea1395a2cbc355554be1a1b6c82))

## [0.1.6](https://github.com/matt-riley/panda/compare/v0.1.5...v0.1.6) (2026-11-18)


### Features

* **cli:** edit steering prompts with Vim and run colon commands ([8e82927](https://github.com/matt-riley/panda/commit/8e829277512f07da9ff9aa37620f1046ed479d87))

## [0.1.5](https://github.com/matt-riley/panda/compare/v0.1.4...v0.1.5) (2026-11-18)


### Features

* **cli:** render streaming and resumed assistant replies as Markdown ([06acb03](https://github.com/matt-riley/panda/commit/06acb033fe4659b2a090ac020e85d2e425c3d090))
* render streaming Markdown with live and resume parity ([5618558](https://github.com/matt-riley/panda/commit/5618558ce00aca6e23182630f5394570a4c6db0b))

## [0.1.4](https://github.com/matt-riley/panda/compare/v0.1.3...v0.1.4) (2026-11-18)


### Features

* **cli:** render active turns and reasoning effort pickers with Ratatui ([c106e54](https://github.com/matt-riley/panda/commit/c106e5431579276bb191fb3348ba2f97b2c23359))
* **providers:** expose model reasoning efforts from the Codex catalogue ([a2cd3d6](https://github.com/matt-riley/panda/commit/a2cd3d631e0b539f1e48721eb541bb69234d38e9))
* render active turns and effort selection with Ratatui ([bf89d5f](https://github.com/matt-riley/panda/commit/bf89d5f8db885375e0416e0c6925e22c0a6bc10a))

## [0.1.3](https://github.com/matt-riley/panda/compare/v0.1.2...v0.1.3) (2026-11-18)


### Bug Fixes

* **cli:** make login and model selection searchable in the terminal ([ad4ab16](https://github.com/matt-riley/panda/commit/ad4ab16abea0483dddae8b91e6fe8ad90adf44ef))
* **cli:** preserve oversized graphemes when wrapping terminal output ([76e4291](https://github.com/matt-riley/panda/commit/76e42918b54852d5af91f94c62eb0f8c1109956e))
* **providers:** discover current Codex models and open browser sign-in ([04c9b2c](https://github.com/matt-riley/panda/commit/04c9b2c53a4bd29e733d58909ed39baaf2620ba3))
* restore Codex login and model selection in the terminal ([c602377](https://github.com/matt-riley/panda/commit/c6023770ebe325e45d563eb6d54d8b74a1f5759d))

## [0.1.2](https://github.com/matt-riley/panda/compare/v0.1.1...v0.1.2) (2026-11-18)


### Features

* add full-screen coding sessions and scripting interfaces ([5326d2e](https://github.com/matt-riley/panda/commit/5326d2eed103ea8aa30ff5eb9b8eee8474904684))
* **cli:** add the full-screen coding terminal and scripting modes ([4a7b144](https://github.com/matt-riley/panda/commit/4a7b14470f287055a4e13a52b104685a80424bd7))
* **coding:** stream workspace tools and read scoped instructions ([b706ed7](https://github.com/matt-riley/panda/commit/b706ed7e104828af9ffa13108662e04f7bb340bc))
* **core:** steer and compact sessions with multimodal provider support ([f33811f](https://github.com/matt-riley/panda/commit/f33811fc0dd45ec1121331317c2ea48cb27c0c2f))
* **local:** rank Markdown skills by name and description ([b8ee232](https://github.com/matt-riley/panda/commit/b8ee232372436edd10b598b3f7eae303dde4da92))
* **local:** support session forks and named history ([052e308](https://github.com/matt-riley/panda/commit/052e308a5b9d8bf2c3444b6664542efc9e96bca7))

## [0.1.1](https://github.com/matt-riley/panda/compare/v0.1.0...v0.1.1) (2026-11-18)


### Features

* **cli:** add a Vim prompt editor, session status and compact tool output ([7beed22](https://github.com/matt-riley/panda/commit/7beed224b327910b0309300358055a0f23b8d407))

## 0.1.0 (2026-11-18)


### Features

* ship the Panda coding harness for macOS ([08ff041](https://github.com/matt-riley/panda/commit/08ff04189e62a5f5d790311c03ca98d75d5ba654))

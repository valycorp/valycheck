# Changelog
All notable changes to this project will be documented in this file. See [conventional commits](https://www.conventionalcommits.org/) for commit guidelines.

- - -
## [v0.6.0](https://github.com/valycorp/valycheck/compare/a097eee7055e19ad67bbdcc214587386fe2499a4..v0.6.0) - 2026-12-17
#### Features
- (**web**) sign in with Google - ([a097eee](https://github.com/valycorp/valycheck/commit/a097eee7055e19ad67bbdcc214587386fe2499a4)) - [@rsvalerio](https://github.com/rsvalerio)
#### Bug Fixes
- (**web**) harden Google sign-in after review - ([0d4e90c](https://github.com/valycorp/valycheck/commit/0d4e90c6a7cd5e7a739e07ac27dcca2e3ccbc8ea)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.5.0](https://github.com/valycorp/valycheck/compare/2d0056bb66596898d4cd3d21c5596f723e1e295d..v0.5.0) - 2026-12-15
#### Features
- (**web**) give the signed-out pages their own frame - ([85b70d7](https://github.com/valycorp/valycheck/commit/85b70d7215c3c502d9c5bcce3002115e39c903e1)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- (**agents**) add a comment policy - ([2d0056b](https://github.com/valycorp/valycheck/commit/2d0056bb66596898d4cd3d21c5596f723e1e295d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**comments**) cut comments in checks, core and notify crates - ([65a68a1](https://github.com/valycorp/valycheck/commit/65a68a1acf080dd02a61624c7f76d1700198e92a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) cut comments to what the code cannot say - ([edd8794](https://github.com/valycorp/valycheck/commit/edd8794b286544ee381e8394537b3b35bb6c11fa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) cut comments to what the code cannot say - ([59bdc98](https://github.com/valycorp/valycheck/commit/59bdc9889045e5d969d593c2043c29745d39bdcf)) - [@rsvalerio](https://github.com/rsvalerio)
#### Build system
- trim comments in manifests, Dockerfile and tool configs - ([2f3d87b](https://github.com/valycorp/valycheck/commit/2f3d87b6f36fc8e724cbf8e4ac9bf7796e297838)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- trim comments in workflows and packaging config - ([4f9d040](https://github.com/valycorp/valycheck/commit/4f9d04086e2770298407f47a4d224e5977f67e47)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) record wave 61 cleanup notes - ([f617611](https://github.com/valycorp/valycheck/commit/f61761190414ecfb8bd4d28318853d3ca8fc2de6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 60 - ([a82fe23](https://github.com/valycorp/valycheck/commit/a82fe23cfe41b26c1d26a1266f27cd6fc375af54)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 61 - ([0bf49c2](https://github.com/valycorp/valycheck/commit/0bf49c2ce28518bfcaa875340ccf383a1c748c49)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 62 member - ([ebc5111](https://github.com/valycorp/valycheck/commit/ebc5111556f3a81533baaf0ba3ffeddf6a923fa3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 62 - ([76516a3](https://github.com/valycorp/valycheck/commit/76516a3e11586122a270cef1e3aa0ff3f75e01ce)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file and triage comment-cleanup tasks - ([e4baf2f](https://github.com/valycorp/valycheck/commit/e4baf2f8afe7985e1d1bbb855fb8d9aec1db9dd7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**comments**) cut comments in the binary and e2e tests to what the code cannot say - ([402474d](https://github.com/valycorp/valycheck/commit/402474d3082a8703433f935d5d42280fc3ea5971)) - [@rsvalerio](https://github.com/rsvalerio)
- move the tool pins up to the ops 0.104.1 templates - ([66cff30](https://github.com/valycorp/valycheck/commit/66cff30d751391f4f54596f81d50f55d4f783bd0)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.4.4](https://github.com/valycorp/valycheck/compare/5b94f781ce3b7288dd06595cd7545e1db3e38055..v0.4.4) - 2026-12-13
#### Bug Fixes
- (**alerting**) resolve a removed monitor's alert after its queued transitions - ([f7931d1](https://github.com/valycorp/valycheck/commit/f7931d1836e0ae1ad29718ae8da5da41d2cfeda1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backup**) time the first scheduled backup from the newest one, not process start - ([b24c522](https://github.com/valycorp/valycheck/commit/b24c522d920c132a39c5f4471b21adc52c7f715d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) pass the TCP and SNMP check host to quote::address as text - ([efa12e6](https://github.com/valycorp/valycheck/commit/efa12e69f598b6bed2d955e84b1a54e8510e91f9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) keep a database check up when closing its connection fails - ([101bb42](https://github.com/valycorp/valycheck/commit/101bb4288425949009fca803d52f7d041c348169)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) read the system resolver configuration per DNS check off the executor - ([322877a](https://github.com/valycorp/valycheck/commit/322877a50d5507ea73a4c918835925e8342233a2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) mark cut Docker and WebSocket text and drop the empty Docker message separator - ([2a952d1](https://github.com/valycorp/valycheck/commit/2a952d13df89546bd3ef548d9291fce3d906154b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) name an IPv6 target as [addr]:port in down reasons - ([ba809fd](https://github.com/valycorp/valycheck/commit/ba809fdaa3a1627654a7dc795a5e9d136d60229f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) check headers, URL hosts and blank hosts when a check is built - ([7359d9c](https://github.com/valycorp/valycheck/commit/7359d9cdcfe6f87113727be4a9ed0c61c5ff9690)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) refuse an empty body_contains or body_not_contains text at load - ([2a9e22d](https://github.com/valycorp/valycheck/commit/2a9e22d5d03fec53e31d4887cc7995acccaf7c95)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) refuse signed or zero Docker tcp ports and label-less host names - ([c42d25b](https://github.com/valycorp/valycheck/commit/c42d25b8773d9fbfed429c10254d058adc294f96)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) make Interval::from_secs refuse zero and unprintable seconds at compile time - ([e2b70bf](https://github.com/valycorp/valycheck/commit/e2b70bfe1935e1bbfcce230d9f36014b84c9b463)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) refuse webhook basic_auth over http:// to a non-loopback host - ([2525b60](https://github.com/valycorp/valycheck/commit/2525b6048a8443c1d053d5b0cbef0bbb761de775)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) normalize weekdays in Recurrence::new, not only in the config path - ([0ce2dfb](https://github.com/valycorp/valycheck/commit/0ce2dfb257be4d2e6c15679cf190445ab86ceac1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) refuse an SMTP login over tls = none unless the relay is local - ([73d3e5e](https://github.com/valycorp/valycheck/commit/73d3e5e8cb9d88ca25d332b9b77e5cdd1d0a8d91)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) acknowledge applied commands and retry file monitors a reload could not store - ([318aa55](https://github.com/valycorp/valycheck/commit/318aa55d64790b8b4851a64184af6cf906caff9b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) leave a bucket that does not decode out of the chart instead of failing it - ([7932a52](https://github.com/valycorp/valycheck/commit/7932a52b9432454a3af4360957e3e007d3499097)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) bound the Postgres startup migrations with a deadline of their own - ([41b4da4](https://github.com/valycorp/valycheck/commit/41b4da4d0e5c0b525ca95584675e98e8ba5e02a6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) bound Postgres calls on the client and move rollups past rows that do not decode - ([ef25804](https://github.com/valycorp/valycheck/commit/ef258044b982cbf641f76a7c0d3ff66b5989f753)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) keep the verify-full default for an invalid PGSSLMODE and a remote hostaddr - ([f269c5d](https://github.com/valycorp/valycheck/commit/f269c5dfcdabe35cbb050e66df0c90ac3297c643)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) delete a stored monitor that no longer loads from the monitor list - ([2b2661c](https://github.com/valycorp/valycheck/commit/2b2661cc0f63b3544d70e185d2e9ba08186e7ee3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) name the stored monitors that no longer load on the monitor list - ([6b1d25a](https://github.com/valycorp/valycheck/commit/6b1d25a94b5db922f3987386ede329e921dd7225)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) answer a rejected new-monitor form with Cache-Control: no-store - ([60bf802](https://github.com/valycorp/valycheck/commit/60bf802e9e44c25614e5e5c0578f18161c0bd702)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) restart a monitor whose delete the store refused - ([9b9dd85](https://github.com/valycorp/valycheck/commit/9b9dd852b1c2bbd5e858e2b052250a9c7681d5df)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) draw each public badge from the store at most once per minute - ([d711960](https://github.com/valycorp/valycheck/commit/d7119608a7e63162a7b8389aeb688cae071cf79e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) answer the account and monitor edit pages with Cache-Control: no-store - ([1d5cd30](https://github.com/valycorp/valycheck/commit/1d5cd30e1a6bc70a72dfc1ded305662d8cbb1a93)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) propagate a poisoned LiveRows lock instead of reaching inside it - ([060810e](https://github.com/valycorp/valycheck/commit/060810eb6057082b7e7697bbfc6c945e5e5cdd18)) - [@rsvalerio](https://github.com/rsvalerio)
#### Performance Improvements
- (**store**) box the bounded query futures so release clippy passes large_futures - ([0e32d4a](https://github.com/valycorp/valycheck/commit/0e32d4a40a6154daf98f7569ce01f8c962010ada)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**core**) property-test that redact_url never shows a secret - ([c8d4c4f](https://github.com/valycorp/valycheck/commit/c8d4c4fdade3d600801e37f76e4d14ca6663eb39)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) share the global-subscriber log capture with web tests through a test-util feature - ([f5c7db3](https://github.com/valycorp/valycheck/commit/f5c7db37fe43b34cdb54b7fa8b1efd2b7ce8f986)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) capture dispatcher logs through a global subscriber so other test threads cannot disable the callsite - ([6b4eddd](https://github.com/valycorp/valycheck/commit/6b4edddff32c3bab026052fc51cf48f3c50fc6d1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) build the name-squatting monitor's TcpCheck host through Host - ([8999f1b](https://github.com/valycorp/valycheck/commit/8999f1bbaad724151af11bf259346d5f59c8c70b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) capture logs through one global subscriber so other test threads cannot disable a callsite - ([22d8b31](https://github.com/valycorp/valycheck/commit/22d8b31c4c4215644d000a75d2c770115a39e50b)) - [@rsvalerio](https://github.com/rsvalerio)
#### Build system
- (**deps**) upgrade lettre to 0.11.26 and serde to 1.0.230 to clear RUSTSEC advisories and yanked releases - ([5b948d4](https://github.com/valycorp/valycheck/commit/5b948d47fa39cbc7bd8b7dc741ed0764806fd869)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) declare tokio rt, zeroize derive and tracing-subscriber for tests - ([cf4702f](https://github.com/valycorp/valycheck/commit/cf4702fe808a8635418087d6b01c671e89a49338)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**checks**) record certificate expiry in the TLS connect and share the SMTP and test helpers - ([d97e601](https://github.com/valycorp/valycheck/commit/d97e60169492d346d66d5dc2ae01b75e8edb3413)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) parse HTTP bodies once, drop dead helpers and share label and timeout rules - ([5b94f78](https://github.com/valycorp/valycheck/commit/5b94f781ce3b7288dd06595cd7545e1db3e38055)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) split dispatch.rs into store, clock and handle modules - ([65c2742](https://github.com/valycorp/valycheck/commit/65c274228df6e92732e524c39c82a64d4ce86d87)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) move label matchers and quoting out of route.rs into matcher.rs - ([789f04f](https://github.com/valycorp/valycheck/commit/789f04f315defda059968eda4b0c47a8dce39969)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) derive Secret's zeroize-on-drop and test the wipe itself - ([e979aa7](https://github.com/valycorp/valycheck/commit/e979aa7eba0448872e3be0094efc5dde81fbe4ce)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) send group reports as SendLog and share URL origin and error chains - ([d20f2e4](https://github.com/valycorp/valycheck/commit/d20f2e40862ce0053dc01a17389f40a877f3d652)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) share JSON decoding and validation, skip no-op state writes - ([3abd985](https://github.com/valycorp/valycheck/commit/3abd98514edb722eb1b645d81eee9bfad38594ce)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) hold status pages in a StatusPageSet that refuses repeated slugs - ([709c53c](https://github.com/valycorp/valycheck/commit/709c53cbfdc48dcfc29a3a3372ddf4f0a94b13d2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) check a status page's rules whenever one is built or deserialized - ([6ce50c1](https://github.com/valycorp/valycheck/commit/6ce50c1dcb34d51998bd55e49959b775ef14396b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) show receiver origins from notify's HttpUrl - ([d447c92](https://github.com/valycorp/valycheck/commit/d447c92eaf46e7698c82e64bb9c5b8f98bb4e401)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close code-review wave 59 - ([a8dfd15](https://github.com/valycorp/valycheck/commit/a8dfd152b2c8598447a416637acaa8723b3e4db9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0386 into code-review wave 59 - ([e5c4b30](https://github.com/valycorp/valycheck/commit/e5c4b30de11792df4c2d9a8d24f797538893be32)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 58 - ([e268a21](https://github.com/valycorp/valycheck/commit/e268a2168d3c24a092b1fd72c79438266fe18b7d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0384 into code-review wave 58 - ([9563dad](https://github.com/valycorp/valycheck/commit/9563dad8b4a11fb941e89a2ee92d40a796b42841)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 55 - ([21932f8](https://github.com/valycorp/valycheck/commit/21932f8016f90b199cdcc4408310f10f74352a78)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 57 - ([0138c72](https://github.com/valycorp/valycheck/commit/0138c72082ec2500bda00abd541af73d132f4209)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 56 - ([4c9c143](https://github.com/valycorp/valycheck/commit/4c9c143b030f7e521f1fae757b689356cda6920c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0378..0380 into code-review waves 55-57 - ([1d07075](https://github.com/valycorp/valycheck/commit/1d07075fc05d4881ab8f92ee9684a017339e8590)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 54 - ([e1f2b77](https://github.com/valycorp/valycheck/commit/e1f2b77a202747c68f4105a8551950bdd1a051ef)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 51 - ([d630ccc](https://github.com/valycorp/valycheck/commit/d630ccc60b84198b7bfc4d0ea44faad27770063f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 52 - ([6d4589d](https://github.com/valycorp/valycheck/commit/6d4589d66b14b435a799513f55ea7a1049bb07a6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 53 - ([b16285e](https://github.com/valycorp/valycheck/commit/b16285e408261556449337261bef61bb52bfdf84)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0366..0373 into code-review waves 51-54 - ([2e7fbb0](https://github.com/valycorp/valycheck/commit/2e7fbb07d06a9ff32c9a98d94337ac825d1c2c0e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 50 - ([6de98a3](https://github.com/valycorp/valycheck/commit/6de98a3bf6f814fc5c39e8a72a38b52aa9cac65d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 48 members - ([a8204da](https://github.com/valycorp/valycheck/commit/a8204da3eaf30629fc74a9bfd09bf1794672c4af)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 48 - ([bd52a91](https://github.com/valycorp/valycheck/commit/bd52a9134894b45d0a51992a1779a8b96d644a6d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 49 - ([86556f8](https://github.com/valycorp/valycheck/commit/86556f87743c14544f95ae6ab5439342ab624302)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 45 - ([420fb38](https://github.com/valycorp/valycheck/commit/420fb38040888f73796cd8a48185af8b5f19bbae)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 47 - ([a28d109](https://github.com/valycorp/valycheck/commit/a28d109880d3ba3881188df7ebfd62f0eb5e83f2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 46 - ([6f3dbf4](https://github.com/valycorp/valycheck/commit/6f3dbf402f1faddfde75109929a365acfa58a53f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file code-review-rust findings TASK-0327..0359 and triage them into waves 45-50 - ([aa5eb36](https://github.com/valycorp/valycheck/commit/aa5eb3658d8e4e2b3f1ac424edc9a0de0620b26c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close the Phase 7 umbrella TASK-0008, leave TASK-0054 standalone and parked - ([7af9764](https://github.com/valycorp/valycheck/commit/7af97645bcfcb5942b57c3c84f8e4084e912db93)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close TASK-0326, v0.4.3 proved the dist release path - ([3f75bc7](https://github.com/valycorp/valycheck/commit/3f75bc729bc9691515025a9b6dd44c69dcb18a88)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) reopen TASK-0326's release criterion until the next release proves it - ([bad33b2](https://github.com/valycorp/valycheck/commit/bad33b23e8bab0e88838302853729991dd61c8b9)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.4.3](https://github.com/valycorp/valycheck/compare/9db1cccc1f0fad6285b230d7fea51c5b5fb6c51c..v0.4.3) - 2026-12-08
#### Bug Fixes
- (**web**) resume a UI monitor through the scheduler, in turn with a queued pause - ([9db1ccc](https://github.com/valycorp/valycheck/commit/9db1cccc1f0fad6285b230d7fea51c5b5fb6c51c)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- (**mise**) pin cargo-dist so the release check can run dist plan - ([08155ad](https://github.com/valycorp/valycheck/commit/08155ad7a69f39c4f6bbbd49a854bde9c4a0458d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**release**) make release.yml plain dist generate output - ([0cf04ff](https://github.com/valycorp/valycheck/commit/0cf04ffde08f76522cda41d4a644b5cfad5ffe98)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.4.2](https://github.com/valycorp/valycheck/compare/1b1f248f4fa5aa3b71b3a47c410c28b3cbac8a46..v0.4.2) - 2026-12-08
#### Bug Fixes
- (**alerting**) read the store again until a resync succeeds - ([ca0cf39](https://github.com/valycorp/valycheck/commit/ca0cf39b22e9211ce1700bba8375073c525d21f7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**deps**) update serde_json to 1.0.157 for RUSTSEC-2026-0649, 0650 and 0659 - ([c007938](https://github.com/valycorp/valycheck/commit/c007938aafe6e944f7582c7ee08da9f5f1efbf7b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) return from set_routes once the alerts are regrouped - ([3ddeff8](https://github.com/valycorp/valycheck/commit/3ddeff8980067be5a41519a6ef08638a3de518ff)) - [@rsvalerio](https://github.com/rsvalerio)
- (**reload**) drop removed receivers and publish status pages and receivers to the web - ([221523f](https://github.com/valycorp/valycheck/commit/221523f7f164e048db6d85e3868b3e30d5bc1798)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) make SQLite's admin password-hash check case sensitive, like the store's - ([1122699](https://github.com/valycorp/valycheck/commit/11226993e6be62cbb9ea344c1add27372aa565fa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) store a UI pause again once the monitor's task has stopped - ([d3a6a2f](https://github.com/valycorp/valycheck/commit/d3a6a2f1eaa3fc1af1ab2023ce4e0b8eee521762)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) zeroize the metrics token copy held in web state - ([688caac](https://github.com/valycorp/valycheck/commit/688caac76f2ab4310f0a84de820a6d59d1e0e1cd)) - [@rsvalerio](https://github.com/rsvalerio)
#### Performance Improvements
- (**web**) share one snapshot read across list subscribers lagging together - ([36f6425](https://github.com/valycorp/valycheck/commit/36f64250f7ae79ec21209d5aee25f3d9bf6128d7)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- (**backup**) say only a killed process leaves a scheduled backup's .partial file - ([0341393](https://github.com/valycorp/valycheck/commit/034139338c5f7db71ea6952066d07cc1aec35e4b)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**notify**) reach the dispatcher deadline's overflow fallbacks through a free deadline fn - ([b4c3cb5](https://github.com/valycorp/valycheck/commit/b4c3cb5d599125519f11158a4066c0c579b7f534)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) make the schema's checks refuse rows written past the store, on both backends - ([12f5867](https://github.com/valycorp/valycheck/commit/12f5867d538dc5811c3a6a81f8cd0cdaaa042e77)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**store**) move open_store and open_existing_sqlite into a store module - ([b3089ae](https://github.com/valycorp/valycheck/commit/b3089aecacea1ad00add9ddfb749c50beb8d72f1)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close code-review wave 44 - ([143ab4e](https://github.com/valycorp/valycheck/commit/143ab4e591b48bb8c3df8728632bf1c52f5cce96)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0324 into code-review wave 44 - ([56a3b70](https://github.com/valycorp/valycheck/commit/56a3b7083f8fc4d8fba8204ba16a3727b0bc8768)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 42 - ([0be4bad](https://github.com/valycorp/valycheck/commit/0be4bad66418ceab0f6f4258327d5058b7ff2247)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 39 - ([320036a](https://github.com/valycorp/valycheck/commit/320036accd721e6ddf1dd90454e6c3915229c0c4)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 40 - ([7ed6942](https://github.com/valycorp/valycheck/commit/7ed6942893065153f56fa7ffd087702eee0868e1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 43 - ([16f9db2](https://github.com/valycorp/valycheck/commit/16f9db2df0948a276cd1a55b3b0d0925757ddf98)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 41 - ([6635a6c](https://github.com/valycorp/valycheck/commit/6635a6c36c538af9533ba7747c78d90ba1ed03d2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage TASK-0309..0318 into code-review waves 39-43 - ([1b1f248](https://github.com/valycorp/valycheck/commit/1b1f248f4fa5aa3b71b3a47c410c28b3cbac8a46)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.4.1](https://github.com/valycorp/valycheck/compare/d2fd198713a18dbe3fdaa7def950f245ea40b013..v0.4.1) - 2026-12-06
#### Bug Fixes
- (**alerting**) retry a transition whose monitor cannot be read instead of dropping it - ([9284b1b](https://github.com/valycorp/valycheck/commit/9284b1bffacd643256009dca34d1d7cf20fe2c18)) - [@rsvalerio](https://github.com/rsvalerio)
- (**binary**) log to stderr and make the root modules depend one way - ([04ccd80](https://github.com/valycorp/valycheck/commit/04ccd800e6185effc6c4796ace0369797662a76d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) expect useless_conversion on unix, where hickory already returns NetError - ([3d1cfe7](https://github.com/valycorp/valycheck/commit/3d1cfe7c8d5bfabaa1f737370116528b8a5b1f5d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) drop Debug from docker Answer, whose body holds the container env - ([3105e9a](https://github.com/valycorp/valycheck/commit/3105e9aee0a037b5ac8ff3adb87b89042909b511)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) read the DNS system resolver configuration once per process - ([f2cda47](https://github.com/valycorp/valycheck/commit/f2cda4760bf04835c5a8f0ac60361387fe3d2e7b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**config**) zero the metrics token on drop and stop cloning Settings - ([b6c0475](https://github.com/valycorp/valycheck/commit/b6c04757f6ddd2dee473d093dfa8b963c47fc217)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) hide query values under any secret-like key in redact_url - ([90c2c10](https://github.com/valycorp/valycheck/commit/90c2c10a07ea9c7ce7bdc5759038fa8d95323edb)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) refuse an HTTP check whose URL is not http:// or https:// at load - ([70397d4](https://github.com/valycorp/valycheck/commit/70397d4002df5d46d7ccf040747262b1e4e1a38a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) parse a receiver URL in full when it loads, as the HTTP client will when it sends - ([3a7c879](https://github.com/valycorp/valycheck/commit/3a7c8791b51c646cf2db6a8ed52a3b247807b026)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) let the Alertmanager notifier read the dispatcher's clock for endsAt - ([48b8579](https://github.com/valycorp/valycheck/commit/48b8579832c997e295010ec7532cc2c32281d78e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) identify a group's route by what it matches and where it sends, not by its position - ([4e0f00c](https://github.com/valycorp/valycheck/commit/4e0f00cd2371d4c259fd8e04de210d8d553a821b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) reject a route whose repeat reaches the ends_after of the Alertmanager receiver it reaches - ([b00700c](https://github.com/valycorp/valycheck/commit/b00700c217e0098597127e3b62068524c459a84c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) send due groups concurrently, one per receiver, while the dispatcher keeps handling input - ([de4e3e8](https://github.com/valycorp/valycheck/commit/de4e3e808d58b1df013703eef738f2776fcc6a56)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) start no monitor from an assumed health, pause a removed one after it stops, read health in one query - ([69ff430](https://github.com/valycorp/valycheck/commit/69ff43018d1d295679b82c673794cf35bacadea8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) report the schema's refusals as variants of the store error - ([2a64684](https://github.com/valycorp/valycheck/commit/2a64684b5fab36707e2c42522cb7a2140c10ac7f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) stop reusing the ids of deleted maintenance windows - ([0a3c348](https://github.com/valycorp/valycheck/commit/0a3c348d5c8ef7b6cf22fc1d5a582bafdc723949)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) own a backup's partial file with a guard that removes it - ([ad84214](https://github.com/valycorp/valycheck/commit/ad842141be3ca3f1b4ae5f01b073a4ac7bbb58bf)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) let a reload replace the status pages and receivers after start - ([f06fffb](https://github.com/valycorp/valycheck/commit/f06fffb96f110ba537db1c408492768f2d887f7c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) extend the admin's session on use so it ends after a week idle - ([1dcb20f](https://github.com/valycorp/valycheck/commit/1dcb20f5d12806f132950b79ca4a2c098fbf2bc9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) never render an uptime with a failed check as 100% - ([4b3a165](https://github.com/valycorp/valycheck/commit/4b3a1653f9183995f4c74fa40ba1163524a784ef)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) send recovery codes no-store and share the 500 page and time formats - ([a396db0](https://github.com/valycorp/valycheck/commit/a396db0cfa1dcee4c030aa9bce4f2b329b071870)) - [@rsvalerio](https://github.com/rsvalerio)
#### Performance Improvements
- (**store**) return every monitor's health in one query - ([218478f](https://github.com/valycorp/valycheck/commit/218478f2b7c58b7752a19c4c7e48fb37f4634a04)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) render a beat's live row once for every monitor list - ([a892205](https://github.com/valycorp/valycheck/commit/a8922059f9d204988b763286a92c38944d3b31d6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) record an API token's last use at most once a minute - ([d70cee3](https://github.com/valycorp/valycheck/commit/d70cee3cd6c8d69337e0f15e7e87eea73b9ba884)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- (**checks**) state the SNMP module's scope and the BER OID encoding rule - ([28c60d1](https://github.com/valycorp/valycheck/commit/28c60d1fe106b72c8e72ba037008486920284647)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) say that a check's Serialize writes its secrets for the store - ([de381d4](https://github.com/valycorp/valycheck/commit/de381d43e0a050c303f23f601f7538d993f673c4)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) move the doc that describes compare onto compare - ([84cf2d1](https://github.com/valycorp/valycheck/commit/84cf2d1d36225534a30355f649958f9ec3edc41e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**plan**) note that webhook group keys and the web UI's group read differently once, after the upgrade - ([4feb829](https://github.com/valycorp/valycheck/commit/4feb8296d0384ab51ab343d7d4f85121ce17c773)) - [@rsvalerio](https://github.com/rsvalerio)
- (**plan**) record that dispatcher sends run concurrently, one per receiver - ([18c90f0](https://github.com/valycorp/valycheck/commit/18c90f0006456e45b720e5c87d3717012734cc12)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) give the PostgresUrl doc's details a paragraph each - ([2b356fe](https://github.com/valycorp/valycheck/commit/2b356fed793829c75bf6dbf57ce6133f7ffc5ca6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) state the CSP without citing the plan entry - ([1ec039b](https://github.com/valycorp/valycheck/commit/1ec039b1109336fd63bf96c373c8508840382919)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**checks**) pin the SMTP reply line cap and cover a reset after EHLO - ([e5f770b](https://github.com/valycorp/valycheck/commit/e5f770bf524d50593ef528987c04c82c1df3f1d3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) pin the WebSocket message cap and cover a dropped connection - ([81871a4](https://github.com/valycorp/valycheck/commit/81871a42dbbe8fdba46564cce755a90bf2437933)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) pin the Docker check's 1 MiB body cap at its boundary - ([8501d42](https://github.com/valycorp/valycheck/commit/8501d42ecbbd2d9f1c916458bc04720896c2b2f7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) cover the MQTT size limit, malformed packets and a reset - ([002aa6f](https://github.com/valycorp/valycheck/commit/002aa6f527f2c0fe829bcb37a3d8f605e486af2c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) build the self-signed TLS fixture once, in tls::tests - ([db78089](https://github.com/valycorp/valycheck/commit/db78089e10a214872d678d0f83bab90fd083e476)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) assert the URL-credential runs of Redis and MQTT are up - ([5657004](https://github.com/valycorp/valycheck/commit/5657004dde812d592cf62bfb23319f7099e152bf)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) assert that a silent DNS server ends in the lookup's timeout - ([7f52d2a](https://github.com/valycorp/valycheck/commit/7f52d2a6468598cf4da1e935d782817e62e34e9f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**cli**) run valycheck backup as a process - ([c9bba3d](https://github.com/valycorp/valycheck/commit/c9bba3d6fa68769a678e5154ef66435369f52244)) - [@rsvalerio](https://github.com/rsvalerio)
- (**e2e**) run the example config against loopback only - ([b7b6128](https://github.com/valycorp/valycheck/commit/b7b61289411c7bd7ab90fcda93400d2952b964cb)) - [@rsvalerio](https://github.com/rsvalerio)
- (**e2e**) assert the ping path where no ICMP socket is permitted - ([2e4c22b](https://github.com/valycorp/valycheck/commit/2e4c22b06d77316aa38f6d646edaadf40bf01de3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) build the wave's new tests on the shared test helpers and the store's failure switch - ([eb20116](https://github.com/valycorp/valycheck/commit/eb201162a246480543dcb46a5571f9d5b85acf75)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) hold the refused-connection port for the whole test - ([fe502b2](https://github.com/valycorp/valycheck/commit/fe502b2dccbd440bea9a5368c24340645d42f64e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) cover Windows iteration and with_annotation, importing the shared helpers - ([a8983d5](https://github.com/valycorp/valycheck/commit/a8983d584796adfd45d22aa741fc38942da67e63)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) exercise the dispatcher's store failures, a dropped last handle and a stopped one - ([32b963d](https://github.com/valycorp/valycheck/commit/32b963d6da912b6e69c79abf85dbaad54df93999)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) define the at, parse and labels test helpers once - ([6d79c02](https://github.com/valycorp/valycheck/commit/6d79c0279bb33bee6d1e58f1946f27dcc2e7df31)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**checks**) carry a session's certificate expiry in one shared Certificate - ([55262b9](https://github.com/valycorp/valycheck/commit/55262b95b8e2e0c303d0f5b2f5b9385d23dab28f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) move certificate expiry parsing into the tls module - ([3cd2dde](https://github.com/valycorp/valycheck/commit/3cd2dde1b6999a1eb0f55237ee141bee6d2fecca)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) name the MQTT client-id constants the 23-byte limit pins - ([790fbe7](https://github.com/valycorp/valycheck/commit/790fbe75a7359c3cb77aa50c249642ed3582c75b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) return a plain-or-TLS stream enum from Endpoint::connect - ([893d5a6](https://github.com/valycorp/valycheck/commit/893d5a60d72fc0554fc7957cccaf548f64c10b67)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) name the limits pinned to SNMP, MQTT, Docker and HTTP and build their messages from them - ([0c7ba5c](https://github.com/valycorp/valycheck/commit/0c7ba5cc1e87d8006a8c458ae897854e13a691b7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) say what the caller forgot in every must_use attribute - ([e46c0fc](https://github.com/valycorp/valycheck/commit/e46c0fc74d1e3977329e58bdfd71443d21c95ec9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) make the group keys of an alert a free function of group.rs - ([d628dd2](https://github.com/valycorp/valycheck/commit/d628dd250e53484da215677bc162d051e3839553)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) move rollup's backend steps into rollup/steps.rs - ([49b9272](https://github.com/valycorp/valycheck/commit/49b9272d39c83a7a5bd5283e8b12f904534c510c)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close code-review wave 29 - ([9113653](https://github.com/valycorp/valycheck/commit/9113653807b93cbc5764119f257228deceb7c5a9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 30 - ([d6204fb](https://github.com/valycorp/valycheck/commit/d6204fbfaf6b36e2ee41bfd83a5e1a9f4def23a9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 32 - ([110ac36](https://github.com/valycorp/valycheck/commit/110ac36acca9c377a71087f11f9676fdc071a768)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 37 - ([d3b811c](https://github.com/valycorp/valycheck/commit/d3b811c3c629cf3c4562d7c7c2cafea95fc2e3f3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 33 - ([c433ec6](https://github.com/valycorp/valycheck/commit/c433ec6bed83001455f332d6965da880cddf1f0d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 38 - ([195baaa](https://github.com/valycorp/valycheck/commit/195baaa9a78a1d174a879f3a785f48d6e45c1abf)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 36 - ([3a5192f](https://github.com/valycorp/valycheck/commit/3a5192f3317f623f206e7e8229391176fc5c0377)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 34 - ([c7ffb7a](https://github.com/valycorp/valycheck/commit/c7ffb7a7ed060c568c0b5075a2ab8f0d47228341)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 27 - ([ddd0d47](https://github.com/valycorp/valycheck/commit/ddd0d47923d1af5806908c036f7d3547e6982d1c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 26 - ([2ef5051](https://github.com/valycorp/valycheck/commit/2ef5051e3482cd55c922f557ae5c1ffd95c6ae95)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 35 - ([b6f395c](https://github.com/valycorp/valycheck/commit/b6f395c2f6ec41c8ac809537dfcae1327dd80da2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 28 - ([378700e](https://github.com/valycorp/valycheck/commit/378700e46e9cd449826810c0ca4c0175106e1019)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 31 - ([7206134](https://github.com/valycorp/valycheck/commit/7206134c87a1bb99fab2249f70d0a3314b6a7cc6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) record review request 2026-12-05-1 and code-review waves 26-38 - ([d2fd198](https://github.com/valycorp/valycheck/commit/d2fd198713a18dbe3fdaa7def950f245ea40b013)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.4.0](https://github.com/valycorp/valycheck/compare/e2ed4268d5728361eec0506505c4714400b51221..v0.4.0) - 2026-12-05
#### Features
- (**web**) give the interface a design of its own - ([e2ed426](https://github.com/valycorp/valycheck/commit/e2ed4268d5728361eec0506505c4714400b51221)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.3.0](https://github.com/valycorp/valycheck/compare/2e5ae218325628d802997a50e0fd1bd73f2fce94..v0.3.0) - 2026-12-05
#### Features
- (**web**) style the UI with Basecoat and add light and dark themes - ([364ebe2](https://github.com/valycorp/valycheck/commit/364ebe25f6b56654de98ca19e9519f3b2350b4df)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close TASK-0008.05, forge and ops release abstractions adopted - ([5edf3f3](https://github.com/valycorp/valycheck/commit/5edf3f3e76fa68601a8655cb38b4bd1e004accc5)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) vendor Basecoat CSS 1.3.0 - ([2e5ae21](https://github.com/valycorp/valycheck/commit/2e5ae218325628d802997a50e0fd1bd73f2fce94)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.2.3](https://github.com/valycorp/valycheck/compare/c3c79d6151415e9fa37309e274d0b7701a08c396..v0.2.3) - 2026-12-05
#### Bug Fixes
- (**checks**) cap the SNMP OID quoted for an answer about another object - ([6ca3897](https://github.com/valycorp/valycheck/commit/6ca38975bb457ac60d735039f8f2eee08b85b01f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) cap the DNS answers quoted in a down reason - ([ed9d356](https://github.com/valycorp/valycheck/commit/ed9d3569f59abc73e72e58a486f9643a14d58cfa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) drop Endpoint's derived Debug, which printed the URL password - ([7f1e0b2](https://github.com/valycorp/valycheck/commit/7f1e0b25a963e1c17bf9d56d9f0e2f37942683d7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**config**) do not echo a rejected metrics token in the startup error - ([366640c](https://github.com/valycorp/valycheck/commit/366640cb7a7cf01c29c29a72017bb29182cf5c1e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 3) - ([4121abf](https://github.com/valycorp/valycheck/commit/4121abf971fd896866a89208944bd6b31ee162a9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) cap the received value quoted in an expectation's down reason - ([5d74e22](https://github.com/valycorp/valycheck/commit/5d74e228483ead0dddc28c7ae2c473e19083f9e0)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) give HttpUrl, Retries and Headers typed errors that never echo secrets - ([143881b](https://github.com/valycorp/valycheck/commit/143881b51699a0aa18793207906a21d8f66ab198)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) print render and TLS error causes once in an error chain - ([cc5314d](https://github.com/valycorp/valycheck/commit/cc5314d3590baf43c9255fe53ef868c6e39bda44)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) stop the process when the stored monitors cannot be loaded - ([9f638bb](https://github.com/valycorp/valycheck/commit/9f638bbe5430424154a9a72af4cab1443658c112)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) leave a monitor row that does not decode out of the list - ([a4ad25f](https://github.com/valycorp/valycheck/commit/a4ad25f012fc6557c604dcdb022fb81f1fe41b40)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) name the row of a chart bucket whose start does not decode - ([5fa4c45](https://github.com/valycorp/valycheck/commit/5fa4c458b4fe046b5219d222b015d67061d49cd8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) name the table and row key in corrupt-row errors - ([d89f639](https://github.com/valycorp/valycheck/commit/d89f6391e04208a0312c611444c777c3e1472521)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) open an existing SQLite database instead of checking for it first - ([3b68924](https://github.com/valycorp/valycheck/commit/3b689249de93f7b5be2e3d4a3eda97b0e28220e3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) coalesce status page cache misses and propagate mutex poison - ([8a38fa3](https://github.com/valycorp/valycheck/commit/8a38fa38936fd5c373fb59f977f83c4d012d1639)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) zeroize the TOTP key and stop it being Clone - ([e8a7ac8](https://github.com/valycorp/valycheck/commit/e8a7ac8bc148868bc6f12ec58ccd475a9141e76f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) keep the metrics bearer token out of AppState's Debug - ([b914d34](https://github.com/valycorp/valycheck/commit/b914d34cceecb533b0745173df5671928d5c25bc)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 1) - ([4780d24](https://github.com/valycorp/valycheck/commit/4780d24d949308b28c541c2886bea731718dc28d)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- (**notify**) document AlertStore errors and how the dispatcher handles them - ([e0b6d12](https://github.com/valycorp/valycheck/commit/e0b6d1212c488507d8cb5413879a55bb69e3302a)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**checks**) test ping lookup failures through an injected lookup - ([ce0e8dc](https://github.com/valycorp/valycheck/commit/ce0e8dc2cf3b1adb1aefc92f3cbd50fe3773be8d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) state the step transition property without step's own expression - ([b51bfb9](https://github.com/valycorp/valycheck/commit/b51bfb91003fbe355b1531ab17398c9023d99757)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) test the PGSSLMODE TLS decision through the shipped code - ([d33dd8e](https://github.com/valycorp/valycheck/commit/d33dd8e577425a70f13ab1bc121dda2c440a0cf4)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**backup**) spell the backup count NonZero<usize> - ([b440593](https://github.com/valycorp/valycheck/commit/b440593b5926f493755bb9e124cc163e9903ba91)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) enforce check and monitor rules by construction - ([de2e51f](https://github.com/valycorp/valycheck/commit/de2e51fcf19b03b1257461911653bbe752de02e9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) take the alert kind label from Check::kind - ([fd98ab6](https://github.com/valycorp/valycheck/commit/fd98ab64272e1cc698f0e0e4739cd577ed5ed130)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) share one percent-encoding helper across the views - ([4088896](https://github.com/valycorp/valycheck/commit/4088896eac38af6c561dcec780b8aadf4b85bcdc)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close TASK-0231, TASK-0232 and TASK-0233 - ([2bef739](https://github.com/valycorp/valycheck/commit/2bef7395e6a04037ff3047598c4c6365969b381b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file the flaky valycheck-checks test seen during the run - ([4017dd3](https://github.com/valycorp/valycheck/commit/4017dd3e249bd52181b4effa6162950b8df7501b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 19 - ([109bb63](https://github.com/valycorp/valycheck/commit/109bb639822840d489012da8106de9d4d09a2184)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 23 - ([772dcb7](https://github.com/valycorp/valycheck/commit/772dcb70e7fb4b64a554f78866159a3213dcd012)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 24 - ([d7e06da](https://github.com/valycorp/valycheck/commit/d7e06daa85de69975ad5a62c0791a0374aece98a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 25 - ([de277c8](https://github.com/valycorp/valycheck/commit/de277c80529cdea03649d62c5de212c5daea5cff)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 21 - ([d01f2c5](https://github.com/valycorp/valycheck/commit/d01f2c5e389d9cb94bfefc558db0c549739aa1d7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 22 - ([5fc2c03](https://github.com/valycorp/valycheck/commit/5fc2c030bfb0564bc479be118470e9b55a4bc909)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 20 - ([311962d](https://github.com/valycorp/valycheck/commit/311962d05dfca7adda9ec0baffc6c494cb44e335)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file code-review-rust findings and triage them into waves 19-25 - ([d62336e](https://github.com/valycorp/valycheck/commit/d62336e86bebe592f6487b8014ce989f2e7e9f40)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close TASK-0194, the first release on forge v0.9.0 - ([c3c79d6](https://github.com/valycorp/valycheck/commit/c3c79d6151415e9fa37309e274d0b7701a08c396)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.2.2](https://github.com/valycorp/valycheck/compare/9c818e9cb789f931a093f147fcca6559740fa29f..v0.2.2) - 2026-12-03
#### Bug Fixes
- (**web**) link the new monitor form from the monitor list - ([85aaab4](https://github.com/valycorp/valycheck/commit/85aaab4905304295da56b434a8063bd1fa0d0531)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- describe the release on forge v0.8.0 - ([f9ef634](https://github.com/valycorp/valycheck/commit/f9ef6344ea6cfc2580b1af021e407c8f851289d1)) - [@rsvalerio](https://github.com/rsvalerio)
#### Build system
- (**deb**) one package spec for CI and the release - ([d8c709b](https://github.com/valycorp/valycheck/commit/d8c709b7ab462f809604d6ebbab3aec99dc198c2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**deb**) generate the service package with forge's publish-deb-dist - ([1afa64e](https://github.com/valycorp/valycheck/commit/1afa64eed65c5d85d38d742976abbb78e195e506)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- (**bump**) drop the owner input and the RUSTC_WRAPPER hook workaround - ([9c818e9](https://github.com/valycorp/valycheck/commit/9c818e9cb789f931a093f147fcca6559740fa29f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**release**) adopt forge's canonical release.yml and publish-ghcr - ([85ce33e](https://github.com/valycorp/valycheck/commit/85ce33ee826f6692ae45bed67be23127d187b785)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) file the first-release check on forge v0.9.0 - ([a17b1f8](https://github.com/valycorp/valycheck/commit/a17b1f81c77a2e13dfa931a7f58b4ba03e52ea8e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**foundation**) pin ops 0.98.2 and drop the publish-deb waivers - ([c4fb0a9](https://github.com/valycorp/valycheck/commit/c4fb0a9694e27ea88147e9102e2e0ff8853df050)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.2.1](https://github.com/valycorp/valycheck/compare/e417643c20610ff4a4bddff5afd8989ce86b2aeb..v0.2.1) - 2026-12-02
#### Bug Fixes
- (**admin**) read the new password with echo off and wipe it after use - ([fa7bd7c](https://github.com/valycorp/valycheck/commit/fa7bd7cfc82d92ad34dd0cc50bf691145ffb4146)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) reject push tokens shorter than 16 characters - ([105326b](https://github.com/valycorp/valycheck/commit/105326b6db986b8ed06300fdbd989c3cfa3d2caf)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) reject an Alertmanager url with a query or fragment - ([d6f046a](https://github.com/valycorp/valycheck/commit/d6f046ab86a94e9b1d41e43d25d7b3f4e615c019)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) prune in bounded batches so the write lock is held briefly - ([667fba8](https://github.com/valycorp/valycheck/commit/667fba871ceebb96a1cca4522d154be6cc12ded9)) - [@rsvalerio](https://github.com/rsvalerio)
#### Performance Improvements
- (**store**) fetch latest alerts in one query per chunk - ([c1ab6ab](https://github.com/valycorp/valycheck/commit/c1ab6abf994858cda2df833ac469af456794b5f1)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**checks**) make the ping DNS deadline test deterministic - ([578c1d1](https://github.com/valycorp/valycheck/commit/578c1d1094748a7cb92deb8d64103cb0e20bcb07)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- keep mise's shims off PATH in the deb job - ([a337f1a](https://github.com/valycorp/valycheck/commit/a337f1ae5d17e530137ad4bc71456410f54cd8a7)) - [@rsvalerio](https://github.com/rsvalerio)
- install only the rust toolchain in the deb job - ([7556ffa](https://github.com/valycorp/valycheck/commit/7556ffa6a1f0875b3f0d750177f10e3cbab5c3b4)) - [@rsvalerio](https://github.com/rsvalerio)
- skip CI and Docker for changes that touch only the backlog - ([985c729](https://github.com/valycorp/valycheck/commit/985c729ee0c7733a518d8469438070aba175f7de)) - [@rsvalerio](https://github.com/rsvalerio)
- resolve the deb job's tools from GitHub, not mise-versions - ([3644023](https://github.com/valycorp/valycheck/commit/36440238dab3182e47178499fa389efdece29f13)) - [@rsvalerio](https://github.com/rsvalerio)
- pin ops 0.98.1 - ([e417643](https://github.com/valycorp/valycheck/commit/e417643c20610ff4a4bddff5afd8989ce86b2aeb)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close code-review wave 17 - ([1a91152](https://github.com/valycorp/valycheck/commit/1a9115272f45c2eb80f33be045d10d8c9ca5897b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 16 - ([ee1e0fd](https://github.com/valycorp/valycheck/commit/ee1e0fd09631ee51abdb700a83d3e4d6e912ce45)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 18 - ([ab99fac](https://github.com/valycorp/valycheck/commit/ab99fac89c46f2dcfb6fbeb4ec51d45d5adc0ed9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage review findings into waves 16-18 - ([c88ee26](https://github.com/valycorp/valycheck/commit/c88ee26c898686c07a50b1580c89a1bc0d9e8f13)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) correct TASK-0184's record of the deb job fix - ([8e46420](https://github.com/valycorp/valycheck/commit/8e464209ec893cf96703abad5353131474472267)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file the flaky ping lookup-deadline test - ([481773e](https://github.com/valycorp/valycheck/commit/481773ebff32a41f5e02f9719118ba762d7229b3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) end the refiled task files with a newline - ([68ce564](https://github.com/valycorp/valycheck/commit/68ce564da8f7cb4f66d3af8064a679ecd745641a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) file five findings from a second run of TASK-0062's review - ([1cdc284](https://github.com/valycorp/valycheck/commit/1cdc28421a24081ac9b14bd50274f6d1487ff36e)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.2.0](https://github.com/valycorp/valycheck/compare/12a4419427c4b56286a2878ae5f05fcf0ef1f7cc..v0.2.0) - 2026-12-02
#### Features
- (**checks**) opt in to following cross-host HTTP redirects - ([3ffa2fd](https://github.com/valycorp/valycheck/commit/3ffa2fdd35fc4a8216e6f339a6b9ddc75c766c29)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) give SMTP sends an overall deadline - ([aebf28a](https://github.com/valycorp/valycheck/commit/aebf28a36779552a245eb2d5eb7ddec8c3348979)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) count scheduler events alerting missed - ([7504544](https://github.com/valycorp/valycheck/commit/750454480b97a5232cec7c72928937e5677e3a16)) - [@rsvalerio](https://github.com/rsvalerio)
#### Bug Fixes
- (**app**) supervise background tasks and resync alerting after lag - ([1ed2153](https://github.com/valycorp/valycheck/commit/1ed21538d9c656f90c2d3c1c44e6de6337a0daa0)) - [@rsvalerio](https://github.com/rsvalerio)
- (**binary**) name paths and addresses in errors and refuse in --check-config what startup refuses - ([2b9fc41](https://github.com/valycorp/valycheck/commit/2b9fc417c910f93a3c01d1ad5494c6d4b548eee0)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) skip the loopback ping test where CI refuses ICMP sockets - ([eb9a180](https://github.com/valycorp/valycheck/commit/eb9a180923981dbe2fac58fe9b8b775f2f45863d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) follow HTTP redirects only on the check's own host - ([487857a](https://github.com/valycorp/valycheck/commit/487857acac86f6afd6040bce611b3e2ed3e645da)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) give a ping run one overall deadline - ([00402f8](https://github.com/valycorp/valycheck/commit/00402f8a9f08efec9883d45f3dc375c427a6e9e3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) bound MySQL and MariaDB statements to the check timeout server-side - ([2480777](https://github.com/valycorp/valycheck/commit/2480777bb99ac374feb399b89d36d02061322a06)) - [@rsvalerio](https://github.com/rsvalerio)
- (**deps**) move off the yanked pin-project-lite 0.2.18 - ([49e9ca5](https://github.com/valycorp/valycheck/commit/49e9ca5de5afe2e6e967d18c8ad3b148fc41ebfb)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) zeroize Secret on drop - ([efe9663](https://github.com/valycorp/valycheck/commit/efe966321aac7f5957d2be79742a94cdd461c72f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) bound the dispatcher's shutdown drain and read the system wall clock - ([4c6d65b](https://github.com/valycorp/valycheck/commit/4c6d65b25d93d6c198931119f9f6e380dc1462ee)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) rewrite legacy JSON pointers once when the store opens - ([f59d460](https://github.com/valycorp/valycheck/commit/f59d4605ce3ae11a6c3df47e8c772cb1b1ec38cc)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) log a repaired legacy JSON pointer at debug, not per load as a warning - ([140f012](https://github.com/valycorp/valycheck/commit/140f0122a2fe8c3954000ec391b7c1509807bb3c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) load monitors with legacy JSON pointers and report name clashes as NameTaken - ([be8a531](https://github.com/valycorp/valycheck/commit/be8a5314a7c01948468eae81b8899332cefd8a2a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) harden backups, Postgres connections and secrets - ([64e8bcb](https://github.com/valycorp/valycheck/commit/64e8bcbab0c3d316fb81961dfb9f84ca9135c4bb)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) delete monitors while the scheduler is stopped and log management failures - ([fe99a26](https://github.com/valycorp/valycheck/commit/fe99a26a5b25870194cc8c605497f541f2bdb8e3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) reserve login attempts, bound argon2, add security headers and trusted proxies - ([047228c](https://github.com/valycorp/valycheck/commit/047228c2aca837a1a86a26e2ed42bfd99bab1875)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) compare the metrics token's digests with subtle - ([a11e5bb](https://github.com/valycorp/valycheck/commit/a11e5bb21ca0d673fb3c61fa8328958aac23a56e)) - [@rsvalerio](https://github.com/rsvalerio)
#### Performance Improvements
- (**web**) read monitors concurrently, cache status pages and log structured fields - ([9a76b44](https://github.com/valycorp/valycheck/commit/9a76b44b161e9c8bf2169a0531c9d64ddc14f533)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- (**plan**) record unframeable status pages, lettre's SMTP password copy and the pointer rewrite - ([f0a2d5d](https://github.com/valycorp/valycheck/commit/f0a2d5deba5b5f4abfa6e0d0cf19afefac22ed20)) - [@rsvalerio](https://github.com/rsvalerio)
- describe trusted proxies and the validated base URL - ([d9f5685](https://github.com/valycorp/valycheck/commit/d9f568539964d4d289ef0dd65968e83c4b1aa7c8)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**checks**) skip the unanswered-connect test where the kernel refuses a full queue - ([d64951d](https://github.com/valycorp/valycheck/commit/d64951d64d49ac75c76252fda291b5ba534b41d7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) add property tests for the SNMP, MQTT, SMTP and Redis parsers - ([859b41c](https://github.com/valycorp/valycheck/commit/859b41cb182d567ef358231518c5bcd941cd7b46)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) fail the ping test under CI and cover socket-free down paths - ([ba4619d](https://github.com/valycorp/valycheck/commit/ba4619d4efed36e28d7597d8a17f40f3847d495a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**cli**) clear every VALYCHECK_ variable, use tempdirs and cover the new startup checks - ([0b31ff1](https://github.com/valycorp/valycheck/commit/0b31ff1db14d844d2f1663642262e5a72b5776cd)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) use assert_matches! in the database.rs tests - ([6e555d7](https://github.com/valycorp/valycheck/commit/6e555d72204d0aa6bf92580d16db77dd6f8dd241)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) assert exact refusal errors and cover racing TOTP and rollup calls - ([4f27d98](https://github.com/valycorp/valycheck/commit/4f27d987c802160b692bca9652180a3c7d836e04)) - [@rsvalerio](https://github.com/rsvalerio)
#### Build system
- (**core**) depend on subtle for constant-time comparison - ([34cdac1](https://github.com/valycorp/valycheck/commit/34cdac102af4fdced91c69729ab8f7266a463941)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) depend on proptest for tests - ([b662df0](https://github.com/valycorp/valycheck/commit/b662df0d3949afa938f952a7c65da467aa8b42d7)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- stop mise-action exporting sccache into the deb job - ([e6fcb64](https://github.com/valycorp/valycheck/commit/e6fcb644d35f0877d74007afd4f05ff145f2f46b)) - [@rsvalerio](https://github.com/rsvalerio)
- adopt ops 0.97 release-config check and set sccache through mise [env] - ([be66c9c](https://github.com/valycorp/valycheck/commit/be66c9ce95758f4b3751db6ac117df8223fec08f)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**binary**) record errors and values as named log fields - ([287e805](https://github.com/valycorp/valycheck/commit/287e8053de08808931c5a0ae404ff8362a274562)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) spell the ping count as NonZero<u8> - ([6488c18](https://github.com/valycorp/valycheck/commit/6488c1818b1c5e4895b5acc9320d06a765c4df98)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) share TLS, URL endpoint and timeout plumbing with typed errors - ([b6c2232](https://github.com/valycorp/valycheck/commit/b6c2232fece384d3d32c4aab9d610acc0386051b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) split check.rs and make check types enforce their rules - ([e819e81](https://github.com/valycorp/valycheck/commit/e819e812c45309b8bbd943cbbcfacb138b5d0e8a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) give Matcher parsing a typed MatcherError - ([9d4e35e](https://github.com/valycorp/valycheck/commit/9d4e35ec52677ba766e740668c4f410aa00ad175)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) type errors and secrets, enforce receiver and matcher invariants - ([f44331a](https://github.com/valycorp/valycheck/commit/f44331a0d37c1c1fb1f55f13d84ae7e224cf4851)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) define the token, beat and rollup SELECT column lists once - ([42b43ac](https://github.com/valycorp/valycheck/commit/42b43acd519137f6143582d308848d979b14195c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) define the alert and notification column lists once - ([d96e73d](https://github.com/valycorp/valycheck/commit/d96e73d0369970ba1aeaa54fcfa7f6326a999d66)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) type the public errors and keep the views private - ([e053cfa](https://github.com/valycorp/valycheck/commit/e053cfa10db12e2cc038d336c7c9843fc63e4979)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) close TASK-0182 and TASK-0184 - ([adee2aa](https://github.com/valycorp/valycheck/commit/adee2aa50ded47263554762e954c9aafee2f58a6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 14 - ([20d2126](https://github.com/valycorp/valycheck/commit/20d2126f86da313276c3637e5b08c467dd634e79)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 15 - ([3a0ab74](https://github.com/valycorp/valycheck/commit/3a0ab74649964dc0e9a95a353f3a67610841eade)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage waves 14-15 and split the ops half out of TASK-0008.05 - ([1b973f4](https://github.com/valycorp/valycheck/commit/1b973f4300c821f2644e2cb6ebdb4fe5bb935d87)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 11 - ([8890ba7](https://github.com/valycorp/valycheck/commit/8890ba747bfd23398e515588a6a2a42523ff49ef)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 13 - ([f0c1bd0](https://github.com/valycorp/valycheck/commit/f0c1bd0661501b80d81a14eebadf92da49396408)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 12 - ([2424745](https://github.com/valycorp/valycheck/commit/2424745ad2f9fdf3b749bd376eeb975eeb55cbfd)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) triage follow-ups into waves 11-13 - ([5684fc7](https://github.com/valycorp/valycheck/commit/5684fc754a1ccb267e6ad804f3645d4ba33fc6a3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close TASK-0173, CI's deb job already pings end to end - ([f337331](https://github.com/valycorp/valycheck/commit/f33733148f8e441921c1e142668c713d5f583b69)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) record the CI ping substitution and file TASK-0173 - ([8a5c8d7](https://github.com/valycorp/valycheck/commit/8a5c8d7a939c592d3ab61eb878fd566561ebeeca)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 8 - ([f338a85](https://github.com/valycorp/valycheck/commit/f338a85fca86afeab6ba7401e34b01b255024421)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 5 - ([3390e43](https://github.com/valycorp/valycheck/commit/3390e4352254a9f0090485214b9d5b3cb1c0a341)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 3 - ([4649444](https://github.com/valycorp/valycheck/commit/4649444e998716f83250510537eeffafbf0a7ce6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 1 - ([ced2849](https://github.com/valycorp/valycheck/commit/ced2849e149898c2c9447bae7fc2c4bdf05677d1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 7 - ([eccd3f4](https://github.com/valycorp/valycheck/commit/eccd3f4558c3523c3667d64729ae07a65b2d56f8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 10 - ([5557fb8](https://github.com/valycorp/valycheck/commit/5557fb8cb937a60f98e0c45a70e4994649b3f606)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 2 - ([182554a](https://github.com/valycorp/valycheck/commit/182554a50486ede447542a22152ef64c82c21bd4)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 6 - ([88b2389](https://github.com/valycorp/valycheck/commit/88b23894485fa952b0e5b4de66fbd883429736b8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 9 - ([1186167](https://github.com/valycorp/valycheck/commit/1186167c7d03858bb6e67f38f8ed1acf1e829e61)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 0 - ([a56b890](https://github.com/valycorp/valycheck/commit/a56b890da84c8f3369474d6ad52cbb3d4ab3e0a2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close code-review wave 4 - ([ed27f24](https://github.com/valycorp/valycheck/commit/ed27f24c8fa60618898b292a32737950fa006dea)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) strip trailing whitespace from TASK-0105 - ([f1d2bea](https://github.com/valycorp/valycheck/commit/f1d2bea486ea3f1c5ee4321ea195a63d3fe6d4b8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**release**) set cog's from_latest_tag and drop its foundation waiver - ([35ffe24](https://github.com/valycorp/valycheck/commit/35ffe2410573ebb44dcb560dd33fd900e1286512)) - [@rsvalerio](https://github.com/rsvalerio)
- update backlog tasks - ([c58c2f7](https://github.com/valycorp/valycheck/commit/c58c2f7faee829b2c7043b7b8cd3c6cd92282961)) - [@rsvalerio](https://github.com/rsvalerio)
- update backlog tasks - ([12a4419](https://github.com/valycorp/valycheck/commit/12a4419427c4b56286a2878ae5f05fcf0ef1f7cc)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.1.1](https://github.com/valycorp/valycheck/compare/64606bb1e9306370a62aaf4d50a81d4347515e64..v0.1.1) - 2026-12-01
#### Bug Fixes
- (**release**) define the dist profile release builds use - ([64606bb](https://github.com/valycorp/valycheck/commit/64606bb1e9306370a62aaf4d50a81d4347515e64)) - [@rsvalerio](https://github.com/rsvalerio)
#### Style
- end CHANGELOG.md with a newline - ([005d479](https://github.com/valycorp/valycheck/commit/005d47927d3c5e41aa1e09e7e8031c83fecda190)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

## [v0.1.0](https://github.com/valycorp/valycheck/compare/398f9fa6bebb2558ba88758abfbe2d383ce324b8..v0.1.0) - 2026-12-01
#### Features
- (**auth**) regenerate TOTP recovery codes without turning TOTP off - ([1a52c3b](https://github.com/valycorp/valycheck/commit/1a52c3b6833764b6171b60f3c790ff85d10b7a35)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) accept mqtts:// in the MQTT check - ([dda1e44](https://github.com/valycorp/valycheck/commit/dda1e44dcb71db3fd5bbd00940cbf97bc29f033b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) accept rediss:// in the Redis check - ([ed19c47](https://github.com/valycorp/valycheck/commit/ed19c477fe3f55bbb5f9675fb9f0dac787636760)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) optional headers on the WebSocket check - ([6573bb4](https://github.com/valycorp/valycheck/commit/6573bb4699573be9c5dac749b2fbf6d16040eb91)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) SMTP server check with STARTTLS and certificate expiry - ([0427507](https://github.com/valycorp/valycheck/commit/04275077e15fb792a369ae9a3d5fbb62b4dfdef0)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) SNMP v2c GET check with a value expectation - ([eeb1312](https://github.com/valycorp/valycheck/commit/eeb1312cfa33972583f14af218db89960db2a8ac)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) MQTT broker check - ([f7684cd](https://github.com/valycorp/valycheck/commit/f7684cd80df64c7d429953607026aa5407b0ef11)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) WebSocket check with optional send/expect - ([10664a7](https://github.com/valycorp/valycheck/commit/10664a7834a5a61bfcc761b5f0922e2f09df0dc2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) Docker container health check - ([fdd659d](https://github.com/valycorp/valycheck/commit/fdd659df0e6dcd675aa8186aaaf6ce9cc735cde3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) Postgres, MySQL and Redis checks - ([8e29fd5](https://github.com/valycorp/valycheck/commit/8e29fd54e49dcdf31b5bbf8437d51316e1454146)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) HTTP check with assertions and TLS expiry - ([3abdd04](https://github.com/valycorp/valycheck/commit/3abdd047ec98beaf8b1fd4252fdd8b9d1786cf13)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) add ICMP ping check - ([7dd28c8](https://github.com/valycorp/valycheck/commit/7dd28c835635d97f2cc377f1245f0fdc0bef30dd)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) add checks::run dispatch with TCP and DNS checks - ([d75ea6b](https://github.com/valycorp/valycheck/commit/d75ea6bcb3996948e7b470fcae5679f2f78cf5e0)) - [@rsvalerio](https://github.com/rsvalerio)
- (**config**) clap settings, valycheck.toml loading and reload diff - ([c9d9fb3](https://github.com/valycorp/valycheck/commit/c9d9fb38140e2b7230164558e1ae142bb143efd8)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) opt-in badges flag on monitors - ([1bf69f4](https://github.com/valycorp/valycheck/commit/1bf69f45c3ed3af5613e0f1f4318987783240833)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) add rollup maths with mergeable latency histogram - ([d6f6973](https://github.com/valycorp/valycheck/commit/d6f697308692b8c689bb9e16254c84631eece5e4)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) evaluate HTTP assertions with stable failure reasons - ([6deccd3](https://github.com/valycorp/valycheck/commit/6deccd38567fa7d9be170fd3c48d06804e083717)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) add step health state machine with property tests - ([5ad72c5](https://github.com/valycorp/valycheck/commit/5ad72c57eb3f71f4025a3d765ed1d9cb3d993123)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) add domain types with serde for valycheck.toml - ([212164e](https://github.com/valycorp/valycheck/commit/212164e42b68afe1fe412e9406587d08c6530544)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) maintenance windows that mute the alerts they cover - ([5b08840](https://github.com/valycorp/valycheck/commit/5b08840355a953710b8e20a9d0a112699b6307b1)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) email receiver over SMTP with lettre - ([73fc1b6](https://github.com/valycorp/valycheck/commit/73fc1b6fd1aa92c0580a69466f93991f6e386afa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) webhook and Alertmanager receivers - ([20dcae9](https://github.com/valycorp/valycheck/commit/20dcae9b3cee011455edbafc1a8a3d75fb8d320f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) minijinja templates with defaults per receiver kind - ([500c79a](https://github.com/valycorp/valycheck/commit/500c79a81485e85f4ffe8a0c9127b195570088c2)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) dispatch alerts with grouping, repeat and persistence - ([1d0324f](https://github.com/valycorp/valycheck/commit/1d0324f376643a053397b22246b5424fe2ba2ec6)) - [@rsvalerio](https://github.com/rsvalerio)
- (**notify**) alert model, route tree and receiver config - ([8e1faba](https://github.com/valycorp/valycheck/commit/8e1faba29629271c4549bf94924cd2c932a3e0fa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**push**) /push/{token} endpoint and push grace timer - ([085aaf4](https://github.com/valycorp/valycheck/commit/085aaf44c8eae1ba534cf3f8827dd76205105d12)) - [@rsvalerio](https://github.com/rsvalerio)
- (**release**) release Linux binaries, a service .deb and a GHCR image through forge - ([0dc341b](https://github.com/valycorp/valycheck/commit/0dc341b3b6742c7ef0c166f313cfd10949f00125)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) supervise one task per monitor - ([fcd0125](https://github.com/valycorp/valycheck/commit/fcd01258fad65345c3e878a2ff5cda0c6d74c080)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) merge feat/api-tokens and port TOTP and API tokens to Postgres - ([34b2a8d](https://github.com/valycorp/valycheck/commit/34b2a8d2540f1601324fcc6ce11b1fed75339165)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) optional Postgres backend beside SQLite - ([e617ba3](https://github.com/valycorp/valycheck/commit/e617ba348f621ecfd52aaad223ff8d2bfac376ab)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) store hashed, scoped API tokens - ([7100ac4](https://github.com/valycorp/valycheck/commit/7100ac4470e6fbfe6f04da20273cb37047baf68f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) store the admin's TOTP key and hashed recovery codes - ([98f1fb7](https://github.com/valycorp/valycheck/commit/98f1fb71e0923aae848674829b9d5f0c161b284c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) rollup and retention jobs - ([00127ca](https://github.com/valycorp/valycheck/commit/00127ca4cc9d3936b36f9c1977fd6a61413f50b9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**store**) add SQLite schema, migrations and repositories - ([9e31e2d](https://github.com/valycorp/valycheck/commit/9e31e2d7844707dedfbdb42bc36b70a669f0ab93)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) API tokens and a read-only JSON API - ([77a290c](https://github.com/valycorp/valycheck/commit/77a290cb0654d6f69db8a14d6c44a728793bd22d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) optional TOTP second factor for the admin - ([3ceeae0](https://github.com/valycorp/valycheck/commit/3ceeae0295743a6990d63dfb018deb46ba79f2f9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) public SVG badges for status, uptime and response time - ([0b81687](https://github.com/valycorp/valycheck/commit/0b81687e1b24be5d8590bcc49e7c0557f89d8626)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) filter, group and roll up monitors by label on the list page - ([c76d095](https://github.com/valycorp/valycheck/commit/c76d09544d2d078c108904e0c05ee2d1fc55509e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) alerts page, receivers page and test sends - ([1414ad6](https://github.com/valycorp/valycheck/commit/1414ad6c558b9bc089a8f855c98b889cf66e9c13)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) monitor detail page with beats, uptime bars and sparkline - ([c02cf92](https://github.com/valycorp/valycheck/commit/c02cf92dfede57078ed152fdd51272ed45da3c6c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) public status pages selected by label matchers - ([8b8b82e](https://github.com/valycorp/valycheck/commit/8b8b82e8eb7b7f552540f3ad2bf410a803cdaca5)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) add, edit, pause, resume and delete monitors - ([610cf39](https://github.com/valycorp/valycheck/commit/610cf3971efcc0eb768a22dba184b2e00c44b297)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) /metrics and /metrics/monitors Prometheus endpoints - ([994edb0](https://github.com/valycorp/valycheck/commit/994edb034060086fabf771c367af8c92f45d7b0c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) monitor list with live rows over SSE - ([3a236f7](https://github.com/valycorp/valycheck/commit/3a236f7e0591a298088bef6b145210728941eb9d)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) single-admin auth, sessions and CSRF - ([e63d5a7](https://github.com/valycorp/valycheck/commit/e63d5a7342a7644a6bfcba1043b1cd7908cebb20)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) server-rendered SVG uptime bars and response-time sparkline - ([ca542bd](https://github.com/valycorp/valycheck/commit/ca542bd2065e7826607b8d90478658b725e1a780)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) add maud layout, error pages and embedded assets with htmx - ([a6bf8cf](https://github.com/valycorp/valycheck/commit/a6bf8cfd4cac24b56572f45e38cf79ad21cd02c9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) add axum server skeleton with graceful shutdown - ([0da6e1c](https://github.com/valycorp/valycheck/commit/0da6e1c281fc8e1a48149756ea10828155af3e07)) - [@rsvalerio](https://github.com/rsvalerio)
- select a Postgres store with VALYCHECK_DATABASE_URL - ([5701451](https://github.com/valycorp/valycheck/commit/57014514620bb4f03212c00487017b4e70d4a7a7)) - [@rsvalerio](https://github.com/rsvalerio)
- add valycheck admin disable-totp for a locked-out admin - ([c4be786](https://github.com/valycorp/valycheck/commit/c4be786f356a52bb086177def2fd8e92d9f085d6)) - [@rsvalerio](https://github.com/rsvalerio)
- put monitors in maintenance windows into Maintenance - ([1e86ca7](https://github.com/valycorp/valycheck/commit/1e86ca72ac782f8e21dd04d2f2438558f4ddd869)) - [@rsvalerio](https://github.com/rsvalerio)
- wire the alerts page into the binary - ([bc7a274](https://github.com/valycorp/valycheck/commit/bc7a27401125f943d3577acb60ba53c72acd4e77)) - [@rsvalerio](https://github.com/rsvalerio)
- wire alerting into the binary - ([ce16a3d](https://github.com/valycorp/valycheck/commit/ce16a3d93fd030c758d4a7e2d97bc2e94283fc58)) - [@rsvalerio](https://github.com/rsvalerio)
- Docker image with healthcheck and CI build - ([d8b589f](https://github.com/valycorp/valycheck/commit/d8b589f6c4664ee1c02f7b9d1f96846bf021991d)) - [@rsvalerio](https://github.com/rsvalerio)
- backups via SQLite VACUUM INTO - ([99f65ef](https://github.com/valycorp/valycheck/commit/99f65ef8091ea254a3c66fce3323a3a70ba873a9)) - [@rsvalerio](https://github.com/rsvalerio)
- wire the binary and add per-kind end-to-end tests - ([43eef69](https://github.com/valycorp/valycheck/commit/43eef69ea659ebcf7f3d175cbe264d2fe18f0ea7)) - [@rsvalerio](https://github.com/rsvalerio)
#### Bug Fixes
- (**api**) answer JSON 404 and 405 for unknown /api/ paths and methods - ([1630c3c](https://github.com/valycorp/valycheck/commit/1630c3c563154eceda13724359241962fbc1785f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**auth**) turn TOTP off only for the key the code was checked against - ([14f060a](https://github.com/valycorp/valycheck/commit/14f060a8eb529eace934afd4e2653dd726577178)) - [@rsvalerio](https://github.com/rsvalerio)
- (**auth**) address CodeRabbit review (round 1) - ([49fc54d](https://github.com/valycorp/valycheck/commit/49fc54d3c626ea7a9e30da66a96d89d20d354879)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) hide HTTP check header values and the URL password in Debug - ([1a73119](https://github.com/valycorp/valycheck/commit/1a731199de5ed67b537f053665c90636638faf4e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) send an address literal in SMTP EHLO and keep the expiry test off the clock - ([05a8b29](https://github.com/valycorp/valycheck/commit/05a8b292aa3f0ae31744acd79dd891cf70caf214)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) tighten SMTP reply handling (CodeRabbit round 2) - ([1cb87e4](https://github.com/valycorp/valycheck/commit/1cb87e411ac24dfa441e049e3e9076a03c1567cf)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 1) - ([6459596](https://github.com/valycorp/valycheck/commit/6459596a67473430bbc045301c038ab8db78eb7f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 1) - ([2d95d94](https://github.com/valycorp/valycheck/commit/2d95d94d52b5ae93a4831ad4fa14f1b0459bae67)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) do not wait for the SMTP QUIT reply (CodeRabbit round 1) - ([d6de9f9](https://github.com/valycorp/valycheck/commit/d6de9f9f018d6539035c6ee8d897552dbcb053f5)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 1) - ([bb3042b](https://github.com/valycorp/valycheck/commit/bb3042bf06de362f1ce3728fd9d3e67ce57a836e)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 5) - ([9870ad4](https://github.com/valycorp/valycheck/commit/9870ad4816f02e7121bfe5b4be21db9b7101d88f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 2) - ([c00e055](https://github.com/valycorp/valycheck/commit/c00e0558a03d9bd1d9837ea9c78a448426c880ff)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) address CodeRabbit review (round 1) - ([83e0d80](https://github.com/valycorp/valycheck/commit/83e0d80eab5ae347c99a7d72bb0a6751ad19bb7c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**ci**) pin ops in mise.toml for forge rust-ci, skip sccache in release.yml, read the state dir as root - ([7c59872](https://github.com/valycorp/valycheck/commit/7c59872f4cfb37b1c4f595eae9eaa0afe4af0a7c)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 7) - ([0268502](https://github.com/valycorp/valycheck/commit/02685029046c56311456631f952428ffcd66ea07)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 6) - ([32c2cdb](https://github.com/valycorp/valycheck/commit/32c2cdb4b5b481ada9917adcfa664a485584a31f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 3) - ([5506018](https://github.com/valycorp/valycheck/commit/550601825ab8ee6c4702c35cd19c2462055815ad)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 2) - ([1812191](https://github.com/valycorp/valycheck/commit/18121918f9d0321175d9b1973b291a11f7616a21)) - [@rsvalerio](https://github.com/rsvalerio)
- (**core**) address CodeRabbit review (round 1) - ([01ff9f0](https://github.com/valycorp/valycheck/commit/01ff9f02b40e26a5f75a7ecbb01de2e7ceef942b)) - [@rsvalerio](https://github.com/rsvalerio)
- (**release**) bump without the sccache wrapper - ([c5515f5](https://github.com/valycorp/valycheck/commit/c5515f5f0397f9a7f376d8a1424408cf487990c3)) - [@rsvalerio](https://github.com/rsvalerio)
- (**scheduler**) keep history when a monitor leaves valycheck.toml - ([649a54a](https://github.com/valycorp/valycheck/commit/649a54a6d6e7fe66404ebc6f43372d79901f673f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**tokens**) never reuse revoked ids, keep last use monotonic, show a new token without a second read - ([c93bba9](https://github.com/valycorp/valycheck/commit/c93bba9cbd3c9cd18aa517ea15c2455c9e8f5776)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) address CodeRabbit review (round 1) - ([19508be](https://github.com/valycorp/valycheck/commit/19508be06de94701509f30f1f1fb390ea16e989f)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) address CodeRabbit review (round 1) - ([32ed064](https://github.com/valycorp/valycheck/commit/32ed064bee4f6e27e8e8b428ae84928ce461ee46)) - [@rsvalerio](https://github.com/rsvalerio)
- refuse scheduled backups with Postgres under --check-config too - ([c8a41d6](https://github.com/valycorp/valycheck/commit/c8a41d684d2da3b7be32b5c9271f20ba85fb2a5b)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 1) - ([488288d](https://github.com/valycorp/valycheck/commit/488288d41f4e3487b8674a5de3d297014bafddee)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 1) - ([451d08c](https://github.com/valycorp/valycheck/commit/451d08c341f1e16b6a0aeaae44267aac92229354)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 1) - ([1b9f097](https://github.com/valycorp/valycheck/commit/1b9f0972fbcc92fa3dea955dd02fe1718913a93c)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 4) - ([b1760c9](https://github.com/valycorp/valycheck/commit/b1760c9917b38ac41cfde50b7c83408dc9c3ccf4)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 3) - ([5311df3](https://github.com/valycorp/valycheck/commit/5311df3154652dfb4fdaaf99ea7571e7b03f4a64)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 2) - ([27677c5](https://github.com/valycorp/valycheck/commit/27677c538071cf165e8d1b210e97355d04ac0840)) - [@rsvalerio](https://github.com/rsvalerio)
- address CodeRabbit review (round 1) - ([f8a858c](https://github.com/valycorp/valycheck/commit/f8a858c83c5d49575858f9da26c1ead574e07777)) - [@rsvalerio](https://github.com/rsvalerio)
#### Documentation
- document installing from apt, ghcr.io and releases, and how releases are cut - ([e10807d](https://github.com/valycorp/valycheck/commit/e10807d7c0d62ef3e42e99e8d3fa3c3dcf25499b)) - [@rsvalerio](https://github.com/rsvalerio)
- update status and handoff after the phase 7 work; close TASK-0055 - ([d1d44d5](https://github.com/valycorp/valycheck/commit/d1d44d5bbd684c827cad2beaeef734956e9db95e)) - [@rsvalerio](https://github.com/rsvalerio)
- document the Postgres store and record its decisions - ([c8ec0c9](https://github.com/valycorp/valycheck/commit/c8ec0c964d4bb3fab2f1aaa895923804bf0bae04)) - [@rsvalerio](https://github.com/rsvalerio)
- document API tokens and close TASK-0058 - ([25462af](https://github.com/valycorp/valycheck/commit/25462afd5d9d819e26857ab2a872187cd7c5b6b2)) - [@rsvalerio](https://github.com/rsvalerio)
- record the TOTP decisions and close TASK-0057 - ([cdc58c6](https://github.com/valycorp/valycheck/commit/cdc58c64f2ab150ba66bd3dc7aed36538262c5e8)) - [@rsvalerio](https://github.com/rsvalerio)
- record the rediss:// decision and close TASK-0060 - ([8854e39](https://github.com/valycorp/valycheck/commit/8854e39691d3333d1012e79e568634624e75ca36)) - [@rsvalerio](https://github.com/rsvalerio)
- record the WebSocket headers decision and close TASK-0061 - ([f2bae42](https://github.com/valycorp/valycheck/commit/f2bae4270fbf31c324ad3a2245b1e3a91b5ed81a)) - [@rsvalerio](https://github.com/rsvalerio)
- record the SMTP check decision and close TASK-0046 - ([f1fd812](https://github.com/valycorp/valycheck/commit/f1fd81259ed451adcdf7423aa7a274ada6489324)) - [@rsvalerio](https://github.com/rsvalerio)
- record the SNMP check decision and close TASK-0047 - ([55be8b8](https://github.com/valycorp/valycheck/commit/55be8b8e3b84170dd28ac6240a56888deb6a20c1)) - [@rsvalerio](https://github.com/rsvalerio)
- record the MQTT check decision and close TASK-0044 - ([2d4d1c1](https://github.com/valycorp/valycheck/commit/2d4d1c1a2500f694c307f9fe71e5d59b79a20f64)) - [@rsvalerio](https://github.com/rsvalerio)
- record the WebSocket check decision and close TASK-0045 - ([82dc251](https://github.com/valycorp/valycheck/commit/82dc251d21fd622921c6157918f544ff441687c4)) - [@rsvalerio](https://github.com/rsvalerio)
- refresh the plan handoff to the current state - ([e7aab59](https://github.com/valycorp/valycheck/commit/e7aab5980bb360dd21a4c4cd2e7dc665c7387843)) - [@rsvalerio](https://github.com/rsvalerio)
- record the maintenance windows decision and close TASK-0050 - ([17f2b95](https://github.com/valycorp/valycheck/commit/17f2b95b5ad5769800f5cc83a359447f971616cf)) - [@rsvalerio](https://github.com/rsvalerio)
- record the badges decision and close TASK-0049 - ([089bb47](https://github.com/valycorp/valycheck/commit/089bb47143ff2f89a0ee6af5b3c093fe6b5ecc06)) - [@rsvalerio](https://github.com/rsvalerio)
- record the database checks decision and close TASK-0042 - ([4c39260](https://github.com/valycorp/valycheck/commit/4c39260fdf8d5674623ad139b13725b46d86cdc6)) - [@rsvalerio](https://github.com/rsvalerio)
- record the label filter and grouping decision, close TASK-0051 - ([9a774a3](https://github.com/valycorp/valycheck/commit/9a774a3fad563078c8842ad2dab74606ea623498)) - [@rsvalerio](https://github.com/rsvalerio)
- add licence, README, AGENTS.md and CLAUDE.md - ([3e2ff68](https://github.com/valycorp/valycheck/commit/3e2ff6835ce2e13b3dc5518adbf1a743ce33324b)) - [@rsvalerio](https://github.com/rsvalerio)
- align plan with backlog and file phase tasks - ([4fcb70a](https://github.com/valycorp/valycheck/commit/4fcb70afb028b58a7704d14a5a0d7619f927a759)) - [@rsvalerio](https://github.com/rsvalerio)
#### Tests
- (**checks**) address CodeRabbit review (round 8) - ([2e36868](https://github.com/valycorp/valycheck/commit/2e368682b74c2038caf5ed987108608c8d53f4e7)) - [@rsvalerio](https://github.com/rsvalerio)
- (**e2e**) dashboard smoke test through setup, login and monitor lifecycle - ([cf8a6f9](https://github.com/valycorp/valycheck/commit/cf8a6f9dae37b5b057f4665768a1e5e332d76a08)) - [@rsvalerio](https://github.com/rsvalerio)
- (**web**) pin the detail page test's beats to one 15-minute bar - ([d18e367](https://github.com/valycorp/valycheck/commit/d18e367b5e193335671623d0f73dc843e9bd80b1)) - [@rsvalerio](https://github.com/rsvalerio)
#### Build system
- (**tooling**) add lint, dependency and ops gate configs - ([6ebe4a1](https://github.com/valycorp/valycheck/commit/6ebe4a100db818c080f2ac9f81c4779c7a169a0d)) - [@rsvalerio](https://github.com/rsvalerio)
#### Continuous Integration
- run ops verify and ops qa on pull requests and main - ([be729df](https://github.com/valycorp/valycheck/commit/be729df896eed6809f5fd1cb098f4619b722eb42)) - [@rsvalerio](https://github.com/rsvalerio)
#### Refactoring
- (**checks**) move the SMTP check's TLS setup to a shared tls module - ([e4b9fab](https://github.com/valycorp/valycheck/commit/e4b9fab33cbe8af8ce646164190633011845cece)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) move the SMTP check's TLS plumbing to a shared module - ([0f66aff](https://github.com/valycorp/valycheck/commit/0f66aff28592b032ad54d44004183fd123119d30)) - [@rsvalerio](https://github.com/rsvalerio)
- (**checks**) always apply the check timeout as statement_timeout - ([a808f8e](https://github.com/valycorp/valycheck/commit/a808f8e3dfef3d37f0461deb915acedef15f188c)) - [@rsvalerio](https://github.com/rsvalerio)
#### Miscellaneous Chores
- (**backlog**) file the phase 7 follow-ups and the forge release pipeline task - ([08054c2](https://github.com/valycorp/valycheck/commit/08054c21424638dfed0b1b4f6bef7eae444c0040)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) split TASK-0055, add TLS and header follow-ups, park TASK-0054 - ([b25b6e0](https://github.com/valycorp/valycheck/commit/b25b6e0a751ecfff9f64f33217c68f2868919072)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) close the phase 4 and phase 6 parent tasks - ([8b7cf64](https://github.com/valycorp/valycheck/commit/8b7cf64047c8f9f13ce12d42a37bdef6f06cca19)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) note open-alert reconciliation for maintenance and pause - ([41a3583](https://github.com/valycorp/valycheck/commit/41a358359ec6cbb404281216cc7dc6013f437993)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) add handoff notes from the phase-1 PRs - ([6f20ec0](https://github.com/valycorp/valycheck/commit/6f20ec05bdc0f177449b06680ecf4bcede35be9a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) mark TASK-0029 done - ([2c4a6c0](https://github.com/valycorp/valycheck/commit/2c4a6c03e6ebd13f61e5b03c8751a68e6fb7636a)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) mark TASK-0013 done - ([a16eca7](https://github.com/valycorp/valycheck/commit/a16eca7811c9bd62521a81f564dbcaeafa7f9fbb)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) mark TASK-0011 and TASK-0012 done - ([34e79dc](https://github.com/valycorp/valycheck/commit/34e79dc8bcb487f33cee3b97ff366c14a19d5503)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) mark TASK-0024 done - ([8810139](https://github.com/valycorp/valycheck/commit/8810139e1c6b055c532cb04f148379e2051e0b06)) - [@rsvalerio](https://github.com/rsvalerio)
- (**backlog**) mark TASK-0009 and TASK-0010 done - ([22f5ccc](https://github.com/valycorp/valycheck/commit/22f5ccc84841b7ea9f9dfa9fd36188e8dbac98fa)) - [@rsvalerio](https://github.com/rsvalerio)
- (**deps**) update yanked sha2 0.11.2 to 0.11.3 - ([136741c](https://github.com/valycorp/valycheck/commit/136741cdb3c7998f81ca73fb66c78c0c704991b9)) - [@rsvalerio](https://github.com/rsvalerio)
- (**workspace**) scaffold cargo workspace with empty crates - ([ac7a7e1](https://github.com/valycorp/valycheck/commit/ac7a7e1421960b98c288cea00c3a9db190cabd0a)) - [@rsvalerio](https://github.com/rsvalerio)
- refresh the README and test TLS checks off the clock - ([6739f53](https://github.com/valycorp/valycheck/commit/6739f53f52b5d736d1c098165e11bcfcbe73f66e)) - [@rsvalerio](https://github.com/rsvalerio)
- initial commit - ([398f9fa](https://github.com/valycorp/valycheck/commit/398f9fa6bebb2558ba88758abfbe2d383ce324b8)) - [@rsvalerio](https://github.com/rsvalerio)

- - -

Changelog generated by [cocogitto](https://github.com/cocogitto/cocogitto).

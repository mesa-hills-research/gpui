# Mobile

`mhr-gpui-mobile` implements GPUI's window, input, text system, dispatcher, and display for iOS and
Android. The crate in `crates/gpui_mobile` also includes an example app. Its `packages` modules
include `camera`, `location`, and `notifications`.

The code comes from [longbridge/gpui-mobile](https://github.com/longbridge/gpui-mobile). GPUI Kit
forked it from [itsbalamurali/gpui-mobile](https://github.com/itsbalamurali/gpui-mobile).

| | iOS | Android |
|---|---|---|
| Renderer | wgpu on Metal | wgpu on Vulkan with a GLES fallback |
| Text | CoreText through font-kit | cosmic-text and swash |
| Host | UIKit, embeddable in a Swift app | `NativeActivity` or `GpuiInputActivity` |
| Minimum (upstream's README) | iOS 13 | API 26, tested on arm64 |

Upstream's README describes the platform as experimental. Support for IME composition,
accessibility, and app lifecycle hooks is incomplete. GPUI Kit's mobile guide explains how to run
the app in the iOS simulator and reports testing one AI chat screen on Android.

## Status

On the original gpui-pre 0.3.8 snapshot,
`cargo check -p mhr-gpui-mobile --all-targets --target <target>` passed for `aarch64-linux-android`,
`x86_64-linux-android`, `aarch64-apple-ios`, and `aarch64-apple-ios-sim`. The unit tests pass on
Linux. Two doctests lack imports and fail to compile here and upstream.

Through commit `f98b12a`, the example app's `.so` built and linked with NDK r29 for both Android
targets. The example still depends on GPUI Kit 0.7.1 and no longer builds with this workspace's
GPUI. On Linux the example also fails to type-check for iOS. `ring` and `aws-lc-sys` need the
iOS SDK to compile C. With libc 0.2.190, `backtrace` also fails to compile (see below).

The target checks still need to run against `mhr-gpui` 0.2.1. Building an APK, running on a
device or emulator, and testing on a Mac also remain to be done.

## Android

To type-check the crate, install the Rust target (`rustup target add aarch64-linux-android`).
The example also needs the NDK because `ring` and `aws-lc-sys` compile C for the target. Point
Cargo at the NDK's clang in `.cargo/config.toml` or with `--config`:

```toml
[target.aarch64-linux-android]
linker = "<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang"

[env]
CC_aarch64_linux_android = "<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang"
AR_aarch64_linux_android = "<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"
```

```sh
cargo build --lib --target aarch64-linux-android \
  --manifest-path crates/gpui_mobile/example/Cargo.toml
```

To build an APK, run `example/build.sh android`. The script also needs cargo-ndk, the Android
SDK, and JDK 17. See the crate's [README](../crates/gpui_mobile/README.md) for details.

The example has its own workspace to keep its release profile. Its `gpui-kit` 0.7.1 dependency
from crates.io uses `gpui-pre` 0.3.8. Those GPUI types are incompatible with `mhr-gpui` 0.2.1,
and `[patch.crates-io]` can't rename a crate.

The example needs to switch to `mhr-gpui-kit`. Version 0.8.5 pins `mhr-gpui` 0.2.1. The example
hasn't been built against the 0.8 API yet. Changing the dependency to
`gpui-kit = { package = "mhr-gpui-kit", version = "=0.8.5", ... }` alone still gives you two
copies of `mhr-gpui` (one from this workspace and one from crates.io). To keep just one copy,
use `[patch.crates-io]` to point every `mhr-` crate in this workspace at the same checkout. See
[Using the fork](using.md#from-git-or-a-local-checkout).

## iOS

Building and running the app requires a Mac with Xcode. The example also needs XcodeGen. You can
type-check the crate for iOS on Linux to catch breaking changes to GPUI's API.

libc 0.2.190 declared `_dyld_image_count` and related functions only on macOS.
`backtrace` 0.3.76 calls them on iOS too, so it failed to compile when a fresh lock file selected
that libc version. libc 0.2.191 restored the declarations on iOS. This workspace's lock file uses
libc 0.2.186. If your app is locked to 0.2.190, update to 0.2.191 or pin an earlier version:

```sh
cargo update -p libc --precise 0.2.189
```

## Changes merged upstream

- [#24](https://github.com/longbridge/gpui-mobile/pull/24) uses the Android system clipboard and
  tears down only the surface specified by a destroy event.
- [#25](https://github.com/longbridge/gpui-mobile/pull/25) exposes GPUI's accessibility tree to
  TalkBack on Android.

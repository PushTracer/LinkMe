# LinkMe · 2.0.0-alpha.3

**先核对，再分享，随时停止。** 在一台电脑上打开两个 LinkMe 窗口，就能体验邀请、核对、分享和临时标注。默认双窗模式通过本机 QUIC 传送合成图块；独立的只读窗口模式使用 WebRTC，须明确选择、预览并再次确认才会分享。

桌面端为 alpha.3，Android 为 alpha.2 离线预演。**此版本不能连接另一台设备，不是远程控制正式版。**

| 入口 | 可以做什么 | 限制 |
| --- | --- | --- |
| Windows / Linux · 只读窗口 | 由桌面程序打开临时本机入口，双方确认、预览、只读视频、临时标记、会话文字 | 仅本机浏览器窗口；不允许整个显示器，不请求摄像头或麦克风 |
| Windows / Linux · 双窗口 | 一次性邀请、双方核对、动态测试图、临时标记、暂停、撤销 | 仅本机回环；没有屏幕捕获、设备操作或远程命令 |
| Windows / Linux · 单窗预演 | 用一个窗口演练双方操作，查看本机往返时间 | 往返时间不是公网或中国区域测速 |
| Android 手机 / 平板 | 中英文 Compose 布局、合成图触控标记、共用 Rust 授权时限、离开前台撤销 | 仅 arm64 离线预演，未申请网络权限 |

## 试一次双窗口协作

需要近期稳定版 Rust、Cargo、系统编译工具和图形环境。Linux 需要桌面图形库以及可用的中文字体；找不到支持的中文字体时默认使用英文。

```sh
# 在两个终端各运行一次，或在构建后将同一个程序打开两次
cargo run --locked -p linkme-attended
```

1. 在第一扇窗口点「创建一次性邀请」，复制邀请。两分钟内到第二扇窗口粘贴，点「请求加入」。不要转发或截图。手动复制会写入系统剪贴板，系统可能保留历史；应用不会替你清空。
2. 第一扇窗口点「接受本次请求」。核对两边显示的 8 位数字。不同则断开；相同才分别确认。只确认一边，任何一方都看不到图像。
3. 分享者点「开始展示合成图」。观看者点图中的位置，两边会看到短暂的圆形标记。它没有移动或点击另一扇窗口的系统鼠标。
4. 分享者按 Esc 停止展示，图像与标注消失。重新开始不会延长授权。任一方点「结束会话」即撤销，不能用旧邀请恢复。

没有账号、固定连接密码或服务器配置。双窗演示只用于本机，不能用于验证他人的真实身份。

## 试用只读窗口

1. 点击桌面应用首页的「试用只读窗口共享」，再点「在浏览器打开一扇窗口」两次。在同一台电脑的新窗口或标签页中分别选择创建和加入，不要把本机地址发给别人。
2. 同意建立连接并核对两边显示的安全码。若不一致就结束。**先试「预览测试画面」**：只有分享者看到它，取消预览后另一端仍无画面。点击确认后，两边才播放动态图，可以发送文字或点图标记。
3. 如要试用真实窗口，必须主动点击「选择窗口预览」，使用浏览器的系统选择器选择一个无敏感内容的窗口或标签页。浏览器已在本地采集时，预览还没发送。核对画面后再点「确认分享这个窗口」，也可取消。未确认的预览在 30 秒后自动关闭。浏览器不支持时请使用测试画面。
4. 点击「停止共享」、按 Esc 或使用系统停止共享控件。重新分享必须重新选择并确认。任一方结束即关闭这次会话。回到桌面程序关闭入口，或退出程序，临时本机服务随之停止。

页面资源已内嵌，不需要安装 Node 服务或另行部署。该模式需要支持 WebRTC 的现代浏览器；没有可用的本地 ICE 路径时应停止会话。手动复制的邀请码可能保留在系统剪贴板历史，显示名称不是已经验证的身份。

## 无界面检查

```sh
cargo run --locked -p linkme-attended -- --pair-check
cargo run --locked -p linkme-attended -- --self-check
```

第一条运行两个本机端点，检查加入、确认、画面、标注、暂停、恢复和撤销，成功输出 `PAIRED_LOCAL_OK`。第二条独立校验 32 个 4 KiB 图块及回执，成功输出 `LOCAL_QUIC_OK` 和往返时间。失败均返回非零退出码。Windows 图形程序可通过等待进程结束、将标准输出重定向到文件来查看结果。

## 开发与检查

```sh
# Rust 测试及静态检查
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings

# 浏览器媒体策略单测（仅开发者测试需要 Node 22+）
node --test apps/window/test/capture.test.mjs

# Linux + JDK 17：包含真实的 Java → Rust JNI 冒烟测试
python3 tools/verify.py --jni

# Linux x86_64 构建 Android 预演包
rustup target add aarch64-linux-android
python3 tools/build_android.py
```

Android 需要 JDK 17、Gradle 8.9、Android SDK 35、Build Tools 35.0.0、NDK 26.3.11579264，并设置 `ANDROID_HOME`。可用 `--gradle` 指定 Gradle 路径，`--cn-mirror` 显式选择公开 Maven 镜像；依赖已缓存时两条 Python 命令均可加 `--offline`。构建脚本会检查包名、签名、APK 内容及系统权限，不会安装到设备。调试包位于 `apps/android/attended/build/outputs/apk/debug/attended-debug.apk`。

要验证对前一份调试包的升级条件，请保留同一套项目专用调试构建目录，并向 Android 构建命令添加 `--previous-apk <上一份调试包路径>`。可使用环境变量 `LINKME_PREVIEW_HOME` 指向独立的预演调试目录，不得放入正式签名或提交该目录。脚本核对应用 ID、签名证书和递增版本号，不会自动安装；静态核对不代表在设备上升级成功。

## 桌面便携版回退

[离线升级与回退](docs/upgrades.md) 支持在独立目录核对和选择两份已验证的 Windows 或 Linux 构建。只返回路径，不下载、不自动执行。需要独立可信的校验值，不能代替正式签名和系统安装。

## 代码结构

- [linkme-session](crates/linkme-session/src/lib.rs)：授权与撤销的纯状态机；不执行网络、设备或文件操作。
- [linkme-local](crates/linkme-local/src/lib.rs)：本机自检和[双窗口会话](crates/linkme-local/src/pair/mod.rs)，没有通用转发入口。
- [内置本机入口](crates/linkme-window/src/lib.rs) · [窗口界面](apps/window/client/index.html)：受授权状态约束的临时信令和浏览器端只读视频。
- [桌面入口](apps/attended/src/main.rs) · [Android 入口](apps/android/attended/src/main/java/com/linkme/attended/MainActivity.kt)
- [安全与架构](docs/architecture.md) · [验收计划](docs/verification.md) · [迭代证据](docs/acceptance.md) · [来源与使用边界](NOTICE.md)

不包含旧部署配置、旧项目历史、私有签名、原有终端/设备输入/文件处理模块或后台服务。请勿把回环自检结果作为跨网络可用性承诺。

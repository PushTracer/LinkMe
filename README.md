# LinkMe · 2.0.0-alpha.1

**有人在场的协助，从可随时撤销的授权开始。**

这是 LinkMe 的独立工程预览。桌面端可以在同一台电脑上走完双方授权流程，并用两个真实的本机 QUIC 端点传送和校验合成图块。Android 端复用同一份 Rust 状态转换规则，在手机或平板上离线预演。**此版本不连接另一台设备，不是可用来远程控制的正式版。**

| 入口 | 已实现 | 明确边界 |
| --- | --- | --- |
| Windows / Linux | 中文和英文界面、双角色预演、停止展示、结束、本机传输自检 | 不读取真实屏幕、剪贴板、终端或用户文件 |
| Android 手机 / 平板 | 原生 Compose 布局、Rust JNI 状态转换、应用失焦撤销 | 仅 arm64 离线演示，没有申请网络权限 |
| 共享策略 | 角色校验、定时到期、拒绝、核对失败、断链撤销、公开偏好白名单 | 双角色演示不是独立身份认证 |
| 诊断 | 对 32 个 4 KiB 合成图块逐块核对内容、顺序和回执，报告 p50 / p95 | 仅本机往返时间，不是公网或中国区域测速 |

## 先运行

安装近期稳定版 Rust（含 Cargo、rustfmt、Clippy）、系统编译工具和图形环境。Linux 需要桌面图形库以及可用的中文字体；没有中文字体时默认使用英文。

```sh
# 图形程序
cargo run --locked -p linkme-attended

# 不打开窗口，只做 TLS / QUIC 本机回环验证
cargo run --locked -p linkme-attended -- --self-check
```

成功会输出 `LOCAL_QUIC_OK`、图块数、字节数和两项微秒级往返统计；失败返回非零退出码。自检只使用系统分配的 IPv4 回环端口。**不需要配置服务器、账号、密码或公网地址。**

图形程序里选择「创建演示邀请」→「请求加入」→「接受请求」。先让任一方确认，验证此时仍不能展示；再确认另一方并点击「展示合成测试图」。按 Esc 停止展示，点击「结束会话」撤销。还可以单独尝试拒绝或核对不一致。

## 开发与检查

```sh
# Rust 测试及静态检查
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings

# Linux + JDK 17：包含真实的 Java → Rust JNI 冒烟测试
python3 tools/verify.py --jni

# Linux x86_64 构建 Android 预演包
rustup target add aarch64-linux-android
python3 tools/build_android.py
```

Android 需要 JDK 17、Gradle 8.9、Android SDK 35、Build Tools 35.0.0、NDK 26.3.11579264，并设置 `ANDROID_HOME`。可用 `--gradle` 指定 Gradle 路径，`--cn-mirror` 显式选择公开 Maven 镜像；依赖已缓存时两条 Python 命令均可加 `--offline`。构建脚本会检查包名、签名、APK 内容及系统权限，不会安装到设备。调试包位于 `apps/android/attended/build/outputs/apk/debug/attended-debug.apk`。

## 代码结构

- [linkme-session](crates/linkme-session/src/lib.rs)：授权与撤销的纯状态机；不执行网络、设备或文件操作。
- [linkme-local](crates/linkme-local/src/lib.rs)：只允许合成图块的本机回环验证，没有通用转发入口。
- [桌面入口](apps/attended/src/main.rs) · [Android 入口](apps/android/attended/src/main/java/com/linkme/attended/MainActivity.kt)
- [安全与架构](docs/architecture.md) · [验收计划](docs/verification.md) · [来源与使用边界](NOTICE.md)

不包含旧部署配置、旧项目历史、私有签名、原有终端/设备输入/文件处理模块或后台服务。请勿把回环自检结果作为跨网络可用性承诺。

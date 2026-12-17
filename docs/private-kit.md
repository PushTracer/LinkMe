# 私有桌面测试包

这些工具用于隔离的工程验收，**不是正式安装程序或发布流程**。不要公开分发测试包。正式版本还需要核验第三方许可、签名、更新渠道和完整安装/回滚行为。

## 1. 准备独立构建

使用已经审阅的干净源码版本，记录完整提交号。不要将工作树、调试符号、账户目录、配置文件、原始日志或密钥归档。未重映射的 Rust 构建可能把开发目录嵌入断言位置。下面是用户主目录下构建时的 Linux 示例；若源码、缓存或工具链位于其他私有目录，还要相应重映射并检查。

```sh
export RUSTFLAGS="--remap-path-prefix=$HOME=/linkme-builder"
cargo build --locked --release -p linkme-attended
```

在独占的本地测试目录准备一份独立副本。记录其 SHA-256，并在与目标一致的设备上运行 `--pair-check` 与 `--self-check`。构建出来的硬链接不是独立副本，不能直接作为输入。程序不生成、读取或传递发布签名密钥。

## 2. 检查和打包

```sh
python3 tools/private_kit.py pack --input "$CANDIDATE" --target linux-x64 \
  --version 2.0.0-alpha.4 --source "$SOURCE_COMMIT" --sha256 "$BINARY_SHA256" \
  --output "$UNUSED_ZIP"
python3 tools/private_kit.py verify --input "$UNUSED_ZIP" --sha256 "$ARCHIVE_SHA256"
```

Windows x64 对应 `--target windows-x64`。构建者须独立确认版本、源码提交和候选文件的对应关系。`pack` 创建全新 ZIP，不覆盖旧包；输出的 `KIT_WRITTEN` 后是最终归档摘要。接收者须从独立可信渠道获取该摘要，不能相信压缩包自身宣称的身份。`verify` 只读取结构和内容，不解压、不启动程序。

归档限制为一个与平台匹配的程序、规范化的 `manifest.json`、测试说明及来源说明，不复制构建目录。工具拒绝已知用户目录样式、当前源码根路径、宽字符用户路径、异常文件类型、重复或多余条目、散列与元数据不一致。路径检查只是额外防线，不能证明二进制完全不含敏感信息，也不能代替代码签名或可重复构建。

## 3. 选择测试版本，无需手动解压

先按 [离线升级与回退](upgrades.md) 准备一个由当前用户独占的本地空目录。停止现有会话并关闭旧程序。以下变量须来自独立可信的构建与交付记录，不能由收到的压缩包或其中的文件自行提供。归档和解压后程序的两个摘要不可互换。

```sh
# 第一次选择，必须明确指定 --first；已有选中版本时拒绝
python3 tools/private_kit.py stage --input "$OLD_KIT" --sha256 "$OLD_ARCHIVE_SHA" \
  --root "$STORE" --target linux-x64 --version 2.0.0-alpha.7 --source "$OLD_COMMIT" \
  --binary-sha256 "$OLD_BINARY_SHA" --first

# 新版除了提供自己独立的两个摘要，还要核对当前选中程序的摘要
python3 tools/private_kit.py stage --input "$NEW_KIT" --sha256 "$NEW_ARCHIVE_SHA" \
  --root "$STORE" --target linux-x64 --version 2.0.0-alpha.8 --source "$NEW_COMMIT" \
  --binary-sha256 "$NEW_BINARY_SHA" --old-sha256 "$OLD_BINARY_SHA"

# 独立检查当前文件；需要回退时再单独执行最后一行
python3 tools/preview_slots.py current --root "$STORE" --target linux-x64 --sha256 "$NEW_BINARY_SHA"
python3 tools/preview_slots.py rollback --root "$STORE" --target linux-x64 --sha256 "$OLD_BINARY_SHA"
```

Windows 使用 `python`、PowerShell 变量和 `windows-x64`，不要混用不同平台的目录。每次检查实际退出码；只在成功时查看返回的本地路径，不要把输出自动传给命令行执行。

`stage` 校验整份归档后，仍核对预先指定的目标、版本、完整提交和程序摘要。它只将已核对的程序字节写到按摘要命名的位置，不将 ZIP 内的路径交给文件系统，不调用通用解压器。核对原选择和原程序后才允许切换；二者在同一把写锁内完成。失败后按 [中断与恢复](upgrades.md#中断与恢复) 复核当前选择。请另行保留原始包内的说明与来源信息。这些操作仍然不能证明软件签名、设备安全或断电后的恢复能力。

## 4. 复现拒绝测试

```sh
python3 tools/test_private_kit.py
python3 tools/test_kit_selection.py
```

只使用不执行的合成字节，覆盖目标、路径、版本来源、额外附件、篡改、独立摘要校验、旧选择不一致、并发写入、中断和恢复。便携版手动切换见 [离线升级与回退](upgrades.md)。

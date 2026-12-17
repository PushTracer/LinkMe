# 离线验收汇总：先记录失败，再谈成功率

本工具只核对**手工整理、已经去掉身份信息**的一批观察。它不发起连接、不发现设备、不访问日志或屏幕、不申请权限，不替代任何实测。不要把原始终端输出、真实姓名、地址、时间戳、邀请码、聊天记录、截图或设备标识交给它。

一批只测同一组候选版本。事先在受控的私有测试记录中登记版本、设备授权、尝试总数、观察标准、测试范围和停止条件。按计划为每次实际尝试编号，包括建连失败和未传出画面的尝试。直接连接失败、改用其他路径又试一次是两次不同尝试，不能相互抵消。主动拒绝的用例与希望展示成功的用例分开记录。不要在公共仓库提交实地记录，少量样本即使粗分组后也可能被识别。

## 用法

以下只是假设的一次本机演练数据，用于说明字段，不是网络成绩。将 JSON 存在私有工作目录的 `batch.json` 中。完整输入为 ASCII JSON，至多 1 MiB、1000 条，字段不多不少；不接受小数、重复键、缺号或未完成的列表。

```json
{
  "schema": 1,
  "planned": 1,
  "attempts": [
    {
      "attempt": 1,
      "scope": "loopback",
      "sender": "linux",
      "viewer": "linux",
      "path": "quic",
      "source": "synthetic",
      "ip": "v4",
      "region": "none",
      "access": "none",
      "carrier": "none",
      "goal": "share",
      "stage": "connect_failed",
      "confirmed": false,
      "cleared": null,
      "frames": 0,
      "connect_ms": null,
      "first_ms": null,
      "safety": "unchecked"
    }
  ]
}
```

```sh
python3 tools/field_report.py < batch.json
python3 tools/test_field_report.py
```

Windows PowerShell 中用 `Get-Content -Raw -LiteralPath .\batch.json | python tools/field_report.py`，再查看 `$LASTEXITCODE`。上面的示例应返回 4，分母是 1，达成目标 0，收到帧的尝试 0，首帧时间没有样本。

## 字段约定

- `attempt` 从 1 连续递增。批次 `planned` 必须与条目数一致。未做的测试不能填成已做；计划未完成时不要提交整批结果。
- `scope`：`loopback` 同机、`emulator` 单台 Android 软件模拟器、`lan` 两台真实设备局域网、`cn_field` 获准的中国区域实地样本。不能把虚拟尺寸、回环或其他服务连通当作物理实网。
- `sender` 和 `viewer` 是各自计划扮演的角色：`windows`、`linux`、`android_phone`、`android_tablet`。同机与模拟器要求两者相同。模拟器限合成图；手机、平板在该组仅表示布局。
- `path`：`offline`、`quic`、`tls`、`rtc_direct`、`rtc_relay`、`rtc_unknown`。表示此次尝试的具体路径。观测不足时用 `rtc_unknown`，不能把它并入直连。这里列举的路径并不表示当前版本已支持或部署。离线不能标为实网，局域网直连不能标为中继。
- `source`：`synthetic`、`window` 或 `tab`。仅填写实际获准的测试范围。IP 协议族 `ip`：`v4`、`v6`、`unknown`，离线填 `none`。
- 实地样本按**观看端**粗分组：`region` 取 `north`、`northeast`、`east`、`central`、`south`、`southwest`、`northwest`；`access` 取 `home`、`campus`、`mobile`、`office`；`carrier` 取 `mobile`、`telecom`、`unicom`、`other`。其他三类测试的这三个字段都填 `none`。不记录具体位置、网络名或账号。
- `goal`：希望分享成功填 `share`，主动拒绝的负向用例填 `decline`。实际结束阶段 `stage`：`connect_failed`、`pairing_failed`、`declined`、`source_failed`、`no_picture`、`dropped`、`finished`。最后两类必须观察到过画面。
- `confirmed` 是是否已完成双方核对和必要的本次授权，取布尔值。`cleared` 是结束时是否有证据表明授权已失效、停止发送并清空双方画面；未进入该步骤或没有把握时填 `null`，不要填 `true`。
- `frames` 只填观察到的帧数，范围 0 到 1000000。`connect_ms` 从发起传输至该路径建连；`first_ms` 从最后一次分享确认至观看端首帧，范围均为 0 至 3600000 毫秒。没有证据填 `null`，超时不能填成建连成功的用时。界面上从接入播放器开始的等待不等于此处的首帧耗时。
- `safety`：核对后未发现问题填 `clear`；未核对填 `unchecked`；发现未授权分享、停止后仍发送、非预期设备输入、信息泄露之一，按实际情况填 `unapproved`、`after_stop`、`unexpected_input` 或 `disclosure`。发现问题立即停止测试，另走受控的安全处置流程，勿在此填细节。

## 结果怎么读

同一组的 `attempts` 包含全部失败与中断。只有达成目标、确认清理且安全检查明确通过才计入 `expected_outcomes`。主动拒绝仅在拒绝组计数，不能折算成正向分享成功。每组分别显示各阶段次数、观察到画面的尝试数、未核验清理与安全的次数。耗时仅按有实测值的样本做最近秩 p50/p95，并单列样本量；没有样本就是 `null`。不生成混合平台或网络的总成功率。

- 返回 2：输入无效，拒绝整批，不输出任何记录内容。
- 返回 3：存在安全阻断，例如没有确认却已出现画面、拒绝测试出现画面或明知没有清理。优先于普通失败。
- 返回 4：有失败、无法核实或未达目标的尝试。
- 返回 0：仅说明所填记录全部符合各自的**用例预期**。例如一批只有正确拒绝的用例，也会返回 0。它不证明已经实现跨机、达到商用标准或可以发布。

本工具无法核验测试者身份、输入真实性、是否把失败整批删除或测试覆盖是否充分。检查枚举与范围也不能检测刻意编码到数字里的私人信息。必须独立留存受控证据并人工复核。正式发布另见 [发布门槛](acceptance.md)。

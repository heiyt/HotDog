<p align="center">
  <img src="docs/icon.png" width="96" alt="热狗的小狗头像">
</p>

<h1 align="center">热狗 · HotDog</h1>

<p align="center"><strong>一个能和你说话、记住约定，还能带动机器人表情的桌面伙伴。</strong></p>

<p align="center">
  <a href="https://github.com/heiyt/HotDog/releases/tag/v8.1.0"><img alt="下载 8.1.0" src="https://img.shields.io/badge/下载-v8.1.0-6857df?style=flat-square"></a>
  <img alt="Rust 核心" src="https://img.shields.io/badge/core-Rust-31304b?style=flat-square">
  <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache_2.0-218975?style=flat-square"></a>
</p>

<p align="center">
  <a href="#下载">下载</a>　·　<a href="#第一次对话">第一次对话</a>　·　<a href="#在开发板上运行">无桌面语音</a>　·　<a href="docs/硬件与形象.md">自定义形象与控制板</a>　·　<a href="native/README.md">安装与构建</a>
</p>

<p align="center">
  <img src="docs/winui-home-8.1.png" width="72%" alt="Windows 原生版首页，顶部可切换文字与语音，底部是输入框">
  <img src="docs/compose-8.1.png" width="24.5%" alt="Android Compose 版竖屏首页">
</p>
<p align="center"><sub>8.1.0 实际界面 · Windows WinUI 3 和 Android Jetpack Compose</sub></p>

## 8.1.0 更新

- **语音设置集中在一页。** 在「设置 → 语音」选择经典模式，向下依次配置语音识别、合成、唤醒与收音。选择豆包实时语音后，只显示该模式需要的参数。
- **聊天窗口更适合宽屏。** Windows 的消息区和输入框随窗口展开。三端的绿色「待输入」表示本地配置齐全，实际连接结果以发送消息为准。
- **三端内置声纹模型。** 在「设置 → 声纹」录入约 4 秒语音即可启用。默认关闭，详见[声纹使用说明](native/README.md#可选声纹筛选)。
- **情绪标签与正文分离。** 助手回复首尾的标签用于表情和语气控制，聊天和朗读只保留正文。旧聊天也会自动清理。

经典模式现在可以选择 **普通识别（文件）** 或 **豆包流式 2.0**。你可以保留原来的文字模型和合成音色，只把听写换成流式识别。升级后默认沿用原来的文件接口，遇到错误也不会自动换服务商。Windows、Linux 和 Android 顶栏都会显示当前语音模式和状态。

[查看设置方法、回退注意事项和无桌面命令](native/README.md#经典语音的停顿与识别)。

<p align="center">
  <img src="docs/winui-settings-8.1.png" width="34%" alt="Windows 语音设置页">
  <img src="docs/compose-voice-8.1.png" width="28%" alt="Android 的经典模式与语音识别设置">
  <img src="docs/gtk-speaker-8.1.png" width="30%" alt="Linux 小屏声纹录入">
</p>

## 下载

| 平台 | 8.1.0 安装包 | 打开方式 |
| --- | --- | --- |
| Windows x64 | [下载 ZIP](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-windows-x64.zip) | 完整解压，双击 `HotDog.exe` |
| Linux ARM64 | [下载 tar.gz](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-linux-arm64.tar.gz) | 图形界面用 `hotdog-ui`，无桌面用 `hotdog-core` |
| Android ARM64 | [下载 APK](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-android-arm64.apk) | Android 8.0 以上，允许安装本地 APK |

[完整发布页](https://github.com/heiyt/HotDog/releases/tag/v8.1.0) · [SHA-256 校验值](https://github.com/heiyt/HotDog/releases/download/v8.1.0/SHA256SUMS.txt)

> 升级时先退出旧版并备份个人数据，把新版解压到新目录。保存豆包流式识别密钥后，回退到 8.0.1 需要旧配置备份。Windows 包已含运行库，请保留整个文件夹。Android 沿用本地调试签名，签名不匹配时请先保留旧版和数据。

## 经典模式的语音处理

- **经典语音可以边识别边等你补充。** 例如停顿设为 1 秒时，短句通常在约 420 毫秒静音后开始上传，普通句约 600 毫秒。模型仍会等到设置的停顿时间结束、所有片段都已识别才开始回答。
- **续说只上传新增录音。** 识别期间继续说话，热狗会把分段结果按顺序合成一个问题。分段可能增加按请求计费的调用次数，云端处理时间取决于服务商。
- **首句朗读失败仍可查看文字。** 另外修复了打断时旧回复写回，以及豆包先收到音频、后收到完整文字时的部分表情漏报。

## 8.0 系列界面

<p align="center">
  <img src="docs/winui-history-8.0.png" width="56%" alt="Windows 版历史聊天中的打开、重命名和删除按钮">
  <img src="docs/gtk-voice-8.0.png" width="42%" alt="Linux GTK 横屏语音界面">
</p>

- **给聊天起名字**　打开历史聊天，点铅笔或「重命名」。重新打开、切换话题或重启后，标题会保留。删除聊天不会清除独立记忆。
- **看清正在做什么**　Windows 顶栏随文字模型和语音模式切换，显示待唤醒、聆听、识别、思考和说话等状态。默认小狗和导入形象也有了更清晰的眼睛和自然的开合口型。
- **停止后可以继续输入**　三端都会区分当前请求和已停止的请求，防止迟到的回复打断新对话。
- **移除密钥前可以反悔**　点密钥旁的移除按钮后可以撤销，确认保存后才生效。

[查看 8.0 界面检查和测试范围](docs/界面与验证-8.0.md)

## 第一次对话

<table>
<tr>
<td width="49%"><img src="docs/winui-voice-8.0.png" alt="语音页的待唤醒形象和开始对话按钮"></td>
<td>

**想先说句话？**

在设置里选择「豆包实时语音」，填入豆包语音 API Key，选一个音色并保存。进入语音页点击麦克风，或设置「你好热狗」后用声音唤醒。

**想用喜欢的文字模型？**

在「设置 → 文字」选择 DeepSeek 预设或填写 OpenAI 兼容接口的完整地址、模型名和密钥。经典语音还需要配置语音识别和合成，可以用硅基流动预设。

</td>
</tr>
</table>

| 你可以试试 | 热狗会做什么 |
| --- | --- |
| “等一下，我换个说法。” | 支持插话打断。说完“拜拜”后，尝试道别并结束本次对话。 |
| “记住：我喜欢打篮球。” | 保存为本地记忆。点「记忆」可以核对、修改或删除，也可打开文本文件。 |
| 点击「＋」开始新话题 | 新建聊天，保留历史和共享记忆。重启后继续上次聊天。 |
| 在设置里导入[薄荷猫](characters/薄荷猫) | 换掉默认小狗，角色根据情绪和播放音量改变表情与嘴型。 |
| “把声音调小一点。” | 桌面版先显示操作，确认后才执行。支持音量、静音、恢复声音和亮度，需硬件支持。 |

对话服务需要自己的账号和密钥，可能产生费用。聊天、记忆和设置保存在设备上。唤醒词检测在本机完成，开始联网对话后，音频、输入和相关上下文会按所选模式发送给服务商。

## 在开发板上运行

泰山派、树莓派和 Radxa 可先用 `uname -m` 检查系统，选择 **aarch64 + glibc**。语音核心依赖 ALSA，桌面界面另需 GTK 4.6 以上和中文字体。

```sh
tar -xzf HotDog-8.1.0-linux-arm64.tar.gz
cd hotdog8
./hotdog-core --devices
./hotdog-ui
```

没有桌面时，先按[终端配置指南](native/README.md#无桌面首次配置)填写服务密钥，再运行下面两条命令。

```sh
./hotdog-core --set-voice seeduplex 你好热狗
./hotdog-core --voice
```

**Linux 关闭窗口后，语音核心仍可运行。** 在相同用户的另一个终端执行 `./hotdog-core --status` 查看状态，`--stop` 关闭麦克风，`--shutdown` 退出后台。只想在终端打字，可以先退出后台，单独运行 `./hotdog-core --cli`。

## 从屏幕到机器人

```mermaid
flowchart TB
  W[Windows · WinUI 3] -->|C ABI| R
  L[Linux · GTK 4] -->|Unix socket| R
  A[Android · Compose] -->|JNI| R
  T[Linux 无桌面 / 终端] --> R
  R[共享 Rust 核心] <--> M[本地聊天和记忆]
  R <--> V[豆包实时语音 / 经典语音与文字模型]
  R -->|Windows / Linux| B[串口或 Linux cppbox 适配器]
  B --> E[ESP32 · 表情和口型]
  E -. 电流与功率 .-> B
```

默认使用模拟控制板。串口和 cppbox 已预留表情、嘴型、整机电流和功率接口，实际动作需要配套固件和校准。[查看协议草案与形象包格式](docs/硬件与形象.md)。

## 参与开发

| 目录 | 内容 |
| --- | --- |
| [src](src) | 对话、记忆、密钥管理、服务适配与硬件协议 |
| [native/src](native/src) | 实时音频、唤醒、打断、Linux 后台与 GTK 4、平台接口 |
| [native/windows](native/windows) · [native/mobile](native/mobile) | WinUI 3 / C# 和 Jetpack Compose / Kotlin |
| [characters](characters) · [audio](audio) | 形象包、语音模型与许可 |
| [tests](tests) · [native/src/integration.rs](native/src/integration.rs) | 模拟服务、兼容性与语音回归测试 |

当前构建入口在 [native](native/README.md#从源码构建)。共享数据与对话逻辑在 `src/`，语音运行时和 Linux GTK 界面在 `native/src/`，Windows WinUI 和 Android Compose 分别在 `native/windows/`、`native/mobile/`。旧 Web、WebView 和早期桌面界面可在历史标签中查看。提交问题时请附平台、版本、复现步骤和脱敏错误信息，勿上传 API Key、个人记忆或声纹。

---

Copyright 2026 heiyt and HotDog contributors. 自有代码采用 [Apache License 2.0](LICENSE)。第三方模型与依赖按各自许可分发，详见[资源来源](audio/SOURCES.txt)和[许可文件](audio)。

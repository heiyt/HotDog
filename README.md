<p align="center">
  <img src="docs/icon.png" width="88" alt="热狗的小狗头像">
</p>

<h1 align="center">热狗 · HotDog</h1>

<p align="center">
  <strong>一个会聊天、有表情、能记住你喜好的 AI 伙伴。</strong><br>
  支持 Windows、Android 和 ARM64 Linux，也能在无桌面的开发板上运行。
</p>

<p align="center">
  <a href="https://github.com/heiyt/HotDog/releases/latest"><img alt="下载 v8.1.0" src="https://img.shields.io/badge/下载-v8.1.0-6857df?style=flat-square"></a>
  <a href="native/README.md#从源码构建"><img alt="Rust 核心" src="https://img.shields.io/badge/core-Rust-31304b?style=flat-square"></a>
  <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache_2.0-218975?style=flat-square"></a>
</p>

<p align="center">
  <a href="#下载">下载</a>　·　<a href="#开始对话">开始对话</a>　·　<a href="#记忆与形象">记忆与形象</a>　·　<a href="#在开发板上运行">开发板与机器人</a>　·　<a href="native/README.md">使用手册</a>
</p>

<p align="center">
  <img src="docs/winui-home-8.1.png" width="69%" alt="Windows 文字聊天首页，顶部可切换到语音模式">
  <img src="docs/compose-8.1.png" width="26.8%" alt="Android 竖屏首页，顶栏显示 DeepSeek 待输入">
</p>

用「文字」打字、回看对话，切到「语音」就能和屏幕里的小狗直接说话。它回答时会跟着声音张嘴，表情也会随语气变化。聊到一半想换个话题，直接插话就行。

## 下载

| 平台 | 安装包 | 启动方式 |
| --- | --- | --- |
| Windows x64 | [下载 ZIP](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-windows-x64.zip) | 完整解压，保留同目录文件，双击 `HotDog.exe` |
| Android ARM64 | [下载 APK](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-android-arm64.apk) | Android 8.0 及以上，安装后打开「热狗」 |
| Linux ARM64 | [下载 tar.gz](https://github.com/heiyt/HotDog/releases/download/v8.1.0/HotDog-8.1.0-linux-arm64.tar.gz) | 解压后运行 `hotdog-ui`，无桌面环境使用 `hotdog-core` |

[查看全部安装包](https://github.com/heiyt/HotDog/releases/latest) · [核对 SHA-256](https://github.com/heiyt/HotDog/releases/download/v8.1.0/SHA256SUMS.txt) · [安装和运行环境](native/README.md#用哪个程序)

## 开始对话

打开右上角的「设置」，按你想用的方式配置，点「保存设置」。云端对话需要你自己的服务账号和 API Key，服务商可能按用量收费。

| 想怎么聊 | 在哪里设置 | 需要配置什么 |
| --- | --- | --- |
| **文字聊天** | 文字 | 选择 DeepSeek 预设并填写密钥，或填写 OpenAI 兼容接口的完整地址、模型名和密钥 |
| **豆包实时语音** | 语音 → 对话方式 | 选择「豆包实时语音」，填入已开通实时语音交互的豆包语音 API Key，选择音色。语音通话只需这一项服务 |
| **经典语音** | 文字、语音 | 先配置文字模型，再选择「经典模式」，在同一页向下配置语音识别和语音合成 |

**想让 DeepSeek 回答，又想边说边识别？** 选经典模式，在「语音识别」中选择「豆包流式 2.0」，再用硅基流动等服务合成语音。这里的豆包只负责把声音转成文字，需要单独开通流式语音识别 2.0 小时版。也可以选择「普通识别（文件）」，让热狗在你停顿时分段上传录音。[了解两种识别方式](native/README.md#经典语音的停顿与识别)

<p align="center">
  <img src="docs/winui-settings-8.1.png" width="35%" alt="Windows 的对话方式和识别设置">
  <img src="docs/compose-voice-8.1.png" width="28.5%" alt="Android 的经典模式与语音识别设置">
  <img src="docs/gtk-speaker-8.1.png" width="31%" alt="Linux 小屏上的声纹录入界面">
</p>

### 用声音唤醒它

在语音设置里填入唤醒词，例如「你好热狗」。进入「语音」页并允许使用麦克风，看到「等待唤醒」后就可以叫它。也可以不设唤醒词，直接点麦克风开始对话。

- **结束通话**　说声「拜拜」，热狗会尝试道别并挂断。你也可以点结束按钮。
- **调整停顿**　如果你习惯边想边说，可以调长经典模式的「停顿时长」。想让热狗在安静时多等一会儿，就调长「无声等待」。
- **查看状态**　顶栏显示当前模型或语音模式，以及待唤醒、聆听、识别、思考、说话等状态。绿色「待输入」表示本地配置已就绪，发送消息后才能确认服务是否可用。
- **筛选说话人**　在「设置 → 声纹」录入约 4 秒语音，可以减少旁人说话的干扰。声纹筛选默认关闭，会增加约 0.7 秒缓冲和额外计算时间，无法分离同时说话的多个人。[声纹使用说明](native/README.md#可选声纹筛选)

## 记忆与形象

**不同聊天共用记忆。** 试着在文字聊天里发一句「记住：我喜欢打篮球」，再点「＋」新建聊天，问它「周末想运动一下，你有什么建议？」

| 你想做什么 | 操作 |
| --- | --- |
| 继续上次的话题 | 打开应用会回到上次聊天。历史列表可以打开、重命名或删除其他聊天 |
| 修改或忘掉一件事 | 在「记忆」中逐条编辑、删除，或用系统编辑器打开 `记忆.txt`。删除聊天会保留独立记忆 |
| 给伙伴起名字 | 在「设置 → 角色」修改名字和角色设定。唤醒词可在语音页单独设置 |
| 换个形象 | 导入[薄荷猫示例](characters/薄荷猫)，或按[形象包格式](docs/硬件与形象.md#名字和形象)制作自己的角色 |

**数据与隐私**　聊天、记忆和设置保存在当前设备。唤醒词检测和声纹比对在本机完成，录入声纹时只保存加密特征。使用云端服务时，热狗会按所选模式发送语音、文字和相关上下文，其中可能包含已保存的记忆。

## 在开发板上运行

在泰山派、树莓派或 Radxa 等开发板上，先运行 `uname -m` 确认结果为 `aarch64`。Linux 包面向 glibc 系统，语音核心需要 ALSA，图形界面还需要 GTK 4.6 以上和中文字体。

```sh
tar -xzf HotDog-8.1.0-linux-arm64.tar.gz
cd hotdog8
./hotdog-core --devices
```

有桌面时运行 `./hotdog-ui`。无桌面时，先按[终端配置指南](native/README.md#无桌面首次配置)填写密钥。以豆包实时语音为例，下面两条命令会设置唤醒词并开始等待。

```sh
./hotdog-core --set-voice seeduplex 你好热狗
./hotdog-core --voice
```

**Linux 关闭窗口后，后台仍可继续收音。** 使用同一账号打开另一个终端，进入 `hotdog8` 目录，执行 `./hotdog-core --status` 查看状态，`--stop` 关闭麦克风，`--shutdown` 退出后台。只想用终端打字时，先退出后台，再运行 `./hotdog-core --cli`。

### 系统与机器人控制

- **Windows 和 Linux** 支持调节音量、静音、恢复声音和调节亮度。热狗会先展示具体操作，等你在界面或终端确认。请求 30 秒后过期，亮度调节需要硬件支持。[查看终端确认方法](native/README.md#硬件和系统控制)
- **机器人控制板** 默认使用模拟模式。桌面端预留串口接口，Linux 也可通过 cppbox 适配程序连接 ESP32。表情、嘴型控制和整机电流、功率回传需要配套固件与硬件校准。[查看控制板协议](docs/硬件与形象.md#控制板连接)

## 参与开发

三个平台共用 Rust 核心，各自使用原生界面。[从源码构建](native/README.md#从源码构建)

| 目录 | 内容 |
| --- | --- |
| [src](src) | 对话、记忆、配置、模型服务和硬件协议 |
| [native/src](native/src) | 语音运行时、Linux 后台、GTK 4 界面和平台接口 |
| [native/windows](native/windows) · [native/mobile](native/mobile) | Windows WinUI 3 和 Android Jetpack Compose 界面 |
| [characters](characters) · [audio](audio) | 示例形象、音频模型与许可 |
| [tests](tests) · [native/src/integration.rs](native/src/integration.rs) | 测试素材、模拟服务和语音回归测试 |

提交问题时请附平台、版本、复现步骤和脱敏后的报错信息。请勿上传 API Key、个人记忆或声纹。

---

Copyright 2026 heiyt and HotDog contributors. 自有代码采用 [Apache License 2.0](LICENSE)。第三方模型与依赖按各自许可分发，详见[资源来源](audio/SOURCES.txt)和[许可文件](audio)。

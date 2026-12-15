# 热狗 8.0.1 · 安装与运行

如果你只想聊天，打开应用，进「设置」保存模型和密钥即可。设备控制、声纹和串口都可选。升级前先正常关闭旧版，备份个人数据目录，把新版解压到单独目录。切换自启路径时，在新程序的设置页重新保存一次。不要在新旧版本中同时打开同一份数据。

## 用哪个程序

| 平台 | 图形界面 | 终端与后台 |
| --- | --- | --- |
| Windows x64 | 完整解压后运行 `HotDog.exe` | 在 PowerShell 运行 `.\hotdog-core.exe --cli` |
| Linux ARM64 | 在图形会话中运行 `./hotdog-ui`，需要 GTK 4.6 以上和中文字体 | `./hotdog-core --voice` 无须桌面或 GTK |
| Android ARM64 | 安装 APK，Android 8.0 或更新版本 | 不提供终端或硬件控制。进入后台时关闭麦克风 |

Windows 的 WinUI、.NET 和 Rust 运行文件都在压缩包中。程序没有代码签名，下载后请核对 SHA256SUMS.txt。Android 沿用之前的本地调试签名，适合自行安装测试。遇到签名冲突请先保留旧安装和数据。

## 聊天与形象

- 点「＋」新建聊天。当前有消息时会自动收入历史，重启继续上次聊天。点历史入口可以打开、重命名或删除已保存的聊天，也可以清空当前聊天。标题限 1 至 48 个字符，重新打开后会保留。删除前会请求确认，删除后无法恢复。切换或清空当前聊天会停止当前语音。
- 在「记忆」中逐条增删或修改。删除聊天不会清除独立记忆，想让角色忘记一件事需要单独删除那条记忆。
- 设置分为角色、语音、文字模型和经典语音四组。角色页可以更换应用内形象。默认小狗支持头、耳、尾独立运动。三文件形象包使用一张透明底图和独立的眼嘴定位，导入时请保留配置和两张 SVG。形象包只改变应用内的外观。
- 在「设置」中点密钥旁的移除按钮后可以撤销，确认并保存才会删除。取消设置会保留旧密钥。
- 8.0.1 的 Android 安装版本码为 801。Linux 升级前请先退出旧后台，使用用户服务时重新安装包内的服务文件，检查它指向新目录 `hotdog8`。

## 经典语音的停顿与识别

「停顿时长」决定一句话结束前留给你补充的时间。8.0.1 会在静音约 420 毫秒（短句）或 600 毫秒（普通句）后开始分段识别。若设置更短，则按设置值分段。识别时仍可继续说话，每段仅上传一次，结果按顺序合并。多次停顿可能产生多次识别请求。调小停顿可以更快结束一轮，过短则容易中途断句。

在桌面终端调试时，可仅为当前进程设置环境变量 `HOTDOG_ASR_TIMING=1`，用 `hotdog-core --talk` 启动已配置经典模式的客户端。计时行给出录音长度、静音、排队和请求耗时（毫秒）及是否成功，不包含密钥、原始音频或转写内容。使用真实接口时按服务商规则计费。

## 配置语音

- **豆包实时语音** 在设置中选择该模式，填入豆包语音的实时交互 API Key，选择音色，按需填写 2–8 个常用汉字的唤醒词。直接用按钮开始可以不填唤醒词。文字页仍要单独配置聊天服务。
- **经典模式** 分别配置聊天、语音识别、语音合成。可点 DeepSeek 和硅基流动预设，再分别填密钥。检查账号可用的模型和音色，按服务商要求调整。支持的地址格式见 providers.example.json，必须包含完整路径。
- **待唤醒** 填好唤醒词再进入语音页。唤醒识别在本地完成，通话时音频传到所选服务。可以插话、点击结束或向它告别。语音质量取决于麦克风、扬声器距离、网络和服务。保存设置后会停止语音，重新进语音页生效。
- **登录待唤醒** Windows 和 Linux 桌面需启用豆包模式并保存唤醒词。Android 开机后提供通知入口，需要点通知进入，并授予麦克风权限。

## 泰山派、树莓派和其他 ARM64 Linux

在系统终端运行 `uname -m`，应显示 `aarch64`。当前 Linux 包面向 glibc 系统，核心依赖 ALSA 和 libgcc。Debian 12 可安装 `libasound2 libgtk-4-1 fonts-noto-cjk`，Fedora 可用 `alsa-lib gtk4` 和中文字体。无桌面只需核心的运行依赖。

```sh
mkdir -p ~/.local/opt
tar -xzf HotDog-8.0.1-linux-arm64.tar.gz -C ~/.local/opt
cd ~/.local/opt/hotdog8
./hotdog-core --devices
./hotdog-ui
```

图形界面会连接或启动同一用户的后台进程。**关窗后语音可以继续运行。** 需要停止收音时先回文字页，或用终端执行 `./hotdog-core --stop`。退出后台用 `./hotdog-core --shutdown`。启用了 systemd 服务时建议用 `systemctl --user stop hotdog-voice`。数据目录所在文件系统需支持 Unix 套接字。

### 无桌面首次配置

已经通过图形界面保存过 API Key 的用户可以直接使用。首次使用可在本机创建仅本人可读的预设文件。数据目录默认为 `~/.local/share/热狗`，设置过 XDG_DATA_HOME 时改用其下的热狗目录。

```sh
cd ~/.local/opt/hotdog8
umask 077
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}/热狗"
mkdir -p "$data_dir"
test -e "$data_dir/providers.json" || cp providers.example.json "$data_dir/providers.json"
chmod 600 "$data_dir/providers.json"
nano "$data_dir/providers.json"
```

在已有 JSON 的 `seeduplex` 对象中填写 `key`，保留其他配置。用经典模式则填写 chat、asr 和 tts。此预设文件是明文，界面中保存过的同类设置优先。避免在命令行、截图和仓库里暴露密钥。

```sh
./hotdog-core --check-seed
./hotdog-core --set-voice seeduplex 你好热狗
./hotdog-core --voice
```

用第二个 SSH 窗口在相同目录运行 `./hotdog-core --status` 检查等待状态。按 Ctrl+C 退出前台服务。也可以单独运行 `--talk` 直接通话一次，或 `--cli` 打开文字终端。独立模式和修改配置前需先关闭占用同一数据目录的核心。需要临时指定唤醒词时使用 `--voice --wake 你好热狗`，这个单独进程不接受图形端连接。

### 无桌面用户服务

先测试前台语音，并退出。示例服务按上面的安装路径配置，和桌面登录自启二选一。

```sh
mkdir -p ~/.config/systemd/user
cp hotdog-voice.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now hotdog-voice
journalctl --user -u hotdog-voice -f
```

默认在用户会话启动后运行。声卡必须能被这个用户访问。可用 HOTDOG_INPUT、HOTDOG_OUTPUT 指定 `--devices` 列出的名称。按需停用时执行 `systemctl --user disable --now hotdog-voice`。

## 记忆与聊天

重开程序沿用当前聊天。点加号新建，历史列表可以切回已有聊天。不同聊天共用记忆。点「记忆」可逐条添加、修改、删除，或用系统编辑器打开 `记忆.txt`。保存后回到记忆页重新打开核对。保留有冲突的文件，先核对两侧内容。

Windows 数据在 `%LOCALAPPDATA%\热狗`，Android 在应用私有目录。设置界面的密钥保存在本机，留空保留同地址的旧密钥，勾选移除才能清除。Linux 的 credentials.key 与数据须一起保护。更换账户或设备时可能需要重新填写密钥。发起聊天会向配置的服务发送输入、相关历史和记忆。

## 硬件和系统控制

仅 Windows 和 Linux。请求调音量、静音、恢复声音或调亮度时，先核对操作，再点确认。也可用同一用户通过本机终端或 SSH 执行以下命令。确认码单次有效，30 秒过期，口头同意不会执行。

```sh
./hotdog-core --pending
./hotdog-core --approve 确认码
./hotdog-core --deny 确认码
```

Windows 用默认音频输出，亮度需要主显示器支持 DDC/CI。Linux 用 ALSA 混音器和可写的 /sys/class/backlight。权限不足或设备不支持时可能无法执行。默认使用模拟控制板。实际对接请查阅控制板.md，Linux 另支持外部 cppbox 适配程序。

## 可选声纹筛选

将单独下载的 campplus.onnx 放到 Windows 或 Linux 程序旁，把 HOTDOG_SPEAKER_WAV 指向本人同意使用的 2–8 秒单人 16 kHz WAV。取消该环境变量即可关闭。样本留在本机。筛选会增加延迟，可能漏过他人或误拒本人，不能用作身份认证。

## 从源码构建

在仓库的 native 目录使用稳定版 Rust。旧版 Web 客户端及其测试保留在上一级目录，8.0.1 的发布入口在本目录。

- Linux 本机需要 pkg-config、GTK 4 和 ALSA 开发包。运行 `cargo build --locked --release --bins`。Windows 交叉编译示例见 cross.ps1 和 gtk-libs.py，需要 Zig、Rust 的 aarch64-unknown-linux-gnu 目标、Python 和 tar。
- Windows 需要 MSVC、Windows SDK、.NET 8 SDK。用 `cargo build --release --locked --target x86_64-pc-windows-msvc --lib --bin hotdog-core`，再用 `dotnet publish windows/HotDog.csproj -c Release -o windows/bin/publish801`。将 hotdog_runtime.dll、hotdog-core.exe 和仓库 ui/icon.ico 复制到发布目录。保留 .pri 与 .xbf 文件。
- Android 使用 NDK r28c、JDK 17、SDK 36、Gradle 8.13。指定 NDK 的 aarch64-linux-android26-clang 作为链接器和 CC。构建 `cargo build --release --locked --target aarch64-linux-android --lib`，将 libhotdog_runtime.so 复制到 mobile/src/main/jniLibs/arm64-v8a，再进入 mobile 运行 `gradle assembleRelease`。不要分发个人签名私钥。
- 在 native 目录运行 `cargo test --release --locked --features legacy`，覆盖共享核心、音频、状态机和保留的旧版组件。打包用 PowerShell 7.3 以上执行 `./package.ps1 -PublishDir windows/bin/publish801`，只传新建的干净发布目录。

项目代码采用 Apache-2.0。第三方库及模型按各自许可分发。

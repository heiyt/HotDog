# 热狗 8.1.0 · 安装与运行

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
- 设置分为「角色」「语音」「文字」「声纹」四组。「语音」中先选择对话方式，经典模式下向下依次设置语音识别、语音合成、唤醒与收音。「文字」管理聊天模型，绿色「待输入」表示本地配置已就绪，尚未验证网络和密钥有效性。切换标签可保留本次编辑，点击「保存设置」后生效。
- 角色页可以更换应用内形象，导入后立即生效。默认小狗支持头、耳、尾独立运动。三文件形象包使用一张透明底图和独立的眼嘴定位，导入时请保留配置和两张 SVG。形象包只改变应用内的外观。
- 三端共用的解析器会从助手回复首尾提取情绪，再显示和朗读正文。旧聊天在打开时同步清理，用户原话和正文中引用的示例会保留。经典模式下，如果首句没有情绪前缀，会等回复完整再朗读，以便使用末尾的情绪。
- 在「设置」中点密钥旁的移除按钮后可以撤销，确认并保存才会删除。取消设置会保留旧密钥。
- Android 安装版本码为 810。Linux 升级前请先用 `./hotdog-core --shutdown` 退出旧后台。使用用户服务时先运行 `systemctl --user stop hotdog-voice`，更新后检查服务文件指向的目录。若顶栏显示「旧版核心」，请先退出旧后台再打开新版。

## 经典语音的停顿与识别

在「设置 → 语音 → 语音模式」选「经典模式」，在同一页的「语音识别 → 识别方式」选下表中的一项，保存后重新进入语音页。已有的文字模型和语音合成设置可以继续用。

| 识别方式 | 需要填写 | 录音何时发送 |
| --- | --- | --- |
| 普通识别（文件） | 例如硅基流动的完整接口地址、模型和密钥 | 短句静音约 420 毫秒、普通句约 600 毫秒后分段上传 WAV。如果用户设置的停顿更短，以设置为准。多次停顿可能产生多次请求 |
| 豆包流式 2.0 | 豆包语音 API Key，所属项目要有流式语音识别 2.0 小时版权限 | 通话中检测到人声后建立 WebSocket，连同短暂的起声前录音，边说边上传 16 kHz 单声道 PCM。停顿达到设定值后发送末包，等最终稿再交给文字模型 |

默认保留普通识别。两种识别方式分别保存密钥，失败时不会自动将录音转发给另一家。流式识别与「豆包实时语音」也分别配置。遇到 HTTP 403，请在[豆包语音控制台](https://console.volcengine.com/speech/new/setting/activate)核对密钥所属项目、服务状态和[小时版资源](https://docs.volcengine.com/docs/doubao-voice/bidirectional-streaming-automatic-speech-recognition-websocket?lang=zh) `volc.seedasr.sauc.duration`。完整实时对话能用并不能证明这项资源也已授权。

顶栏的「经典语音」「豆包识别」「豆包」分别对应文件识别、流式识别和完整实时对话。旁边显示待唤醒、聆听、识别、思考、说话或异常。流式识别在「聆听中」就可能已开始发送，显示「识别中」时正在等结果。「停顿时长」可设为 500–3000 毫秒，过短容易把话从中间断开。

**回退前请注意**　首次通过界面保存或移除豆包流式密钥后，8.0.1 无法读取新格式的配置，回退时需要升级前的备份。Windows 可在解压目录用 PowerShell 执行 `.\HotDog.exe --data-dir .\test-data`，Linux 可执行 `./hotdog-ui --data-dir ./test-data`，在新的空目录里测试。测试时保持登录自启关闭。

在桌面终端调试时，可仅为当前进程设置环境变量 `HOTDOG_ASR_TIMING=1`，用 `hotdog-core --talk` 启动已配置经典模式的客户端。普通识别显示录音长度、静音、排队和请求耗时。流式识别成功后显示从起声到提交末包的 `capture_ms` 和提交后等待结果的 `final_wait_ms`，单位均为毫秒。计时行不含密钥、原始音频或转写内容。使用真实接口时按服务商规则计费。

## 配置语音

- **豆包实时语音** 在设置中选择该模式，填入豆包语音的实时交互 API Key，选择音色，按需填写 2–8 个常用汉字的唤醒词。直接用按钮开始可以不填唤醒词。文字页仍要单独配置聊天服务。
- **经典模式** 分别配置聊天、语音识别、语音合成。可点 DeepSeek 和硅基流动预设，再分别填密钥。检查账号可用的模型和音色，按服务商要求调整。支持的地址格式见 providers.example.json，必须包含完整路径。
- **待唤醒** 填好唤醒词再进入语音页。唤醒识别在本地完成，通话时音频传到所选服务。可以插话、点击结束或向它告别。语音质量取决于麦克风、扬声器距离、网络和服务。保存设置后会停止语音，重新进语音页生效。
- **登录待唤醒** Windows 和 Linux 桌面需启用豆包模式并保存唤醒词。Android 开机后提供通知入口，需要点通知进入，并授予麦克风权限。

## 泰山派、树莓派和其他 ARM64 Linux

在系统终端运行 `uname -m`，应显示 `aarch64`。当前 Linux 包面向 glibc 系统，核心依赖 ALSA 和 libgcc。Debian 12 可安装 `libasound2 libgtk-4-1 fonts-noto-cjk`，Fedora 可用 `alsa-lib gtk4` 和中文字体。无桌面只需核心的运行依赖。

```sh
mkdir -p ~/.local/opt
tar -xzf HotDog-8.1.0-linux-arm64.tar.gz -C ~/.local/opt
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

经典模式填写 `chat` 和 `tts`。普通识别填写 `asr`，豆包流式识别在同级对象 `"doubaoAsr": {"key": "在此填写豆包语音密钥"}` 中填写。预设文件是明文，界面中保存过的同类设置优先。不要把密钥写在命令行、截图或仓库里。

配置好流式识别后，在没有其他核心占用数据目录时运行以下命令。

```sh
./hotdog-core --set-voice classic 你好热狗
./hotdog-core --set-asr doubao
./hotdog-core --voice
```

退出后执行 `./hotdog-core --set-asr file` 可切回普通识别。`--set-asr` 只改经典模式的识别方式。若想用完整豆包实时语音，填写 `seeduplex` 下的 `key`，然后运行以下命令。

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

8.1.0 三端安装包均已包含 CAM++。默认关闭，经典和豆包实时语音都能使用。

1. 打开「设置 → 声纹」，在安静处点击「录入声纹」。这会结束当前语音通话。允许麦克风权限后，保持日常说话的距离，连续说话约 4 秒。
2. 录入成功后会选中「启用声纹筛选」。点「保存设置」后重新进入语音页。录入时仅在本机计算声纹特征，加密保存特征，不保存或上传录入音频。
3. 关闭筛选可以保留样本。重新录入、删除也要点「保存设置」才生效，放弃修改可以保留原声纹。

声纹筛选会增加约 0.7 秒缓冲和模型推理耗时。多人同时说话、远距离或强噪声环境下可能误判。它不能用于身份认证，也不能把重叠的人声分离出来。

无桌面环境仍可把 `HOTDOG_SPEAKER_WAV` 指向本人同意使用的 2–8 秒单人 16 kHz WAV。启用应用内声纹时优先使用应用录入的特征。暂停或删除后仍会回退到外部文件，完全关闭需同时取消该环境变量并重启核心。

## 从源码构建

在仓库的 native 目录使用稳定版 Rust。仓库根目录的 Rust 包提供共享库，本目录提供原生运行时、桌面程序与 Android JNI 接口。

- Linux 本机需要 pkg-config、GTK 4 和 ALSA 开发包。运行 `cargo build --locked --release --bins`。Windows 交叉编译示例见 cross.ps1 和 gtk-libs.py，需要 Zig、Rust 的 aarch64-unknown-linux-gnu 目标、Python 和 tar。
- Windows 需要 MSVC、Windows SDK、.NET 8 SDK。用 `cargo build --release --locked --target x86_64-pc-windows-msvc --lib --bin hotdog-core`，再用 `dotnet publish windows/HotDog.csproj -c Release -o windows/bin/publish810`。将 hotdog_runtime.dll、hotdog-core.exe 和仓库 ui/icon.ico 复制到发布目录。保留 .pri 与 .xbf 文件。
- Android 使用 NDK r28c、JDK 17、SDK 36、Gradle 8.13。指定 NDK 的 aarch64-linux-android26-clang 作为链接器和 CC。构建 `cargo build --release --locked --target aarch64-linux-android --lib`，将 libhotdog_runtime.so 复制到 mobile/src/main/jniLibs/arm64-v8a，再进入 mobile 运行 `gradle assembleRelease`。不要分发个人签名私钥。
- 分别在仓库根目录和 native 目录运行 `cargo test --release --locked`，覆盖共享核心、音频、状态机及模拟接口。打包用 PowerShell 7.3 以上执行 `./package.ps1 -PublishDir windows/bin/publish810`，只传新建的干净发布目录。

项目代码采用 Apache-2.0。第三方库及模型按各自许可分发。

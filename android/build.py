"""Build the ARM64 trial APK with the Android SDK, NDK, JDK 17 and Rust on Windows."""
import os, shutil, subprocess, tempfile, zipfile, hashlib
from pathlib import Path

root=Path(__file__).resolve().parents[1]
os.chdir(root)
base=Path("D:/AnimeHeadRustBuild")
env=os.environ
sdk=Path(env.get("ANDROID_HOME","D:/ProgramData/Android/SDK"))
jdk=Path(env.get("HOTDOG_JDK",Path.home()/".jdks/jbr-17.0.14"))
env["JAVA_HOME"]=str(jdk)
if (base/"cargo/bin/cargo.exe").exists():
    env.update(CARGO_HOME=str(base/"cargo"),RUSTUP_HOME=str(base/"rustup"))
    env.setdefault("CARGO_TARGET_DIR",str(base/"target"))
    env["PATH"]=str(base/"cargo/bin")+os.pathsep+env["PATH"]
target=Path(env.get("CARGO_TARGET_DIR","target")).resolve()
ndk=Path(env.get("ANDROID_NDK_HOME",base/"android-ndk-r28c"))
cc=ndk/"toolchains/llvm/prebuilt/windows-x86_64/bin"
env["CC_aarch64_linux_android"]=str(cc/"aarch64-linux-android26-clang.cmd")
env["AR_aarch64_linux_android"]=str(cc/"llvm-ar.exe")
env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"]=env["CC_aarch64_linux_android"]
env["CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"]="-Clink-arg=-Wl,-z,max-page-size=16384"
tools=sdk/"build-tools/35.0.0"
jar=sdk/"platforms/android-36/android.jar"
store=Path.home()/".android/debug.keystore"
if not store.is_file():
    raise SystemExit("Missing Android debug.keystore. Generate a debug key in Android Studio first.")

def run(*args):
    subprocess.run(list(map(str,args)),check=True)

run("cargo","build","--locked","-p","hotdog-android","--target","aarch64-linux-android","--release")
dist=root/"dist/热狗-6.0"
dist.mkdir(exist_ok=True,parents=True)
apk=dist/"热狗-6.0-arm64.apk"
with tempfile.TemporaryDirectory(dir=target) as tmp:
    work=Path(tmp)
    assets,classes,dex=(work/n for n in ["assets","classes","dex"])
    for d in [assets,classes,dex]: d.mkdir()
    shutil.copyfile(root/"LICENSE",assets/"LICENSE.txt")
    shutil.copyfile(root/"ui/style.css",assets/"style.css")
    shutil.copyfile(root/"ui/icon.svg",assets/"icon.svg")
    html=Path("ui/index.html").read_text("utf8").replace("@PUPPY@",Path("ui/puppy.svg").read_text("utf8"))
    (assets/"index.html").write_text(html.replace("桌面伙伴","语音伙伴"),encoding="utf8")
    def bundle(name,*files):
        source="\n".join(Path(p).read_text("utf8") for p in files)
        (assets/name).write_text(source.replace("桌面语音增强","本机语音增强"),encoding="utf8")
    bundle("app.js","android/bridge.js",*("ui/"+s+".js" for s in
        ["fft","desktop","vad","turn","pinyin-pro","seed-input","seed","voice","puppy","character","app"]))
    for name in ["kws.js","speaker.js"]:
        bundle(name,"ui/fft.js","ui/fbank.js","ui/"+name)
    for name in ["seed-mic.js","vad-worker.js"]:
        shutil.copyfile(root/"ui"/name,assets/name)
    for src in (root/"audio").iterdir():
        if src.suffix in {".js",".wasm",".onnx",".txt"}:
            shutil.copyfile(src,assets/src.name)
    raw=work/"unsigned.apk"
    run(tools/"aapt2.exe","compile","--dir","android/res","-o",work/"res.zip")
    run(tools/"aapt2.exe","link","-I",jar,"-A",assets,"--manifest","android/AndroidManifest.xml","-o",raw,work/"res.zip")
    run(jdk/"bin/javac.exe","-encoding","UTF-8","--release","8","-cp",jar,"-d",classes,"android/MainActivity.java")
    run(jdk/"bin/java.exe","-cp",tools/"lib/d8.jar","com.android.tools.r8.D8","--lib",jar,"--min-api","26","--output",dex,*classes.rglob("*.class"))
    with zipfile.ZipFile(raw,"a") as z:
        z.write(dex/"classes.dex","classes.dex")
        z.write(target/"aarch64-linux-android/release/libhotdog_android.so","lib/arm64-v8a/libhotdog_android.so",compress_type=zipfile.ZIP_DEFLATED)
    run(tools/"zipalign.exe","-f","4",raw,work/"aligned.apk")
    signer=[jdk/"bin/java.exe","-jar",tools/"lib/apksigner.jar"]
    run(*signer,"sign","--ks",store,"--ks-key-alias","androiddebugkey","--ks-pass","pass:android",
        "--v4-signing-enabled","false","--out",work/"signed.apk",work/"aligned.apk")
    run(*signer,"verify","--verbose",work/"signed.apk")
    shutil.copyfile(work/"signed.apk",apk)
    sums=dist/"SHA256SUMS.txt"
    lines=[s for s in sums.read_text("utf8").splitlines() if not s.endswith("  "+apk.name)] if sums.exists() else []
    lines.append(hashlib.sha256(apk.read_bytes()).hexdigest()+"  "+apk.name)
    sums.write_text("\n".join(lines)+"\n",encoding="utf8")
    print(apk,apk.stat().st_size,hashlib.sha256(apk.read_bytes()).hexdigest())

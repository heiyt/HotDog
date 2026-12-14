"""Package only known binaries, documentation and empty example settings."""
import hashlib, os, shutil, struct, tarfile
from pathlib import Path
target=Path(os.environ.get("CARGO_TARGET_DIR","target"))
dist=Path('dist/热狗-6.0')
dist.mkdir(exist_ok=True,parents=True)
outputs=[dist/'热狗.exe']
outputs.extend(dist.glob('热狗-6.0-arm64.apk'))
assets=sorted(Path('characters/薄荷猫').glob('*'))
assert {s.name for s in assets}=={'character.json','body.svg','icon.svg'}
guide=Path('使用指南.md')
docs=[Path('docs')/name for name in ('硬件与形象.md','语音与服务.md','memory-6.0.png','Android60-横屏.png')]
shared=[*assets,*docs,Path('LICENSE'),Path('providers.example.json'),Path('providers.deepseek.example.json')]
shutil.copyfile(guide,dist/'README.md')
for src in shared:
    (dist/src.parent).mkdir(parents=True,exist_ok=True)
    shutil.copyfile(src,dist/src)
for arch,machine,tag in [('aarch64',183,'arm64')]:
    triple=arch+'-unknown-linux-musl'
    binary=target/triple/'release/热狗'
    content=binary.read_bytes()
    assert content.startswith(b'\x7fELF') and struct.unpack_from('<H',content,18)[0]==machine
    path=dist/f'热狗-linux-{tag}.tar.gz'
    with tarfile.open(path,'w:gz',format=tarfile.GNU_FORMAT,encoding='utf8') as tar:
        entries=[(binary,'热狗'),(guide,'README.md'),(Path('ui/icon.svg'),'icon.svg')]
        entries.extend((src,src.as_posix()) for src in shared)
        entries.extend((src,src.name) for src in Path('audio').glob('*.txt'))
        for src,name in entries:
            info=tar.gettarinfo(str(src),'热狗/'+name)
            info.mode=0o755 if src==binary else 0o644
            info.uid=info.gid=0
            info.uname=info.gname=''
            with src.open('rb') as fd:tar.addfile(info,fd)
    with tarfile.open(path) as tar:
        assert tar.getmember('热狗/热狗').mode==0o755
        assert tar.extractfile('热狗/热狗').read()==content
        assert tar.extractfile('热狗/LICENSE').read()==Path('LICENSE').read_bytes()
    outputs.append(path)
(dist/'SHA256SUMS.txt').write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest()+'  '+p.name+'\n' for p in outputs),encoding='utf8')

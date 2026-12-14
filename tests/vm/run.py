"""Run with python run.py <temp-dir> <qemu-dir> <arch>. No host disks or networking."""
import struct,sys,gzip,os,subprocess,tarfile
from pathlib import Path
root,tools=map(Path,sys.argv[1:3])
arch=sys.argv[3]
arm=arch=='aarch64'
kernel=root/(arch+'-kernel')
if arm:
    z=kernel.read_bytes()
    if z[4:8]==b'zimg':
        at,n=struct.unpack_from('<II',z,8)
        kernel=root/'Image'
        kernel.write_bytes(gzip.decompress(z[at:at+n]))
target=arch+'-unknown-linux-musl'
def packaged(tag):
    with tarfile.open(Path('dist/热狗-6.0')/f'热狗-linux-{tag}.tar.gz',encoding='utf8') as tar:
        return tar.extractfile('热狗/热狗').read()
init=root/(arch+'-init')
subprocess.run(['rustc','--edition=2021','-C','linker=rust-lld','-C','opt-level=s','-C','strip=symbols','--target',target,str(Path(__file__).with_name('init.rs')),'-o',init],check=True)
image=bytearray()
def add(name,b=b'',mode=0o100755,major=0,minor=0):
    fields=[len(image)+1,mode,0,0,1,0,len(b),0,0,major,minor,len(name.encode('utf8'))+1,0]
    image.extend(b'070701'+(''.join('%08x'%v for v in fields)+name+'\0').encode())
    image.extend(b'\0'*(-len(image)%4));image.extend(b);image.extend(b'\0'*(-len(image)%4))
for name in ('proc','dev','sys','tmp'):add(name,mode=0o40755)
add('dev/console',b'',0o20600,5,1)
add('init',init.read_bytes())
add('热狗',mode=0o40755)
add('热狗/热狗',packaged('arm64' if arm else 'x64'))
if arm and os.getenv("HOTDOG_LEGACY_ARCH_TESTS"):
    add('armv7',mode=0o40755)
    add('armv7/热狗',packaged('armv7'))
add('TRAILER!!!',mode=0)
ram=root/(arch+'.cpio')
ram.write_bytes(image)
cmd=[str(tools/('qemu-system-'+arch+'.exe')),'-accel','tcg','-cpu','max','-no-reboot','-nic','none','-nodefaults','-display','none','-serial','stdio','-monitor','none','-m','512M','-kernel',str(kernel),'-initrd',str(ram)]
if arm:cmd+=['-machine','virt']
cmd+=['-append','quiet panic=1 random.trust_cpu=on rdinit=/init console='+('ttyAMA0' if arm else 'ttyS0')]
p=subprocess.run(cmd,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=85)
log=p.stdout.decode(errors='replace')
(root/(arch+'.log')).write_text(log,encoding='utf8')
print(log[-1200:])
assert 'VM TEST COMPLETE' in log

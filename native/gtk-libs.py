"""Stage only the GTK 4 link libraries for the optional Windows cross build."""
import hashlib, pathlib, subprocess, sys, tarfile
dest = pathlib.Path(sys.argv[1]).resolve()
packages = [
 ("g/gtk4/libgtk-4-1_4.8.3+ds-2+deb12u1", "5afb9e144525c02e5907c02bad621b7536960508b9f2b9eadb71972723b2a2d7", "gtk-4:4.8.3"),
 ("g/glib2.0/libglib2.0-0_2.74.6-2+deb12u9", "61d92fffada7e27fc0ed9d23e047b45bca3b2e3bfe1a918f4ec16559282859f4", "glib-2.0:2.74.6 gobject-2.0:2.74.6 gio-2.0:2.74.6"),
 ("g/graphene/libgraphene-1.0-0_1.10.8-1", "b744a80be4dfc4aa1a42da73313c04c35e92b3071f2e88d1b6d40c12b450b7de", "graphene-1.0:1.10.8"),
 ("p/pango1.0/libpango-1.0-0_1.50.12+ds-1", "88afa1481f9e520a3068e85dad776ed09a3751c7638a877333af6cec927db3ee", "pango-1.0:1.50.12"),
 ("c/cairo/libcairo2_1.16.0-7", "48b5c5ae1972ea0757c6285463d611d0ca32c9c808957961e5c7924126f30289", "cairo:1.16.0"),
 ("g/gdk-pixbuf/libgdk-pixbuf-2.0-0_2.42.10+dfsg-1+deb12u4", "1ee7ed6fa461a5421dbc541e85d169608bffe9e84558c0839a6a9009df6f7251", "gdk_pixbuf-2.0:2.42.10")
]
lines=["@echo off"]
for package,digest,libs in packages:
    file=dest/(package.split('/')[-1]+".deb")
    if not file.exists():
        url=f"https://deb.debian.org/debian/pool/main/{package}_arm64.deb"
        subprocess.run(["curl.exe","--retry","3","-fsSL",url,"-o",file],check=True)
    if hashlib.sha256(file.read_bytes()).hexdigest()!=digest:
        raise ValueError("bad Debian library checksum: "+package)
    subprocess.run(["tar.exe","-xf",file,"data.tar.xz"],cwd=dest,check=True)
    with tarfile.open(dest/"data.tar.xz") as ar:
        for lib in libs.split():
            name,version=lib.split(":")
            soname="lib"+name+".so"
            member=next(m for m in ar if m.isfile() and pathlib.Path(m.name).name.startswith(soname+"."))
            (dest/soname).write_bytes(ar.extractfile(member).read())
            pkg={"gtk-4":"gtk4","graphene-1.0":"graphene-gobject-1.0","gdk_pixbuf-2.0":"gdk-pixbuf-2.0","pango-1.0":"pango"}.get(name,name)
            lines.extend([f'echo %* | findstr /i /l "{pkg}" >nul && (',
                          f' echo %* | findstr /i modversion >nul && (echo {version} & exit /b 0)',
                          f' echo -L{dest.as_posix()} -l{name}', ' exit /b 0',')'])
lines.append('call "%~dp0alsa.cmd" %*')
(dest/"gtk-pkg.cmd").write_text("\n".join(lines)+"\n",encoding="ascii")

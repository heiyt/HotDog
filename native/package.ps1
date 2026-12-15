#requires -Version 7.3
param([Parameter(Mandatory)][string]$PublishDir)
# Stage only named files. An existing user's profile must never enter a package.
$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$PSScriptRoot\target" }
$version='HotDog-8.0.0'
$dist=Join-Path (Resolve-Path ..) "dist\$version"
New-Item -ItemType Directory -Force -Path $dist|Out-Null
$win=(Resolve-Path -LiteralPath $PublishDir).Path
foreach($required in 'HotDog.exe','hotdog-core.exe','hotdog_runtime.dll','HotDog.pri','App.xbf','MainWindow.xbf'){
    if(!(Test-Path -LiteralPath "$win/$required")){throw "Missing Windows file: $required"}
}
$files=[ordered]@{
    'README.md'='README.md'
    'LICENSE'='../LICENSE'
    'providers.example.json'='../providers.example.json'
    'providers.deepseek.example.json'='../providers.deepseek.example.json'
    'licenses/KWS-LICENSE.txt'='../audio/KWS-LICENSE.txt'
    'licenses/Silero-LICENSE.txt'='../audio/Silero-LICENSE.txt'
    'licenses/SOURCES.txt'='../audio/SOURCES.txt'
}
foreach ($f in 'character.json','icon.svg','body.svg') { $files["characters/薄荷猫/$f"]="../characters/薄荷猫/$f" }
$doc=Get-Content ../docs/硬件与形象.md -Raw -Encoding utf8
$doc.Substring($doc.IndexOf('## 控制板连接')) | Set-Content "$dist/控制板.md" -Encoding utf8NoBOM
$files['控制板.md']="$dist/控制板.md"
$notices="$dist/THIRD-PARTY.txt"
$writer=[IO.StreamWriter]::new($notices,$false,[Text.UTF8Encoding]::new($false))
try {
    $packages=foreach($triple in 'x86_64-pc-windows-msvc','aarch64-unknown-linux-gnu','aarch64-linux-android'){
        $metadata=cargo metadata --offline --locked --format-version 1 --filter-platform $triple |ConvertFrom-Json -Depth 100
        if($LASTEXITCODE){throw 'Cargo metadata failed'}
        $metadata.packages | Where-Object source
    }
    $seen=@{}
    foreach($p in ($packages|Sort-Object id -Unique)){
        $writer.WriteLine("`n===== $($p.name) $($p.version) | $($p.license) | https://crates.io/crates/$($p.name)/$($p.version) =====")
        $folder=Split-Path -Parent $p.manifest_path
        foreach($f in (Get-ChildItem -LiteralPath $folder -File|Where-Object Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)')){
            $hash=(Get-FileHash -LiteralPath $f.FullName).Hash
            if($seen.ContainsKey($hash)){$writer.WriteLine("See $($seen[$hash])"); continue}
            $seen[$hash]="$($p.name) $($p.version) / $($f.Name)"
            $writer.WriteLine($f.Name)
            $writer.WriteLine([IO.File]::ReadAllText($f.FullName))
        }
    }
} finally {$writer.Dispose()}
$files['licenses/THIRD-PARTY.txt']=$notices
$apk="$dist/$version-android-arm64.apk"
Copy-Item -LiteralPath "mobile/build/outputs/apk/release/HotDog-release.apk" -Destination $apk
$windows="$dist/$version-windows-x64.zip"
$linux="$dist/$version-linux-arm64.tar.gz"
$extra="$dist/$version-speaker-optional.zip"
function Write-HotDogZip($Path,$Map) {
    $stream=[IO.File]::Create($Path)
    $archive=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create,$false,[Text.Encoding]::UTF8)
    try{
        foreach($name in $Map.Keys){
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive,(Resolve-Path -LiteralPath $Map[$name]).Path,$name)|Out-Null
        }
    }finally{$archive.Dispose();$stream.Dispose()}
}
$windowsFiles=[ordered]@{};foreach($key in $files.Keys){$windowsFiles[$key]=$files[$key]}
foreach($entry in Get-ChildItem -LiteralPath $win -Recurse -File){
    if($entry.Extension -in '.pdb','.log'){continue}
    $key=[IO.Path]::GetRelativePath($win,$entry.FullName).Replace('\','/')
    if($entry.Name -match '(?i)^(state|providers|keys|character)\.json$|\.(key|jks|keystore|wav)$|^(failure|unhandled)\.txt$'){throw "Unexpected publish file: $key"}
    $windowsFiles[$key]=$entry.FullName
}
Write-HotDogZip $windows $windowsFiles
foreach($name in 'hotdog-core','hotdog-ui'){$files[$name]="$target/aarch64-unknown-linux-gnu/release/$name"}
$files['hotdog-voice.service']='hotdog-voice.service'
$stream=[IO.File]::Create($linux)
$gzip=[IO.Compression.GzipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal)
$tar=[System.Formats.Tar.TarWriter]::new($gzip)
try {
    foreach($key in $files.Keys){
        $e=[System.Formats.Tar.PaxTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile,"hotdog8/$key")
        $e.Mode=if($key -in 'hotdog-core','hotdog-ui'){[IO.UnixFileMode]493}else{[IO.UnixFileMode]420}
        $inputFile=[IO.File]::OpenRead((Resolve-Path -LiteralPath $files[$key]).Path)
        try{$e.DataStream=$inputFile;$tar.WriteEntry($e)}finally{$inputFile.Dispose()}
    }
} finally {$tar.Dispose();$gzip.Dispose();$stream.Dispose()}
Write-HotDogZip $extra @{'campplus.onnx'='../audio/campplus.onnx';'3D-Speaker-LICENSE.txt'='../audio/3D-Speaker-LICENSE.txt';'README.md'='README.md'}
Get-FileHash -LiteralPath $windows,$linux,$apk,$extra|ForEach-Object {"$($_.Hash.ToLowerInvariant())  $(Split-Path $_.Path -Leaf)"}|Set-Content "$dist/SHA256SUMS.txt" -Encoding utf8NoBOM
Get-ChildItem -LiteralPath $dist|Select-Object Name,Length

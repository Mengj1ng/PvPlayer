# Offline inventory of the locked Windows target, including test and build deps.
param([switch]$Write)
$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
try{
    $meta=(& cargo metadata --locked --offline --format-version=1 --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json)
    if ($LASTEXITCODE -or !$meta.resolve.nodes){throw 'Could not resolve Windows dependency graph'}
    $lock=Get-Content Cargo.lock -Raw
    $hashes=@{}
    foreach ($block in ($lock -split '\[\[package\]\]')){
        if($block -match '(?s)\bname = "([^"]+)"\s+version = "([^"]+)".*?checksum = "([a-f0-9]{64})"'){
            $hashes[$Matches[1]+'@'+$Matches[2]]=$Matches[3]
        }
    }
    $bodies=[ordered]@{}
    $rows=foreach($p in ($meta.packages|Where-Object {$_.source -and $meta.resolve.nodes.id -contains $_.id}|Sort-Object name,version)){
        $id=$p.name+'@'+$p.version
        if(!$p.license -or !$hashes[$id]){throw "Missing license or digest $id"}
        $files=@(Get-ChildItem -LiteralPath (Split-Path $p.manifest_path) -File | Where-Object Name -Match '^(COPYING|LICEN[SC]E|NOTICE)([-.].*)?$'|Sort-Object Name)
        foreach($f in $files){
            $body=([IO.File]::ReadAllText($f.FullName).Replace([string][char]13,'') -replace '(?m)[ \t]+$','').Trim()
            if(!$body){throw "Empty license $id"}
            $bodies[$body]+=$id+' / '+$f.Name+"`n"
        }
        [pscustomobject]@{crate=$p.name;version=$p.version;license=$p.license;sha256=$hashes[$id];files=$(if($files.Count){$files.Name -join ' '}else{'REVIEW'})}
    }
    $version=($meta.packages|Where-Object name -eq 'pvplayer').version
    $data=@{}
    $options=@{}
    if($PSVersionTable.PSVersion.Major -lt 6){$options.NoTypeInformation=$true}
    $data["docs/dependencies-$version.csv"]=($rows|ConvertTo-Csv @options) -join "`n"
    $data['notices/Cargo-licenses.txt']=($bodies.Keys|ForEach-Object {$bodies[$_]+"`n"+$_}) -join "`n`n----------------`n`n"
    foreach($file in $data.Keys){
        $path=Join-Path (Get-Location).Path $file
        $content=$data[$file]+"`n"
        if($Write){[IO.File]::WriteAllText($path,$content,[Text.UTF8Encoding]::new($false))}
        elseif([IO.File]::ReadAllText($path).Replace([string][char]13,'') -cne $content){throw "Inventory mismatch $file"}
    }
    Write-Host "Cargo inventory: $($rows.Count) packages, $($bodies.Count) license texts"
    $rows|Where-Object files -eq 'REVIEW'|Select-Object crate,version,license
}finally{Pop-Location}

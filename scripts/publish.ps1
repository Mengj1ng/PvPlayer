# Run locally from the release commit. GitHub credentials remain with gh and Git.
[CmdletBinding()]
param(
    [string]$Artifacts="$PSScriptRoot/../dist",
    [string]$ReferenceClip,
    [switch]$PrepareOnly
)
$ErrorActionPreference='Stop'
$repo='Mengj1ng/PvPlayer'
Push-Location (Resolve-Path "$PSScriptRoot/..")
try{
    $version=([regex]::Match((Get-Content Cargo.toml -Raw),'(?m)^version = "([\d.]+)"')).Groups[1].Value
    if(!$version -or (git branch --show-current) -ne 'main' -or (git status --porcelain)){throw 'Use a clean main release commit'}
    $tag="v$version"
    $notes="docs/release-$version.md"
    if(!(Test-Path -LiteralPath $notes)){ $notes="docs/validation-$version.md" }
    if(!(Test-Path -LiteralPath $notes)){ throw "Missing release notes for $tag" }
    $head=git rev-parse HEAD
    if($LASTEXITCODE){throw 'Missing HEAD'}
    if($ReferenceClip){
        $stage=Join-Path $Artifacts "$tag/PvPlayer-x64"
        if(Test-Path $stage){throw 'Use a fresh release directory'}
        & ./scripts/build.ps1 -Package -Stress -ReferenceClip $ReferenceClip -OutDir $stage
        & ./scripts/bundle.ps1 -OutDir $stage -Destination $Artifacts
    }
    $stem="PvPlayer-$tag-win-x64"
    $dir=(Resolve-Path -LiteralPath $Artifacts).Path
    $manifest="$dir/$stem-SHA256.txt"
    $assets=@("$dir/$stem.zip","$dir/$stem-Setup.exe")
    $sums=Get-Content -LiteralPath $manifest
    foreach ($asset in $assets){
        $entry=(Get-FileHash -LiteralPath $asset).Hash+'  '+(Split-Path -Leaf $asset)
        if ($sums -cnotcontains $entry){throw "Checksum mismatch: $asset"}
    }
    $zip=[IO.Compression.ZipFile]::OpenRead($assets[0])
    try{
        if(!$zip.GetEntry('PvPlayer-x64/source/Cargo.toml')){throw 'Missing source'}
        foreach($item in $zip.Entries){
            if ($item.FullName -match '(^/|\.\.|[/\\](?:\.git/|.*\.ini$|Cache/|samples/)|\.(?:pvjpg|log|part|mxf|mp4|m4a|mp3|wav)$)'){throw "Unexpected content: $($item.FullName)"}
        }
        $sha=[Security.Cryptography.SHA256]::Create()
        foreach($file in (git ls-files)){
            $file=$file.Replace('\','/')
            $item=$zip.GetEntry("PvPlayer-x64/source/$file")
            if(!$item){throw "Missing source $file"}
            $stream=$item.Open()
            try{if ([Convert]::ToHexString($sha.ComputeHash($stream)) -ne (Get-FileHash -LiteralPath $file).Hash){throw "Out of date: $file"}}finally{$stream.Dispose()}
        }
    }finally{$zip.Dispose()}
    $tagged=git tag --list $tag
    if($tagged -and (git rev-list -n 1 $tag) -ne $head){throw 'Tag points to a different commit'}
    if($PrepareOnly){Write-Host "Validated $repo $tag $head (offline)";return}
    if((gh api user --jq .login) -ne 'Mengj1ng'){throw 'Sign in to GitHub CLI as Mengj1ng'}
    $url="https://github.com/$repo.git"
    $hasOrigin=(git remote) -contains 'origin'
    if($hasOrigin -and ((git remote get-url origin) -ne $url -or (git remote get-url --push origin) -ne $url)){throw 'Unexpected origin'}
    $visibility=gh repo view $repo --json visibility --jq .visibility 2>$null
    if($LASTEXITCODE){
        & gh repo create $repo --private --description 'PvPlayer | Windows x64 video player and review tools in Rust'
        if($LASTEXITCODE){throw 'Cannot create private repo'}
        $visibility=gh repo view $repo --json visibility --jq .visibility
    }
    if($visibility -ne 'PRIVATE'){throw 'Private repository required'}
    if(!$hasOrigin){git remote add origin $url;if($LASTEXITCODE){throw 'Cannot add origin'}}
    if(!$tagged){git tag -a $tag -m "PvPlayer $tag";if($LASTEXITCODE){throw 'Cannot tag release'}}
    git push --atomic --set-upstream origin main "refs/tags/$tag"
    if($LASTEXITCODE){throw 'Push failed'}
    & gh release create $tag @assets $manifest --repo $repo --verify-tag --title "PvPlayer $tag" --notes-file $notes
    if($LASTEXITCODE){throw 'Release not uploaded. Check existing releases before retrying.'}
    & gh release view $tag --repo $repo --json url,assets --jq '{url,assets:[.assets[].name]}'
    if($LASTEXITCODE){throw 'Could not verify published assets'}
}finally{Pop-Location}
